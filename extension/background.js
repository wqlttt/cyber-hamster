import { advance, pageFor } from './tracker.js'
import { panelRequest, syncFloating } from './panels.js'
import { checkChrome } from './chrome-connection.js'

const alarm = 'reading-checkpoint'
const defaults = { paused: true, idleSeconds: 120, started: false }
const commands = ['configure', 'snapshot', 'remove', 'clear']
let interval

async function foreground(seconds) {
  if (await chrome.idle.queryState(seconds) !== 'active') return null
  const win = await chrome.windows.getLastFocused()
  if (!win.focused || win.incognito || win.state === 'minimized') return null
  const [tab] = await chrome.tabs.query({ active: true, windowId: win.id })
  return pageFor(tab)
}

async function update(event, now) {
  const [{ reading = { ...defaults }, entries = [] }, { clock = null }] = await Promise.all([
    chrome.storage.local.get(['reading', 'entries']),
    chrome.storage.session.get('clock'),
  ])
  if (event.type === 'configure') {
    if (typeof event.paused === 'boolean') {
      reading.paused = event.paused
      if (!reading.paused) reading.started = true
    }
    if ([60, 120, 300].includes(event.idleSeconds)) reading.idleSeconds = event.idleSeconds
  }
  const seconds = reading.paused ? 0 : reading.idleSeconds
  if (interval !== seconds) {
    if (seconds) {
      chrome.idle.setDetectionInterval(seconds)
      // A worker may wake for every alarm. Recreating it each time would
      // postpone the next checkpoint indefinitely on busy pages.
      if (!(await chrome.alarms.get(alarm))) await chrome.alarms.create(alarm, { periodInMinutes: 0.5 })
    } else {
      await chrome.alarms.clear(alarm)
    }
    interval = seconds
  }
  const page = !seconds || event.stop ? null : await foreground(seconds).catch(() => null)
  const next = advance(entries, clock, page, now, event)
  if (clock !== next.clock) await chrome.storage.session.set({ clock: next.clock })
  if (clock?.url || event.type === 'configure' || next.entries.length !== entries.length) {
    await chrome.storage.local.set({ reading, entries: next.entries })
  }
  if (event.type) {
    return {
      ...reading,
      activeUrl: next.clock?.url || null,
      entries: next.entries.sort((a, b) => b.ms - a.ms || b.lastAt - a.lastAt),
    }
  }
}

// Serialize browser events and popup edits. An earlier tab query must never
// overwrite a subsequent pause, deletion or focus change.
let pending = Promise.resolve()
function observe(event = {}) {
  const now = Date.now()
  pending = pending.then(() => {
    if (interval === 0 && !event.type) return
    return update(event, now)
  }).catch(() => ({ error: '无法保存阅读记录，请检查浏览器的本地存储。' }))
  return pending
}

chrome.runtime.onInstalled.addListener((details) => {
  // The injected button only needs a position. History stays in trusted contexts.
  chrome.storage.local.setAccessLevel?.({ accessLevel: 'TRUSTED_CONTEXTS' })
  // A first install has no running clock to resume. Do not look up any tab
  // or history to verify the desktop connection.
  const check = checkChrome()
  if (details?.reason === 'install') return check
  return Promise.all([check, observe()])
})
chrome.storage.onChanged?.addListener(syncFloating)
chrome.runtime.onStartup.addListener(() => observe())
chrome.alarms.onAlarm.addListener(({ name }) => {
  if (name === alarm) observe()
})
chrome.idle.onStateChanged.addListener((state) => observe({ stop: state !== 'active' }))
chrome.windows.onFocusChanged.addListener((id) => observe({ stop: id === chrome.windows.WINDOW_ID_NONE }))
chrome.tabs.onActivated.addListener(() => observe())
chrome.tabs.onRemoved.addListener(() => observe())
chrome.tabs.onReplaced.addListener(() => observe())
chrome.tabs.onUpdated.addListener((id, change, tab) => {
  if (tab.active && ('url' in change || 'title' in change || 'discarded' in change || 'frozen' in change)) {
    observe({ navigation: 'url' in change ? id : null })
  }
})
chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.id !== chrome.runtime.id) return
  if (message?.type === 'check-chrome') {
    if (sender.tab?.incognito || sender.url?.split('#')[0] !== chrome.runtime.getURL('popup.html')) return
    checkChrome().then(reply)
    return true
  }
  if (!commands.includes(message?.type)) {
    panelRequest(message, sender).then(reply, () => reply({ ok: false }))
    return true
  }
  if (sender.url && sender.url.split('#')[0] !== chrome.runtime.getURL('popup.html')) return
  observe(message).then(reply)
  return true
})
