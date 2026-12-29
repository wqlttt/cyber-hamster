// Content script: utags-style hover entry. Hovering a link, post title or user
// shows a small animated hamster button; clicking it saves immediately and
// the desktop library classifies the link. A compact result card (styled like
// the desktop clipboard prompt) confirms the save and offers Undo. All UI
// lives in a closed shadow root so host page styles cannot leak in.

import { BASE_URL, PORT, canonicalContentUrl, canonicalProfileUrl, titleFromElement } from './shared.js'

const HOST_ID = 'cyber-hamster-extension-root'
const HAMSTER_URL = chrome.runtime.getURL('assets/cyber_hamster_pocket.gif')
const HAMSTER_ICON = `<img class="ch-hamster" src="${HAMSTER_URL}" alt="" draggable="false">`
const CHECK_ICON = `<svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>`

const STYLE = `
:host { all: initial; }
.ch-tag-button {
  position: absolute; z-index: 2147483646; display: inline-flex; align-items: center; justify-content: center;
  width: 28px; height: 28px; padding: 0; border: 1px solid #cfe2f5; border-radius: 8px;
  background: #ffffff; color: #607289; box-shadow: 0 2px 8px rgba(20, 44, 72, .16);
  cursor: pointer; transition: background .12s, color .12s, border-color .12s, opacity .12s, transform .12s; opacity: 0; pointer-events: none;
  font: 400 12px/1 -apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  overflow: visible;
}
.ch-tag-button.visible { opacity: 1; pointer-events: auto; }
.ch-tag-button:hover, .ch-tag-button:focus-visible { background: #dbeeff; border-color: #8fc0ee; outline: none; transform: scale(1.08); }
.ch-tag-button.saved { background: #edf9f3; border-color: #9ad8bc; }
.ch-tag-button.busy { opacity: .6; pointer-events: none; }
.ch-hamster { width: 24px; height: 24px; display: block; pointer-events: none; }
.ch-check {
  position: absolute; bottom: -5px; right: -5px; width: 15px; height: 15px; border-radius: 50%;
  display: inline-flex; align-items: center; justify-content: center;
  background: #2f9e6f; color: #fff; box-shadow: 0 0 0 2px #fff; box-sizing: border-box;
}
.ch-tags {
  position: absolute; z-index: 2147483645; display: flex; flex-wrap: wrap; gap: 4px; max-width: 320px; pointer-events: none;
}
.ch-tags span { background: #edf5fb; color: #426383; border-radius: 5px; padding: 1px 6px; font: 400 11px/1.5 -apple-system, "PingFang SC", "Segoe UI", sans-serif; }
.ch-toast {
  position: fixed; right: 18px; bottom: 18px; z-index: 2147483647; width: 348px; max-width: calc(100vw - 24px);
  pointer-events: auto; display: grid; grid-template-columns: 38px minmax(0, 1fr); grid-template-rows: auto auto;
  gap: 6px 11px; padding: 12px 14px 10px; box-sizing: border-box; background: #fff;
  border: 1px solid #d2e2f2; border-radius: 16px; box-shadow: 0 8px 28px rgba(22, 60, 114, .22);
  font: 400 14px/1.5 -apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Microsoft YaHei UI", sans-serif;
  color: #142c48; text-align: left; animation: ch-toast-in .18s ease-out;
}
.ch-toast[hidden] { display: none; }
@keyframes ch-toast-in { from { opacity: 0; transform: translateY(8px); } to { opacity: 1; transform: none; } }
.ch-toast-icon { width: 38px; height: 38px; display: block; }
.ch-toast-content { min-width: 0; }
.ch-toast-content h1 { margin: 0; font-size: 14px; font-weight: 600; color: #142c48; letter-spacing: normal; }
.ch-toast-url { color: #607289; font-size: 12px; margin-top: 1px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ch-toast-actions { grid-column: 1 / -1; display: flex; align-items: center; gap: 6px; }
.ch-toast-actions > span { display: flex; align-items: center; gap: 5px; color: #607289; font-size: 12px; margin-right: auto; min-width: 0; }
.ch-toast-actions button { height: 27px; padding: 0 12px; border-radius: 7px; font: inherit; font-size: 13px; cursor: pointer; border: 0; background: transparent; color: #405976; }
.ch-toast-actions button:hover { background: rgba(18, 74, 135, .06); }
.ch-toast-actions button:focus-visible { outline: 2px solid #0869d8; outline-offset: 2px; }
.ch-toast-actions button.ch-primary { background: #0869d8; color: #fff; }
.ch-toast-actions button.ch-primary:hover { background: #0655b3; }
.ch-toast-actions button:disabled { opacity: .55; cursor: default; }
.ch-toast-close { width: 27px; padding: 0 !important; font-size: 16px; line-height: 1; }
`

