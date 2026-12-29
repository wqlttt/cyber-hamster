import { bookmarkRequest, linkTarget } from './bookmarks.js'
import { pageFor } from './tracker.js'

// A website can discover popup.html. Only an extension-created frame in the
// same tab may claim a single-use ticket after a real click on the mascot.
const tickets = new Map()

export async function panelRequest(message, sender) {
  const tabId = sender.tab?.id
  if (tabId == null || sender.tab.incognito) return
  if (sender.frameId === 0 && /^https?:\/\//.test(sender.url)) {
    if (message.type === 'floating-settings') {
      return chrome.storage.local.get({ floating: true, hoverSave: true, position: { right: true, ratio: 0.7 } })
    }
    if (message.type === 'move-floating' && Number.isFinite(message.ratio)) {
      await chrome.storage.local.set({ position: {
        right: !!message.right, ratio: Math.max(0, Math.min(message.ratio, 1)),
      } })
    }
    if (message.type === 'hover-save' || message.type === 'hover-undo') {
      if (!pageFor(sender.tab)) return { ok: false, error: '此页面不支持悬停收藏。' }
      try {
        if (message.type === 'hover-undo') {
          await bookmarkRequest({ type: 'undo', url: message.url, token: message.token })
          return { ok: true }
        }
        if (!(await chrome.storage.local.get({ hoverSave: true })).hoverSave) {
          return { ok: false, error: '悬停收藏已关闭。' }
        }
        // The website's content script gets a receipt, never desktop notes or tags.
        const { created, token } = await bookmarkRequest({ type: 'save', url: message.url, title: message.title })
        return created ? { ok: true, created: true, token } : { ok: true, created: false }
      } catch (error) {
        return { ok: false, error: error.message }
      }
    }
    if (message.type === 'open-panel') {
      const target = linkTarget(message.target)
      if (message.target && !target) return { ok: false }
      for (const [id, ticket] of tickets) if (ticket.until < Date.now()) tickets.delete(id)
      const nonce = crypto.randomUUID()
      tickets.set(tabId, { nonce, target, until: Date.now() + 10000 })
      return { nonce }
    }
    return
  }
  if (!sender.frameId || sender.url?.split('#')[0] !== chrome.runtime.getURL('popup.html')) return
  if (message.type === 'claim-panel') {
    const ticket = tickets.get(tabId)
    if (!ticket || ticket.nonce !== message.nonce || ticket.until < Date.now()) return { ok: false }
    tickets.delete(tabId)
    return { ok: true, page: pageFor(sender.tab), target: ticket.target }
  }
  if (message.type === 'panel-size' || message.type === 'collapse-panel') {
    await chrome.tabs.sendMessage(tabId, message, { frameId: 0 })
  }
}

export async function syncFloating(changes, area) {
  if (area !== 'local' || (!changes.floating && !changes.hoverSave)) return
  const updates = []
  if (changes.floating) updates.push({ type: 'floating-toggle', floating: changes.floating.newValue !== false })
  if (changes.hoverSave) updates.push({ type: 'hover-toggle', hoverSave: changes.hoverSave.newValue !== false })
  for (const { id } of await chrome.tabs.query({})) {
    // Internal tabs and pages opened before installation have no receiver.
    for (const update of updates) chrome.tabs.sendMessage(id, update, { frameId: 0 }).catch(() => {})
  }
}
