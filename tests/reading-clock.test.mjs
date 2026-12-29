import assert from 'node:assert/strict'
import test from 'node:test'
import { advance, pageFor } from '../extension/tracker.js'

const tab = { id: 7, active: true, url: 'https://arxiv.org/pdf/1234.56789#page=3', title: '论文一' }
const next = { ...tab, id: 8, url: 'https://example.org/paper?id=2', title: '论文二' }

test('reading preserves online PDF anchors and rejects private or sensitive tab metadata', () => {
  assert.deepEqual(pageFor(tab), { tabId: 7, url: tab.url, title: tab.title })
  assert.equal(pageFor({ ...tab, title: ' ' }).title, 'arxiv.org')
  for (const flags of [{ active: false }, { incognito: true }, { discarded: true }, { frozen: true }]) {
    assert.equal(pageFor({ ...tab, ...flags }), null)
  }
  for (const url of [
    '', 'invalid', 'chrome://settings', 'edge://newtab', 'file:///tmp/reading.pdf',
    'http://127.1', 'http://[::1]/', 'http://localhost:4000', 'http://db.lan.', 'http://test.internal',
    'http://192.168.0.1/', 'https://user:pass@example.org/', 'https://login.example.org/?code=abc',
    'https://example.org/#access_token=xyz', 'https://example.org/#/login?%74oken=123',
    'https://example.org/?X-Amz-Signature=abc', 'https://example.org/?a=' + 'a'.repeat(8200),
  ]) assert.equal(pageFor({ ...tab, url }), null, url)
})

test('one active interval, updated titles, repeated visits, navigation and gaps', () => {
  let state = { entries: [], clock: null }
  function at(time, active) {
    state = advance(state.entries, state.clock, pageFor(active), time)
  }
  at(0, tab)
  at(1000, tab)
  at(1000, tab)
  at(3000, { ...tab, title: '更新标题' })
  at(4500, next)
  at(5000, null)
  at(100000, next)
  at(101000, { ...next, url: tab.url, title: '更新标题' })
  at(102000, null)
  assert.deepEqual(state.entries, [
    { url: tab.url, title: '更新标题', ms: 5500, lastAt: 102000, visits: 2 },
    { url: next.url, title: next.title, ms: 1500, lastAt: 101000, visits: 2 },
  ])
  at(105000, next)
  at(1000000, next) // Sleep. No alarm ran.
  at(999000, next) // Clock adjustment.
  at(1000000, null)
  assert.equal(state.entries[0].ms, 2500)
})

test('the oldest and expired records are pruned even while paused', () => {
  const entries = Array.from({ length: 510 }, (_, i) => ({ url: 'https://example.org/' + i, lastAt: 510 - i }))
  const capped = advance(entries, null, null, 1000)
  assert.equal(capped.entries.length, 500)
  assert.deepEqual(capped.entries.at(-1), entries[499])
  assert.deepEqual(advance(entries, null, null, 91 * 86400000).entries, [])
})

// Exercise the actual MV3 listeners with separate durable and session stores.
test('popup actions and browser events serialize across worker restarts without tracking paused or idle time', async (t) => {
  let time = 0, active = tab, idle = 'active', focused = true, queries = 0
  t.mock.method(Date, 'now', () => time)
  const storage = () => {
    let state = {}
    return {
      get: async () => structuredClone(state),
      set: async (data) => Object.assign(state, structuredClone(data)),
    }
  }
  const local = storage(), session = storage()
  const alarms = new Map()
  let interval
  function event() {
    return { addListener(fn) { this.fire = fn } }
  }
  async function boot(id) {
    globalThis.chrome = {
      runtime: { id: 'test', onInstalled: event(), onStartup: event(), onMessage: event() },
      storage: { local, session },
      alarms: {
        onAlarm: event(), get: async (id) => alarms.get(id),
        create: async (id, options) => alarms.set(id, options), clear: async (id) => alarms.delete(id),
      },
      idle: { onStateChanged: event(), queryState: async () => idle, setDetectionInterval(s) { interval = s } },
      windows: {
        WINDOW_ID_NONE: -1, onFocusChanged: event(),
        getLastFocused: async () => ({ id: 1, focused, state: 'normal' }),
      },
      tabs: {
        onUpdated: event(), onActivated: event(), onRemoved: event(), onReplaced: event(),
        query: async (options) => {
          queries++
          assert.deepEqual(options, { active: true, windowId: 1 })
          return [active]
        },
      },
    }
    await import('../extension/background.js?worker=' + id)
  }
  t.after(() => { delete globalThis.chrome })
  const send = (type = 'snapshot', options = {}) => new Promise((reply) => {
    assert.equal(chrome.runtime.onMessage.fire({ type, ...options }, { id: 'test' }, reply), true)
  })
  await boot(1)
  await chrome.runtime.onInstalled.fire()
  assert.deepEqual(await send(), { entries: [], paused: true, started: false, idleSeconds: 120, activeUrl: null })
  assert.equal(queries, 0)
  assert.equal(alarms.size, 0)
  assert.equal((await send('configure', { paused: false, idleSeconds: 60 })).activeUrl, tab.url)
  assert.equal(interval, 60)
  assert.deepEqual([...alarms.values()], [{ periodInMinutes: 0.5 }])
  time = 30000
  chrome.alarms.onAlarm.fire({ name: [...alarms.keys()][0] })
  assert.equal((await send()).entries[0].ms, time)
  await boot(2)
  time = 60000
  idle = 'idle'
  await chrome.idle.onStateChanged.fire(idle)
  time = 800000
  assert.equal((await send()).activeUrl, null)
  idle = 'active'
  await chrome.idle.onStateChanged.fire(idle)
  time += 5000
  focused = false
  await chrome.windows.onFocusChanged.fire(-1)
  time += 60000
  assert.equal((await send()).entries[0].ms, 65000)
  active = next
  focused = true
  await chrome.windows.onFocusChanged.fire(1)
  time += 5000
  const [snapshot, paused] = await Promise.all([send(), send('configure', { paused: true })])
  assert.equal(paused.paused, true)
  assert.equal(paused.activeUrl, null)
  assert.deepEqual(snapshot.entries.map((e) => e.ms), [65000, 5000])
  assert.equal(alarms.size, 0)
  time += 10000
  assert.deepEqual((await send()).entries, snapshot.entries)
  await send('configure', { paused: false })
  await send('remove', { url: next.url })
  idle = 'locked'
  await chrome.idle.onStateChanged.fire(idle)
  time += 5000
  idle = 'active'
  await chrome.idle.onStateChanged.fire(idle)
  time += 2000
  assert.deepEqual((await send()).entries.map((e) => e.url), [tab.url])
  assert.doesNotMatch(JSON.stringify(await session.get()), /example\.org/)
  active = { ...next, url: tab.url }
  chrome.tabs.onUpdated.fire(active.id, { url: active.url }, active)
  assert.equal((await send()).activeUrl, tab.url)
  await send('clear')
  time += 5000
  assert.deepEqual((await send()).entries, [])
  assert.doesNotMatch(JSON.stringify([await session.get(), await local.get()]), /arxiv\.org/)
})