const SITE_RULES = [
  { name: 'v2ex', matches: /v2ex\.com/, selectors: ['.topic-link', '.box .cell .topic_info strong a[href*="/member/"]'] },
  { name: 'github', matches: /github\.com/, selectors: ['a[href*="/issues/"]', 'a[href*="/pull/"]', 'a[href*="/discussions/"]', 'a[itemprop="name codeRepository"]', 'a[data-hovercard-type="repository"]'] },
  { name: 'youtube', matches: /youtube\.com/, selectors: ['a#video-title', 'a.yt-lockup-metadata-view-model__title', 'a#video-title-link'] },
  { name: 'bilibili', matches: /bilibili\.com/, selectors: ['a.bili-video-card__info--tit', 'h1.video-title', 'h1.title-text'] },
  { name: 'zhihu', matches: /zhihu\.com/, selectors: ['h1.Post-Title', '.ContentItem-title a'] },
  { name: 'juejin', matches: /juejin\.cn/, selectors: ['.entry-title a', '.title a'] },
  { name: 'hackernews', matches: /news\.ycombinator\.com/, selectors: ['.titleline a', '.commtext a'] },
  { name: 'reddit', matches: /reddit\.com/, selectors: ['a[slot="title"]', 'a[data-testid="post-title"]'] },
  { name: 'twitter', matches: /(?:^|\.)(?:x|twitter)\.com$/, selectors: ['article a[href*="/status/"]'] },
  { name: 'weibo', matches: /weibo\.(?:com|cn)/, selectors: ['.card-wrap .from a', '.woo-box-flex a[href*="/status/"]'] },
  { name: 'douyin', matches: /douyin\.com/, selectors: ['a[href*="/video/"]'] },
  { name: 'xiaohongshu', matches: /xiaohongshu\.com/, selectors: ['a[href*="/explore/"]'] },
  { name: 'douban', matches: /douban\.com/, selectors: ['a[href*="/subject/"]'] },
]

function siteSelectors() {
  const host = location.hostname
  const rules = SITE_RULES.filter((rule) => rule.matches.test(host))
  return {
    names: new Set(rules.map((r) => r.name)),
    selectors: rules.flatMap((r) => r.selectors),
  }
}

const { selectors: SITE_SELECTORS, names: SITE_NAMES } = siteSelectors()

const state = {
  cache: {},
  host: null,
  shadow: null,
  button: null,
  tagsRow: null,
  toast: null,
  toastUrl: '',
  toastCreated: false,
  toastTimer: 0,
  toastPaused: false,
  toastHideAt: 0,
  target: null,
  hideTimer: 0,
  activeUrl: '',
  activeTitle: '',
  tracked: new WeakMap(),
}

function ensureRoot() {
  if (state.host?.isConnected) return
  const host = document.createElement('div')
  host.id = HOST_ID
  host.style.cssText = 'all: initial; position: fixed; inset: 0; pointer-events: none; z-index: 2147483645;'
  const shadow = host.attachShadow({ mode: 'closed' })
  const style = document.createElement('style')
  style.textContent = STYLE
  shadow.append(style)

  const button = document.createElement('button')
  button.type = 'button'
  button.className = 'ch-tag-button'
  button.title = '收藏到赛博仓鼠'
  button.setAttribute('aria-label', '收藏到赛博仓鼠')
  button.innerHTML = `${HAMSTER_ICON}`
  button.addEventListener('click', (event) => {
    event.preventDefault()
    event.stopPropagation()
    void toggleTarget()
  })

  const tagsRow = document.createElement('div')
  tagsRow.className = 'ch-tags'
  tagsRow.hidden = true

  const toast = document.createElement('div')
  toast.className = 'ch-toast'
  toast.hidden = true
  toast.setAttribute('role', 'status')
  toast.setAttribute('aria-live', 'polite')
  toast.innerHTML = `
    <img class="ch-toast-icon" src="${HAMSTER_URL}" alt="">
    <div class="ch-toast-content"><h1 class="ellipsis"></h1><div class="ch-toast-url ellipsis"></div></div>
    <div class="ch-toast-actions"><span class="ellipsis"></span>
      <button type="button" class="ch-undo" hidden>撤销</button>
      <button type="button" class="ch-close ch-toast-close" aria-label="关闭">×</button>
    </div>`
  toast.addEventListener('mouseenter', pauseToast)
  toast.addEventListener('mouseleave', resumeToast)
  toast.addEventListener('focusin', pauseToast)
  toast.addEventListener('focusout', resumeToast)
  toast.querySelector('.ch-undo').addEventListener('click', (event) => {
    event.stopPropagation()
    void undoToast()
  })
  toast.querySelector('.ch-close').addEventListener('click', hideToast)

  shadow.append(tagsRow, button, toast)
  button.addEventListener('mouseenter', cancelHide)
  button.addEventListener('mouseleave', scheduleHide)
  document.documentElement.append(host)
  Object.assign(state, { host, shadow, button, tagsRow, toast })
  document.addEventListener('scroll', onViewportChange, true)
  window.addEventListener('resize', onViewportChange, true)
}

