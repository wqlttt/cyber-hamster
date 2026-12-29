// Service worker: talks to the local CyberHamster bridge and keeps a copy of
// bookmarks/tags/notes in chrome.storage.local for the hover UI.

import { BASE_URL, PORT, canonicalContentUrl, isHttpUrl, parseTags } from './shared.js'

const STORAGE = {
  config: 'ch_config',
  cache: 'ch_cache',
  cursor: 'ch_cursor',
  pending: 'ch_pending',
  lastSync: 'ch_last_sync',
  error: 'ch_last_error',
}

const DEFAULT_CONFIG = { port: PORT, token: '', enabled: true, intervalMinutes: 15 }

async function getConfig() {
  const result = await chrome.storage.local.get(STORAGE.config)
  return { ...DEFAULT_CONFIG, ...(result[STORAGE.config] || {}) }
}

async function saveConfig(patch) {
  const next = { ...(await getConfig()), ...patch }
  await chrome.storage.local.set({ [STORAGE.config]: next })
  return next
}

async function getCache() {
  const result = await chrome.storage.local.get(STORAGE.cache)
  return result[STORAGE.cache] || {}
}

async function saveCache(cache) {
  await chrome.storage.local.set({ [STORAGE.cache]: cache })
}

async function getPending() {
  const result = await chrome.storage.local.get(STORAGE.pending)
  return result[STORAGE.pending] || {}
}

async function savePending(pending) {
  await chrome.storage.local.set({ [STORAGE.pending]: pending })
}

async function getCursor() {
  const result = await chrome.storage.local.get(STORAGE.cursor)
  return Number(result[STORAGE.cursor]) || 0
}

function baseUrl(config) {
  return `http://127.0.0.1:${config.port || PORT}`
}

async function request(config, path, { method = 'GET', body, timeout = 8000 } = {}) {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), timeout)
  try {
    const response = await fetch(baseUrl(config) + path, {
      method,
      headers: {
        'Content-Type': 'application/json',
        'X-CH-Token': config.token || '',
        'X-CH-Version': chrome.runtime.getManifest().version,
      },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: controller.signal,
    })
    const data = await response.json().catch(() => ({}))
    if (!response.ok) {
      const error = new Error(data.error || `本地服务返回 ${response.status}`)
      error.status = response.status
      throw error
    }
    return data
  } finally {
    clearTimeout(timer)
  }
}

function touchError(error) {
  return chrome.storage.local.set({
    [STORAGE.error]: error ? String(error.message || error) : '',
  })
}

async function ping() {
  try {
    const response = await fetch(`${BASE_URL}/ping`, { cache: 'no-store' })
    return response.ok
  } catch {
    return false
  }
}

/** Save one URL immediately. Queues locally when the desktop app is closed. */
async function saveNow(payload) {
  const config = await getConfig()
  const url = canonicalContentUrl(payload.url)
  if (!isHttpUrl(url)) throw new Error('只支持 http 或 https 链接')
  const now = Date.now()
  const entry = {
    url,
    title: payload.title || '',
    note: payload.note || '',
    tags: parseTags(payload.tags || ''),
    updatedAt: payload.updatedAt || now,
  }
  const cache = await getCache()
  const previous = cache[url]
  const optimistic = {
    url,
    title: entry.title || previous?.title || url,
    note: entry.note || previous?.note || '',
    tags: entry.tags.length ? entry.tags : previous?.tags || [],
    updatedAt: entry.updatedAt,
    pending: true,
  }
  cache[url] = optimistic
  await saveCache(cache)
  try {
    if (!config.token) throw new Error('尚未连接桌面端，请在扩展设置中粘贴连接码')
    const result = await request(config, '/save', { method: 'POST', body: entry })
    cache[url] = { ...result.item, pending: false }
    await saveCache(cache)
    await touchError(null)
    const pending = await getPending()
    delete pending[url]
    await savePending(pending)
    return { ok: true, created: result.created, item: result.item, queued: false }
  } catch (error) {
    // Offline or unpaired: keep the edit so it can be pushed by the next sync.
    const pending = await getPending()
    pending[url] = { ...(pending[url] || {}), ...entry, deleted: false }
    await savePending(pending)
    await touchError(error)
    return {
      ok: false,
      queued: true,
      error: String(error.message || error),
      item: optimistic,
    }
  }
}

/** Undo a just-saved bookmark: delete from the desktop library (to trash) and
 * drop local caches. When the desktop is offline the deletion is queued. */
async function undoNow(url) {
  const target = canonicalContentUrl(url)
  const cache = await getCache()
  delete cache[target]
  await saveCache(cache)
  const pending = await getPending()
  delete pending[target]
  await savePending(pending)
  const config = await getConfig()
  if (!config.token) return { ok: true, queued: true }
  try {
    await request(config, '/delete', { method: 'POST', body: { url: target } })
    await touchError(null)
    return { ok: true, queued: false }
  } catch (error) {
    const offline = await getPending()
    offline[target] = { url: target, deleted: true, updatedAt: Date.now() }
    await savePending(offline)
    await touchError(error)
    return { ok: true, queued: true, error: String(error.message || error) }
  }
}

