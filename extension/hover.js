// Classic MV3 content script. floating.js supplies the shared, closed shadow tree.
// The hostname/path rules follow owlzo's hover-save PR, but retain article IDs,
// video timestamps, PDF fragments and any query parameters needed to open a page.
function hamsterLinkUrl(anchor) {
  const raw = anchor?.getAttribute('href')?.trim()
  if (!raw || raw.startsWith('#')) return
  let url
  try {
    url = new URL(anchor.href)
  } catch {
    return
  }
  if (!/^https?:$/.test(url.protocol) || url.username || url.password || url.href.length > 8192) return
  // Don't reserialize unrelated parameters (e.g. a signed query) through URLSearchParams.
  if (url.search) {
    url.search = url.search.slice(1).split('&')
      .filter(pair => !/^(?:utm_[^=]*|gclid|fbclid|msclkid|spm|spm_id_from|igshid|mc_cid|mc_eid)=/i.test(pair))
      .join('&')
  }
  if (!url.port) {
    const host = url.hostname
    const path = url.pathname
    if (/^(?:www\.|m\.)?v2ex\.com$/.test(host) && /^\/(?:member\/[\w.-]+|t\/\d+)\/?$/.test(path)) {
      url.hostname = 'www.v2ex.com'
    } else if (host === 'm.youtube.com' && /^\/(?:watch|shorts\/[^/]+|@[\w.%+-]+)\/?$/.test(path)) {
      url.hostname = 'www.youtube.com'
    } else if (/^(?:m\.|www\.)?bilibili\.com$/.test(host) && /^\/space\/\d+(?:\/video)?\/?$/.test(path)) {
      url.hostname = 'space.bilibili.com'
      url.pathname = '/' + path.split('/')[2]
    } else if ((host === 'twitter.com' || host === 'x.com') && /^\/\w+(?:\/status\/\d+)?\/?$/.test(path)) {
      url.hostname = 'x.com'
      url.pathname = path.replace(/\/$/, '')
    }
  }
  return url.href
}

