// One closed shadow tree for the reading launcher and temporary link controls.
// History and the bookmark editor stay inside the extension's trusted iframe.
;(() => {
  if (document.contentType !== 'text/html' && document.contentType !== 'application/xhtml+xml') return
  const host = document.createElement('div')
  host.id = 'cyber-hamster-reading'
  // An HTML rewrite can leave an empty copy with no shadow tree or listeners.
  const marker = Math.random().toString(36).slice(2)
  host.dataset.hamsterMount = marker
  const root = host.attachShadow({ mode: 'closed' })
  const style = document.createElement('style')
  style.textContent = `
    [hidden] { display: none !important; }
    .launcher {
      all: initial; box-sizing: border-box; display: grid; place-items: center; width: 46px; height: 46px;
      border: 1px solid #c5def5; border-radius: 50%; background: linear-gradient(#fff, #e1f2ff);
      box-shadow: 0 3px 12px #122d572b, 0 1px 3px #122d571a; touch-action: none;
      cursor: pointer; user-select: none; transition: transform .15s, box-shadow .15s;
    }
    .launcher:hover,.launcher:focus-visible,.launcher[aria-expanded=true] {
      transform: scale(1.06); box-shadow: 0 0 0 2px #78baff, 0 4px 16px #122d5733;
    }
    .launcher:active { cursor: grabbing; transform: scale(.96); }
    .launcher img { display:block; width:38px; height:38px; pointer-events:none; }
    iframe {
      position:fixed; box-sizing:border-box; border:none; background:#fff; border-radius:17px;
      color-scheme:light; pointer-events:auto; box-shadow:0 0 0 1px #b3cce880,0 14px 48px #102e5a30,0 2px 8px #0d35571a;
    }
    @media (prefers-reduced-motion: reduce) {button {transition:none}}
  `
  const button = document.createElement('button')
  button.className = 'launcher'
  button.type = 'button'
  button.title = '阅读记录 · 拖动可移位'
  button.setAttribute('aria-label', '赛博仓鼠阅读记录')
  button.setAttribute('aria-expanded', 'false')
  const image = document.createElement('img')
  image.alt = ''
  image.draggable = false
  image.src = chrome.runtime.getURL('icons/128.png')
  button.append(image)
  root.append(style, button)
  const layout = document.createElement('div').style
  for (const [key, value] of Object.entries({
    all: 'initial', position: 'fixed', width: '46px', height: '46px', 'z-index': '2147483647', display: 'block',
  })) layout.setProperty(key, value, 'important')

  const clamp = (value, max) => Math.max(8, Math.min(value, max - 8))
  let position = { right: true, ratio: 0.7 }
  let frame, drag, opening, dragged
  let height = 586
  function place(x, y) {
    const left = clamp(x ?? (position.right ? innerWidth - 58 : 12), innerWidth - 46)
    const top = clamp(y ?? (innerHeight - 46) * position.ratio, innerHeight - 46)
    layout.setProperty('left', left + 'px', 'important')
    layout.setProperty('top', top + 'px', 'important')
    if (host.style.cssText !== layout.cssText) host.style.cssText = layout.cssText
    if (!frame) return
    const width = Math.min(404, innerWidth - 20)
    const h = Math.min(height, innerHeight - 20)
    const beside = position.right ? left - width - 12 : left + 58
    Object.assign(frame.style, {
      width: width + 'px', height: h + 'px',
      left: clamp(beside, innerWidth - width) + 'px',
      top: clamp(top + 23 - h * position.ratio, innerHeight - h) + 'px',
    })
  }
  function clearPanel() {
    frame?.remove()
    frame = opening = null
    button.setAttribute('aria-expanded', 'false')
  }
  function close() {
    clearPanel()
    if (!pinned) syncMount()
  }
  let pinned = false
  let enabled = false, watchedRoot, repairTimer, retryTimer
  let lastRepair = -Infinity, revision = 0
  const observer = new MutationObserver((changes) => {
    if (!enabled || repairTimer != null) return
    const detached = changes.some((change) => Array.prototype.includes.call(change.removedNodes, host))
    if (!detached && host.parentNode === document.documentElement && watchedRoot === document.documentElement &&
        !host.hidden && !host.inert && host.style.cssText === layout.cssText) return
    // Coalesce a burst of edits and avoid a tight loop on sites that keep
    // removing their document's direct children.
    repairTimer = setTimeout(() => {
      repairTimer = null
      lastRepair = performance.now()
      restore(detached)
    }, Math.max(0, 250 - (performance.now() - lastRepair)))
  })
  function restore(detached = false) {
    if (!enabled) return
    const html = document.documentElement
    if (html !== watchedRoot) {
      observer.disconnect()
      watchedRoot = html
      // No subtree observer: changes to article content are irrelevant.
      observer.observe(document, { childList: true })
      if (html) observer.observe(html, { childList: true })
      observer.observe(host, { attributeFilter: ['style', 'hidden', 'inert'] })
    }
    if (!html) return
    if (detached || host.parentNode !== html) {
      // Detaching an iframe destroys its browsing context and its ticket
      // is single-use. The next click must create a fresh panel.
      clearPanel()
      if (!pinned && !hover?.visible()) return syncMount()
      drag = null
      dragged = false
      const copy = document.getElementById(host.id)
      if (copy && copy !== host && copy.dataset.hamsterMount === marker) copy.remove()
      if (host.parentNode !== html) html.append(host)
    }
    if (host.hidden) host.removeAttribute('hidden')
    if (host.inert) host.inert = false
    if (!drag) place()
  }
  function display(visible) {
    if (pinned && !visible) clearPanel()
    pinned = visible
    button.hidden = !pinned
    layout.setProperty('pointer-events', pinned ? 'auto' : 'none', 'important')
    syncMount()
  }
  function syncMount() {
    enabled = !!(pinned || frame || opening || hover?.visible())
    if (enabled) return restore()
    observer.disconnect()
    watchedRoot = null
    clearTimeout(repairTimer)
    repairTimer = null
    host.remove()
  }
  async function send(data) {
    try {
      return await chrome.runtime.sendMessage(data)
    } catch {
      return null
    }
  }
  async function syncSettings(attempt = 0) {
    clearTimeout(retryTimer)
    const current = ++revision
    const settings = await send({ type: 'floating-settings' })
    if (current !== revision) return
    if (!settings?.position) {
      if (attempt < 3 && chrome.runtime?.id) {
        retryTimer = setTimeout(() => syncSettings(attempt + 1), 300 * 2 ** attempt)
      }
      return
    }
    position = settings.position
    display(settings.floating)
    hover?.enable(settings.hoverSave !== false)
  }

  button.addEventListener('pointerdown', (event) => {
    if (!event.isTrusted || event.button !== 0 || !event.isPrimary) return
    dragged = false
    const box = host.getBoundingClientRect()
    drag = { x: event.clientX, y: event.clientY, left: box.left, top: box.top }
    button.setPointerCapture(event.pointerId)
  })
  button.addEventListener('pointermove', (event) => {
    if (!event.isTrusted || !drag) return
    const dx = event.clientX - drag.x, dy = event.clientY - drag.y
    if (!dragged && Math.hypot(dx, dy) < 5) return
    dragged = true
    place(drag.left + dx, drag.top + dy)
  })
  button.addEventListener('lostpointercapture', () => {
    if (drag && dragged) {
      const rect = host.getBoundingClientRect()
      position = { right: rect.left + 23 >= innerWidth / 2, ratio: rect.top / Math.max(1, innerHeight - 46) }
      place()
      void send({ type: 'move-floating', ...position })
    }
    drag = null
  })
  button.addEventListener('click', (event) => {
    if (!event.isTrusted || (dragged && event.detail)) return
    if (frame || opening) return close()
    void openPanel()
  })
  async function openPanel(target) {
    if (frame || opening) return
    const token = opening = {}
    hover?.dismiss()
    const response = await send(target ? { type: 'open-panel', target } : { type: 'open-panel' })
    if (token !== opening) return
    opening = null
    if (!response?.nonce || !host.isConnected) return close()
    frame = document.createElement('iframe')
    frame.title = '赛博仓鼠 · 阅读记录'
    frame.allow = 'clipboard-write'
    frame.referrerPolicy = 'no-referrer'
    frame.src = chrome.runtime.getURL('popup.html') + '#' + response.nonce
    height = 586
    place()
    button.setAttribute('aria-expanded', 'true')
    root.append(frame)
    frame.focus()
  }
  const hover = typeof createHamsterHover === 'function'
    ? createHamsterHover({ root, send, openPanel, syncMount, busy: () => !!(frame || opening || drag) })
    : null
  button.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') close()
  })
  window.addEventListener('resize', () => place())
  window.addEventListener('pagehide', () => {
    hover?.dismiss()
    close()
  })
  window.addEventListener('pageshow', (event) => {
    if (event.persisted) void syncSettings()
  })
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) void syncSettings()
  })
  // Called only on an explicit click in the extension panel. Never serialize
  // the document, form values, scripts or frames. Bound work on large feeds.
  function readArticle() {
    if (!document.body || /^(?:登录|用户登录|安全验证|人机验证|访问受限|sign in|log in|just a moment|access denied)/i.test(document.title.trim())) return ''
    const visible = element => element.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })
    if (!visible(document.body) || document.body.isContentEditable ||
        Array.from(document.querySelectorAll('[aria-modal=true],dialog[open],input[type=password]')).some(visible)) return ''
    const ignore = 'script,style,noscript,template,iframe,object,embed,svg,canvas,nav,aside,footer,dialog,form,input,textarea,select,button,' +
      '[contenteditable],[role=textbox],[role=navigation],[role=menu],[role=dialog],[role=banner],[role=complementary],[hidden],[inert],[aria-hidden=true]'
    const noise = /(?:^|[ _-])(?:ad|ads|advertisement|comments?|replies|sidebar|related|recommendations?|social|share|cookie|login|paywall|sr-only)(?:$|[ _-])/i
    let visited = 0, remaining = 96000
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, node => {
      if (++visited > 12000 || node.nodeType === Node.TEXT_NODE) return NodeFilter.FILTER_ACCEPT
      if (node.matches(ignore) || node.isContentEditable || noise.test(node.id + ' ' + node.className)) return NodeFilter.FILTER_REJECT
      const style = getComputedStyle(node)
      if (style.display !== 'contents') {
        if (!visible(node) || style.fontSize === '0px' || style.contentVisibility === 'hidden' ||
            style.clipPath !== 'none' || style.clip !== 'auto') return NodeFilter.FILTER_REJECT
        const rect = node.getBoundingClientRect()
        if (rect.right + scrollX < 0 || rect.bottom + scrollY < 0 ||
            (!rect.height && style.overflowY === 'hidden') || (!rect.width && style.overflowX === 'hidden')) return NodeFilter.FILTER_REJECT
      }
      return NodeFilter.FILTER_SKIP
    })
    const sections = new Map()
    for (let node; remaining > 0 && (node = walker.nextNode()) && visited <= 12000;) {
      const el = node.parentElement
      const raw = node.data.slice(0, Math.min(remaining, 24000))
      remaining -= raw.length
      const text = raw.replace(/\s+/gu, ' ')
      if (!text.trim()) continue
      const block = el.closest('p,h1,h2,h3,h4,li,pre,div,blockquote,section')
      const section = el.closest('article,[itemprop~=articleBody]') || el.closest('main,[role=main]') || document.body
      if (section === document.body && !el.closest('p,blockquote,pre')) continue
      const part = sections.get(section) || { text: '' }
      if (part.block !== block) part.text += '\n'
      part.block = block
      part.text += text
      sections.set(section, part)
      if (part.text.length >= 24000) break
    }
    // Prefer a single article over surrounding page chrome or unrelated posts.
    let best = '', rank = 0
    for (const [section, part] of sections) {
      const text = part.text.trim()
      const priority = section.matches('article,[itemprop~=articleBody]') ? 3 : section === document.body ? 1 : 2
      if (text.length >= 100 && (priority > rank || (priority === rank && text.length > best.length))) {
        rank = priority
        best = text
      }
    }
    if (/请先登录|登录后(?:查看|阅读)|验证您是人类|订阅后(?:查看|阅读)|sign in to (?:read|continue)|verify you are human/i.test(best.slice(0, 600))) return ''
    return Array.from(best).slice(0, 12000).join('')
  }
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (sender.id !== chrome.runtime.id) return
    if (message.type === 'read-article') {
      if (sender.url?.split('#')[0] !== chrome.runtime.getURL('popup.html') ||
          self !== top || document.hidden || message.url !== location.href) return
      reply({ url: location.href, text: readArticle() })
      return
    }
    if (message.type === 'floating-toggle') {
      revision++
      clearTimeout(retryTimer)
      display(message.floating)
    }
    if (message.type === 'hover-toggle') hover?.enable(message.hoverSave)
    if (message.type === 'collapse-panel') {
      close()
      if (pinned) button.focus({ preventScroll: true })
    }
    if (message.type === 'panel-size' && frame && Number.isFinite(message.height)) {
      height = Math.min(586, Math.max(120, message.height))
      place()
    }
  })
  void syncSettings()
})()