async function applySyncResponse(result, pending) {
  const cache = await getCache()
  for (const item of result.bookmarks || []) {
    const local = pending[item.url]
    if (local && local.updatedAt > item.updatedAt && !local.deleted) continue
    cache[item.url] = { ...item, pending: false }
  }
  for (const item of result.deleted || []) {
    delete cache[item.url]
  }
  await saveCache(cache)
  if (result.cursor) {
    await chrome.storage.local.set({ [STORAGE.cursor]: result.cursor })
  }
}

/** Pull desktop changes and push queued local edits. */
async function syncNow() {
  const config = await getConfig()
  if (!config.token) return { ok: false, error: '尚未配置连接码' }
  const pending = await getPending()
  const since = await getCursor()
  const bookmarks = Object.values(pending)
    .filter((entry) => !entry.deleted && entry.updatedAt > 0)
    .slice(0, 500)
    .map(({ url, title, note, tags, updatedAt }) => ({ url, title, note, tags, updatedAt }))
  const deletes = Object.values(pending)
    .filter((entry) => entry.deleted)
    .map((entry) => entry.url)
  try {
    const result = await request(config, '/sync', {
      method: 'POST',
      body: { since, bookmarks, deletes },
      timeout: 15000,
    })
    const pushed = new Set(bookmarks.map((b) => b.url))
    for (const url of pushed) delete pending[url]
    await savePending(pending)
    await applySyncResponse(result, pending)
    // Clear tombstones for locally-queued deletes now that the sync delivered them.
    if (pending && typeof pending === 'object') {
      let removed = false
      for (const [url, entry] of Object.entries(pending)) {
        if (entry?.deleted) {
          delete pending[url]
          removed = true
        }
      }
      if (removed) await savePending(pending)
    }
    await chrome.storage.local.set({ [STORAGE.lastSync]: Date.now() })
    await touchError(null)
    return { ok: true, applied: result.applied, received: (result.bookmarks || []).length }
  } catch (error) {
    await touchError(error)
    return { ok: false, error: String(error.message || error) }
  }
}

async function setBadge(text, color = '#0869d8') {
  await chrome.action.setBadgeBackgroundColor({ color })
  await chrome.action.setBadgeText({ text })
}

// Popup requests a save; reuse the same queue path as the hover UI.
chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === 'ch:badge') {
    void setBadge(message.text || '', message.color || '#0869d8').then(() => sendResponse({ ok: true }))
    return true
  }
  return false
})

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  const handle = async () => {
    switch (message?.type) {
      case 'ch:save':
        return saveNow(message.payload || {})
      case 'ch:undo':
        return undoNow(message.payload?.url || '')
      case 'ch:sync':
        return syncNow()
      case 'ch:status': {
        const config = await getConfig()
        const storage = await chrome.storage.local.get([
          STORAGE.cursor,
          STORAGE.lastSync,
          STORAGE.error,
          STORAGE.cache,
        ])
        const cache = storage[STORAGE.cache] || {}
        return {
          configured: Boolean(config.token),
          port: config.port,
          enabled: config.enabled,
          cursor: storage[STORAGE.cursor] || 0,
          lastSync: storage[STORAGE.lastSync] || 0,
          error: storage[STORAGE.error] || '',
          count: Object.keys(cache).length,
          pending: Object.keys(await getPending()).length,
          reachable: await ping(),
        }
      }
      case 'ch:config':
        return saveConfig(message.patch || {})
      case 'ch:cache':
        return getCache()
      case 'ch:test': {
        const config = await getConfig()
        try {
          if (!(await ping())) throw new Error('未检测到赛博仓鼠，请确认桌面应用正在运行')
          const status = await request(config, '/status', { timeout: 5000 })
          return { ok: true, port: config.port, version: status.extensionVersion || '' }
        } catch (error) {
          return { ok: false, error: String(error.message || error) }
        }
      }
      default:
        return { ok: false, error: '未知请求' }
    }
  }
  handle()
    .then(sendResponse)
    .catch((error) => sendResponse({ ok: false, error: String(error.message || error) }))
  return true
})

chrome.alarms.create('ch-sync', { periodInMinutes: 15 })
chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === 'ch-sync') void syncNow()
})
chrome.runtime.onInstalled.addListener(() => {
  void syncNow()
})
chrome.runtime.onStartup.addListener(() => {
  void syncNow()
})

// Toolbar clicks now open the popup (default_popup); the action handler
// above is kept only for browsers/contexts that still dispatch clicks.