function cancelHide() {
  clearTimeout(state.hideTimer)
}

function scheduleHide() {
  cancelHide()
  state.hideTimer = setTimeout(() => {
    hideButton()
  }, 260)
}

function hideButton() {
  state.button.classList.remove('visible')
  state.tagsRow.hidden = true
  state.target = null
}

function onViewportChange() {
  if (state.target) hideButton()
}

function positionAround(element) {
  const rect = element.getBoundingClientRect()
  if (rect.width === 0 && rect.height === 0) {
    hideButton()
    return
  }
  const x = Math.max(4, Math.min(window.innerWidth - 34, rect.right + 4))
  const y = Math.max(4, Math.min(window.innerHeight - 34, rect.top + (rect.height - 28) / 2))
  state.button.style.left = `${x}px`
  state.button.style.top = `${y}px`
  state.tagsRow.style.left = `${Math.max(4, Math.min(window.innerWidth - 320, rect.left))}px`
  state.tagsRow.style.top = `${Math.max(4, rect.bottom + 4)}px`
}

function cacheEntry(url) {
  return state.cache[url] || null
}

function updateIndicator(url) {
  const entry = cacheEntry(url)
  const saved = Boolean(entry)
  state.button.classList.toggle('saved', saved)
  state.button.title = saved ? '已收藏 · 点击取消收藏' : '收藏到赛博仓鼠'
  state.button.setAttribute('aria-label', state.button.title)
  state.button.innerHTML = `${HAMSTER_ICON}${
    saved ? `<span class="ch-check" aria-hidden="true">${CHECK_ICON}</span>` : ''
  }`
}

function renderTags(url) {
  const entry = cacheEntry(url)
  const tags = entry?.tags || []
  state.tagsRow.hidden = !tags.length
  state.tagsRow.innerHTML = tags.map((tag) => `<span>${escapeHtml(tag)}</span>`).join('')
}

function escapeHtml(text) {
  return String(text)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
}

