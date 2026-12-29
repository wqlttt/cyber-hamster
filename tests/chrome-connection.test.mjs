import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { checkChrome, isChrome } from '../extension/chrome-connection.js'

const manifest = JSON.parse(readFileSync('extension/manifest.json'))
const browser = { userAgent: 'Chrome/140.0', userAgentData: { brands: [{ brand: 'Google Chrome' }] } }
const ready = { ok: true, version: '0.6.3-beta.3' }
const popup = { id: 'test', url: 'chrome-extension://test/popup.html' }

function fixture(t) {
  const original = Object.getOwnPropertyDescriptor(globalThis, 'navigator')
  const requests = []
  const runtime = {
    id: popup.id,
    getURL: file => 'chrome-extension://test/' + file,
    getManifest: () => manifest,
    sendNativeMessage: async (host, message) => {
      requests.push({ host, message })
      return ready
    },
  }
  Object.defineProperty(globalThis, 'navigator', { value: { ...browser }, configurable: true })
  globalThis.chrome = { runtime }
  t.after(() => {
    delete globalThis.chrome
    if (original) Object.defineProperty(globalThis, 'navigator', original)
    else delete globalThis.navigator
  })
  return { runtime, requests }
}

test('Chrome setup is limited to Chrome and needs native messaging', async t => {
  const { runtime, requests } = fixture(t)
  assert.ok(isChrome(browser))
  assert.ok(isChrome({ userAgent: 'HeadlessChrome/140.0', userAgentData: { brands: [{ brand: 'Chromium' }] } }))
  for (const agent of ['Chrome/140.0 Edg/140.0', 'Chrome/140.0 OPR/120.0', 'Chrome/140.0 Vivaldi/7.0']) {
    navigator.userAgent = agent
    assert.equal((await checkChrome()).state, 'unsupported')
  }
  assert.equal(isChrome({ ...browser, brave: {} }), false)
  assert.equal(isChrome({ ...browser, userAgentData: { brands: [{ brand: 'Microsoft Edge' }] } }), false)
  navigator.userAgent = browser.userAgent
  delete runtime.sendNativeMessage
  assert.equal((await checkChrome()).state, 'unsupported')
  assert.deepEqual(requests, [])
})

test('install and panel share one version-only ping, without reading a tab or the reading library', async t => {
  const { runtime, requests } = fixture(t)
  const event = () => ({ addListener(listener) { this.fire = listener } })
  Object.assign(runtime, { onInstalled: event(), onStartup: event(), onMessage: event() })
  const reads = []
  Object.assign(chrome, {
    storage: {
      local: { get: async keys => { reads.push(keys); return {} } },
      session: { get: async () => ({}) },
    },
    alarms: { onAlarm: event(), clear: async () => {} },
    idle: { onStateChanged: event() },
    windows: { onFocusChanged: event() },
    tabs: {
      onActivated: event(), onRemoved: event(), onUpdated: event(), onReplaced: event(),
      query: async () => { reads.push('tab'); return [] },
    },
  })
  await import('../extension/background.js?test=chrome')
  const message = { type: 'check-chrome', url: 'https://example.org/ignored' }
  for (const sender of [{ ...popup, id: 'other' }, { ...popup, url: message.url }, { ...popup, tab: { incognito: true } }]) {
    assert.equal(runtime.onMessage.fire(message, sender, assert.fail), undefined)
  }
  assert.deepEqual(requests, [])
  const install = runtime.onInstalled.fire({ reason: 'install' })
  const panel = new Promise(reply => assert.equal(runtime.onMessage.fire(message, popup, reply), true))
  await install
  assert.deepEqual(await panel, { state: 'ready', version: ready.version })
  assert.deepEqual(reads, [])
  assert.deepEqual(requests, [{
    host: 'app.cyberhamster.reading',
    message: { type: 'ping', version: manifest.version },
  }])
  await runtime.onInstalled.fire({ reason: 'update' })
  assert.equal(requests.length, 2)
  await runtime.onStartup.fire()
  await chrome.tabs.onActivated.fire()
  assert.equal(requests.length, 2)
})

test('unsupported desktop replies and transport failures never leave a stale success on retry', async t => {
  const { runtime } = fixture(t)
  assert.equal((await checkChrome()).state, 'ready')
  for (const reply of [undefined, { ok: true }, { version: ready.version }, { ok: 1, version: ready.version },
    { ok: true, version: ' ' }, { ok: true, version: 1 }, { error: '浏览器请求格式有误，请检查仓鼠版本。' }]) {
    runtime.sendNativeMessage = async () => reply
    assert.equal((await checkChrome()).state, 'incompatible')
  }
  runtime.sendNativeMessage = async () => { throw new Error('Host not found') }
  assert.equal((await checkChrome()).state, 'offline')
  t.mock.timers.enable({ apis: ['setTimeout'] })
  runtime.sendNativeMessage = () => new Promise(() => {})
  const stalled = checkChrome()
  t.mock.timers.tick(10000)
  assert.equal((await stalled).state, 'offline')
  runtime.sendNativeMessage = async () => ready
  assert.equal((await checkChrome()).state, 'ready')
})

test('a site embedding the popup cannot trigger a connection check without a valid panel claim', async t => {
  const { runtime, requests } = fixture(t)
  const messages = []
  globalThis.window = { top: {} }
  globalThis.location = { hash: '#invalid' }
  t.after(() => {
    delete globalThis.window
    delete globalThis.location
  })
  runtime.sendMessage = async message => {
    messages.push(message)
    return { ok: false }
  }
  await import('../extension/popup.js?test=untrusted')
  assert.deepEqual(messages, [{ type: 'claim-panel', nonce: 'invalid' }])
  assert.deepEqual(requests, [])
})