function createHamsterHover({ root, send, openPanel, syncMount, busy }) {
  const style = document.createElement('style')
  style.textContent = `
    .hover-save, .hover-result {
      all:initial; position:fixed; z-index:1; box-sizing:border-box; pointer-events:auto;
      font:14px/1.45 system-ui, sans-serif; color:#142c48; background:#fff;
      border:1px solid #c5def5; box-shadow:0 3px 14px #122d5726,0 1px 3px #122d5714;
    }
    .hover-save {
      width:30px; height:30px; border-radius:9px; cursor:pointer;
      display:grid; place-items:center; background:linear-gradient(#fff,#e1f2ff);
    }
    .hover-save img { width:25px; height:25px; pointer-events:none; }
    .hover-save:hover,.hover-save:focus-visible { outline:2px solid #78baff; }
    .hover-result {
      right:16px; bottom:16px; width:min(326px,calc(100vw - 32px)); padding:14px;
      display:grid; grid-template-columns:1fr auto; gap:4px 8px; border-radius:14px;
    }
    .hover-result strong { align-self:center; overflow-wrap:anywhere; }
    .hover-result small {
      grid-column:1/-1; color:#607289; overflow:hidden; white-space:nowrap;
      text-overflow:ellipsis; font-size:12px;
    }
    .hover-result button {
      background:none; border:none; border-radius:7px; font:inherit; padding:4px 8px;
      color:#405976; cursor:pointer;
    }
    .hover-result button:hover { background:#edf6ff; }
    .hover-actions { grid-column:1/-1; display:flex; justify-content:end; gap:6px; margin-top:5px; }
    .hover-actions button:last-child { background:#0869d8; color:white; padding:5px 16px; }
  `
  const makeButton = (label) => {
    const button = document.createElement('button')
    button.type = 'button'
    button.textContent = label
    return button
  }
  const save = makeButton('')
  save.className = 'hover-save'
  save.title = '收藏此链接'
  save.setAttribute('aria-label', save.title)
  const icon = document.createElement('img')
  icon.src = chrome.runtime.getURL('icons/128.png')
  icon.alt = ''
  icon.draggable = false
  save.append(icon)
  const result = document.createElement('div')
  result.className = 'hover-result'
  result.setAttribute('role', 'status')
  const message = document.createElement('strong')
  const link = document.createElement('small')
  const close = makeButton('×')
  close.setAttribute('aria-label', '关闭提示')
  const actions = document.createElement('div')
  actions.className = 'hover-actions'
  const undo = makeButton('撤销')
  const edit = makeButton('编辑')
  actions.append(undo, edit)
  result.append(message, close, link, actions)
  result.hidden = save.hidden = true
  root.append(style, save, result)

  let enabled = false, anchor, url, revealTimer, hideTimer, dismissTimer
  let receipt
  const visible = () => !save.hidden || !result.hidden
  function hideButton() {
    clearTimeout(revealTimer)
    clearTimeout(hideTimer)
    anchor = url = null
    if (!save.hidden) {
      save.hidden = true
      syncMount()
    }
  }
  function leave() {
    clearTimeout(revealTimer)
    clearTimeout(hideTimer)
    hideTimer = setTimeout(hideButton, 240)
  }
  function hideResult() {
    clearTimeout(dismissTimer)
    receipt = null
    if (!result.hidden) {
      result.hidden = true
      syncMount()
    }
  }
  function dismiss() {
    hideButton()
    hideResult()
  }
  function expire() {
    clearTimeout(dismissTimer)
    if (!receipt?.pending && !result.matches(':hover, :focus-within')) {
      dismissTimer = setTimeout(hideResult, 6500)
    }
  }
  function reveal() {
    if (!anchor?.isConnected || busy() || !anchor.matches(':hover')) return hideButton()
    url = hamsterLinkUrl(anchor)
    if (!url) return hideButton()
    const box = anchor.getBoundingClientRect()
    if (!box.width || !box.height || box.bottom <= 0 || box.top >= innerHeight) return hideButton()
    let x = box.right + 5, y = (box.top + box.bottom - 30) / 2
    if (x + 34 > innerWidth) {
      if (box.left >= 39) x = box.left - 35
      else {
        x = innerWidth - 36
        y = box.top >= 39 ? box.top - 35 : box.bottom + 5
      }
    }
    save.style.left = Math.max(4, x) + 'px'
    save.style.top = Math.max(4, Math.min(innerHeight - 34, y)) + 'px'
    save.hidden = false
    syncMount()
  }
  function enter(event) {
    if (!event.isTrusted || event.pointerType === 'touch' || event.buttons || busy() || receipt?.pending) return
    const next = event.composedPath().find(n => n instanceof HTMLAnchorElement)
    if (!next || next.isContentEditable || next.closest('nav,header,footer,form,[role="navigation"],[download]')) return
    clearTimeout(hideTimer)
    if (next === anchor && !save.hidden) return
    hideButton()
    anchor = next
    revealTimer = setTimeout(reveal, 280)
  }
  function exit(event) {
    if (event.isTrusted && anchor && !anchor.contains(event.relatedTarget)) leave()
  }
  save.addEventListener('pointerenter', () => clearTimeout(hideTimer))
  save.addEventListener('pointerleave', leave)
  save.addEventListener('click', (event) => {
    if (!event.isTrusted || !enabled || save.hidden || receipt?.pending || busy()) return
    if (!anchor?.isConnected || hamsterLinkUrl(anchor) !== url) return hideButton()
    // Only the clicked link's label. Never send a surrounding post or page body.
    const label = anchor.getAttribute('aria-label') || anchor.title ||
      anchor.querySelector('h1,h2,h3,h4')?.innerText || anchor.innerText || anchor.querySelector('img')?.alt
    const text = label?.slice(0, 1000).trim().split('\n', 1)[0] || new URL(url).hostname
    const title = Array.from(text).slice(0, 500).join('')
    void submit({ url, title })
  })
  async function submit(target, token) {
    const current = receipt = { target, pending: true }
    clearTimeout(dismissTimer)
    message.textContent = token ? '正在撤销…' : '正在收藏…'
    link.textContent = target.title + ' · ' + new URL(target.url).hostname
    actions.hidden = true
    result.hidden = false
    hideButton()
    const reply = await send(token ? { type: 'hover-undo', url: target.url, token } : { type: 'hover-save', ...target })
    if (current !== receipt) return
    current.pending = false
    if (!reply?.ok) {
      message.textContent = reply?.error || '连接仓鼠失败，请刷新页面后重试。'
    } else if (token) {
      message.textContent = '已撤销收藏'
    } else {
      message.textContent = reply.created ? '已收藏' : '已在收藏库中'
      current.token = reply.created && reply.token
      undo.hidden = !current.token
      actions.hidden = false
    }
    expire()
  }
  undo.onclick = (event) => {
    if (event.isTrusted && receipt?.token) void submit(receipt.target, receipt.token)
  }
  edit.onclick = (event) => {
    if (event.isTrusted && receipt && !actions.hidden) void openPanel(receipt.target)
  }
  close.onclick = hideResult
  result.onpointerenter = () => clearTimeout(dismissTimer)
  result.addEventListener('focusin', () => clearTimeout(dismissTimer))
  result.onpointerleave = expire
  result.addEventListener('focusout', () => queueMicrotask(expire))
  function escape(event) {
    if (event.key === 'Escape') dismiss()
  }
  function enable(value) {
    if (enabled === value) return
    enabled = value
    if (!value) dismiss()
    const listen = value ? 'addEventListener' : 'removeEventListener'
    document[listen]('pointerover', enter, true)
    document[listen]('pointerout', exit, true)
    document[listen]('scroll', hideButton, true)
    document[listen]('keydown', escape, true)
    window[listen]('resize', hideButton)
  }
  return { enable, visible, dismiss }
}