function targetInfo(element) {
  const anchor = element.tagName === 'A' ? element : element.closest('a[href]')
  let raw = anchor ? anchor.href : location.href
  if (!/^https?:\/\//i.test(raw)) return null
  let isProfile = false
  if (anchor) {
    const canonicalProfile = canonicalProfileUrl(raw)
    isProfile = canonicalProfile !== raw
    const profileish =
      /github\.com\/[A-Za-z0-9-]+\/?$|x\.com\/[A-Za-z0-9_]+\/?$|youtube\.com\/@|v2ex\.com\/member\/|bilibili\.com\/space\/|zhihu\.com\/people\/|juejin\.cn\/user\/|reddit\.com\/(?:user|u)\//.test(
        raw,
      )
    if (profileish) raw = canonicalProfile
    else if (SITE_NAMES.has('github') && /github\.com\/[^/]+\/[^/?#]+\/?$/.test(raw)) {
      raw = raw.replace(/\?.*$/, '').replace(/\/$/, '')
    }
  }
  return {
    url: canonicalContentUrl(raw),
    title: titleFromElement(anchor || element, document.title),
    type: isProfile ? 'user' : anchor ? 'link' : 'page',
  }
}

function showFor(element) {
  const info = targetInfo(element)
  if (!info) return
  ensureRoot()
  cancelHide()
  state.target = element
  state.activeUrl = info.url
  state.activeTitle = info.title
  updateIndicator(info.url)
  renderTags(info.url)
  positionAround(element)
  state.button.classList.add('visible')
}

function attach(element) {
  if (state.tracked.has(element)) return
  state.tracked.set(element, true)
  const onEnter = () => showFor(element)
  const onLeave = () => scheduleHide()
  element.addEventListener('mouseenter', onEnter)
  element.addEventListener('mouseleave', onLeave)
  element.addEventListener('focusin', onEnter)
  element.addEventListener('focusout', onLeave)
}

function scan(root = document) {
  for (const selector of SITE_SELECTORS) {
    let nodes
    try {
      nodes = root.querySelectorAll(selector)
    } catch {
      continue
    }
    for (const node of nodes) attach(node)
  }
}

function delegatedTarget(event) {
  const path = event.composedPath ? event.composedPath() : [event.target]
  for (const node of path) {
    if (!(node instanceof Element)) continue
    if (node.id === HOST_ID || node.closest(`#${HOST_ID}`)) return null
    if (node.tagName === 'A' && node.href && /^https?:\/\//i.test(node.href)) {
      if (node.closest('nav, header, footer, [role="navigation"]')) continue
      if ((node.textContent || '').trim().length < 2) continue
      if (node.querySelector('img') && !(node.textContent || '').trim()) continue
      return node
    }
    if (SITE_SELECTORS.some((selector) => node.matches(selector))) return node
  }
  return null
}

document.addEventListener(
  'mouseover',
  (event) => {
    const target = delegatedTarget(event)
    if (!target) {
      if (state.target && !state.button.matches(':hover')) scheduleHide()
      return
    }
    if (target === state.target) return
    showFor(target)
  },
  true,
)
document.addEventListener(
  'mouseout',
  (event) => {
    const related = event.relatedTarget
    if (related instanceof Node && state.button.contains(related)) return
    scheduleHide()
  },
  true,
)

function showToast({ title, subtitle, category, tags, undoable, ok = true }) {
  const toast = state.toast
  toast.querySelector('h1').textContent = title
  toast.querySelector('.ch-toast-url').textContent = subtitle || ''
  const summary = toast.querySelector('.ch-toast-actions > span')
  summary.textContent = ''
  if (category) {
    const chip = document.createElement('strong')
    chip.textContent = category
    summary.append(chip)
  }
  for (const tag of tags || []) {
    const span = document.createElement('span')
    span.textContent = tag
    summary.append(span)
  }
  const undo = toast.querySelector('.ch-undo')
  undo.hidden = !undoable
  undo.disabled = false
  toast.hidden = false
  state.toastPaused = false
  scheduleToastHide(6000)
  if (ok === false) toast.dataset.error = '1'
  else delete toast.dataset.error
}

function scheduleToastHide(ms) {
  clearTimeout(state.toastTimer)
  state.toastHideAt = Date.now() + ms
  if (state.toastPaused) return
  state.toastTimer = setTimeout(hideToast, ms)
}

function pauseToast() {
  state.toastPaused = true
  clearTimeout(state.toastTimer)
}

function resumeToast() {
  state.toastPaused = false
  scheduleToastHide(Math.max(1200, state.toastHideAt - Date.now()))
}

function hideToast() {
  clearTimeout(state.toastTimer)
  state.toast.hidden = true
  state.toastUrl = ''
}

async function toggleTarget() {
  if (!state.activeUrl) return
  if (cacheEntry(state.activeUrl)) {
    await removeTarget()
  } else {
    await saveTarget()
  }
}

async function removeTarget() {
  const url = state.activeUrl
  if (!url) return
  state.button.classList.add('busy')
  let response
  try {
    response = await chrome.runtime.sendMessage({ type: 'ch:undo', payload: { url } })
  } catch (error) {
    response = { ok: false, error: String(error?.message || error) }
  }
  state.button.classList.remove('busy')
  if (response?.ok) {
    delete state.cache[url]
    hideToast()
    updateIndicator(url)
    renderTags(url)
  }
}

async function saveTarget() {
  if (!state.activeUrl) return
  const url = state.activeUrl
  const title = state.activeTitle
  state.button.classList.add('busy')
  let response
  try {
    response = await chrome.runtime.sendMessage({
      type: 'ch:save',
      payload: { url, title, updatedAt: Date.now() },
    })
  } catch (error) {
    response = { ok: false, queued: true, error: String(error?.message || error) }
  }
  state.button.classList.remove('busy')
  if (response?.ok) {
    const item = response.item || {}
    state.cache[item.url || url] = { ...item, pending: false }
    state.toastUrl = item.url || url
    state.toastCreated = Boolean(response.created)
    updateIndicator(url)
    renderTags(url)
    const existing = !response.created
    showToast({
      title: existing ? `已收藏 · ${item.site || ''}`.trim() : `已收藏 · ${item.site || ''}`.trim(),
      subtitle: item.title || title || url,
      category: item.category || '',
      tags: item.tags || [],
      undoable: Boolean(response.created),
    })
  } else if (response?.queued) {
    state.cache[url] = { ...(state.cache[url] || {}), url, title, pending: true }
    state.toastUrl = url
    state.toastCreated = !cacheEntry(url)
    updateIndicator(url)
    showToast({
      title: '已暂存',
      subtitle: title || url,
      undoable: true,
      ok: false,
    })
  } else {
    showToast({ title: '收藏失败', subtitle: response?.error || '', undoable: false, ok: false })
  }
}

async function undoToast() {
  const url = state.toastUrl
  if (!url) return
  const undo = state.toast.querySelector('.ch-undo')
  undo.disabled = true
  let response
  try {
    response = await chrome.runtime.sendMessage({ type: 'ch:undo', payload: { url } })
  } catch (error) {
    response = { ok: false, error: String(error?.message || error) }
  }
  if (response?.ok) {
    delete state.cache[url]
    if (state.activeUrl === url) {
      updateIndicator(url)
      renderTags(url)
    }
    hideToast()
  } else {
    undo.disabled = false
    showToast({ title: '撤销失败', subtitle: response?.error || '', undoable: false, ok: false })
  }
}

async function refreshCache() {
  try {
    const cache = await chrome.runtime.sendMessage({ type: 'ch:cache' })
    if (cache && typeof cache === 'object') {
      state.cache = cache
      if (state.activeUrl) {
        updateIndicator(state.activeUrl)
        renderTags(state.activeUrl)
      }
    }
  } catch {
    // The service worker may be restarting; keep the previous cache.
  }
}

chrome.runtime.onMessage.addListener((message) => {
  if (message?.type === 'ch:saved') void refreshCache()
})

async function pullFromDesktop() {
  try {
    const result = await chrome.runtime.sendMessage({ type: 'ch:sync' })
    if (result?.ok) await refreshCache()
  } catch {
    // Service worker not ready yet.
  }
}

// The desktop app opens http://127.0.0.1:47821/pair#token=... in the default
// browser. The fragment never reaches the server; this script reads it and
// saves the connection code, then tells the page it is paired.
async function handlePairPage() {
  if (location.origin !== BASE_URL || location.pathname !== '/pair') return
  const token = new URLSearchParams(location.hash.slice(1)).get('token') || ''
  const status = document.getElementById('pair-status')
  if (!token) {
    if (status) {
      status.textContent = '连接信息不完整，请从赛博仓鼠桌面端重新点击「连接浏览器」。'
      status.className = 'error'
    }
    return
  }
  try {
    await chrome.runtime.sendMessage({ type: 'ch:config', patch: { token, port: PORT } })
    const result = await chrome.runtime.sendMessage({ type: 'ch:test' })
    if (result?.ok) {
      await chrome.runtime.sendMessage({ type: 'ch:sync' })
      if (status) {
        status.textContent = '已连接赛博仓鼠，可以关闭此页面。'
        status.className = 'ok'
      }
      history.replaceState(null, '', location.pathname)
    } else if (status) {
      status.textContent = result?.error || '连接失败，请确认桌面端正在运行。'
      status.className = 'error'
    }
  } catch (error) {
    if (status) {
      status.textContent = String(error?.message || error)
      status.className = 'error'
    }
  }
}

if (location.origin === BASE_URL && location.pathname === '/pair') {
  void handlePairPage()
}

void refreshCache()
void pullFromDesktop()
setInterval(() => void refreshCache(), 30_000)
setInterval(() => void pullFromDesktop(), 120_000)

function boot() {
  ensureRoot()
  scan()
  let scheduled = false
  const observer = new MutationObserver((mutations) => {
    let added = false
    for (const mutation of mutations) {
      for (const node of mutation.addedNodes) {
        if (node instanceof Element && !node.closest(`#${HOST_ID}`)) {
          added = true
          break
        }
      }
      if (added) break
    }
    if (added && !scheduled) {
      scheduled = true
      requestAnimationFrame(() => {
        scheduled = false
        scan()
      })
    }
  })
  observer.observe(document.documentElement, { childList: true, subtree: true })
}

if (document.contentType === 'text/html' && !document.documentElement.dataset.cyberHamster) {
  document.documentElement.dataset.cyberHamster = '1'
  // The pairing page has its own UI; don't add hover tags to it.
  if (!(location.origin === BASE_URL && location.pathname === '/pair')) boot()
}
