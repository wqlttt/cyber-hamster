import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { importReadings, exportText } from '../extension/import.js'
import { parseLinks } from '../ui/src/batch.ts'

const reading = {
  url: 'https://example.org/test.pdf#page=7', title: '论文一',
  ms: 125600, visits: 2, lastAt: new Date(2026, 11, 29, 10, 20).getTime(),
}

test('extension has a stable native host identity, top-frame bubble and no history API', () => {
  const manifest = JSON.parse(readFileSync('extension/manifest.json'))
  const id = createHash('sha256').update(Buffer.from(manifest.key,'base64')).digest('hex')
    .slice(0,32).replace(/./g, n => String.fromCharCode(97 + parseInt(n,16)))
  assert.ok(readFileSync('src-tauri/src/browser.rs', 'utf8').includes('chrome-extension://' + id + '/'))
  assert.equal(manifest.incognito, 'not_allowed')
  assert.deepEqual(manifest.content_scripts, [{
    matches: ['https://*/*', 'http://*/*'], js: ['hover.js', 'floating.js'], run_at: 'document_idle', all_frames: false,
  }])
  assert.equal(manifest.host_permissions, undefined)
  assert.deepEqual(manifest.permissions.sort(), ['alarms','idle','nativeMessaging','storage','tabs'])
})

test('sends only selected fields on explicit import and handles duplicates and errors', async (t) => {
  let request
  const runtime = { sendNativeMessage: async (host, data) => {
    assert.equal(host,'app.cyberhamster.reading')
    request = data
    return { added: 1 }
  }}
  globalThis.chrome = { runtime }
  t.after(() => { delete globalThis.chrome })
  await assert.rejects(importReadings([]))
  assert.equal(request, undefined)
  assert.deepEqual(await importReadings([reading, { ...reading, extra: 'skip me' }]), { added: 1, skipped: 1 })
  assert.equal(request.type, 'import')
  assert.deepEqual(Object.keys(request.items[0]).sort(), ['note','title','url'])
  assert.deepEqual(request.items[0],request.items[1])
  assert.match(request.items[0].note, /阅读时长 2 分钟 5 秒 · 访问 2 次 · 最后阅读 .*2026.*10:20/)
  runtime.sendNativeMessage = async () => ({error:'连接已断开'})
  await assert.rejects(importReadings([reading]), /连接已断开/)
  runtime.sendNativeMessage = async () => { throw new Error('unavailable') }
  await assert.rejects(importReadings([reading]), /浏览器插件/)
})

test('fallback text can be pasted directly into desktop bulk import', () => {
  const text = exportText([reading, {...reading, title:'第二篇 | 综述\n2019',url:'https://example.org/review'}])
  const links = parseLinks(text)
  assert.equal(links.length,2)
  assert.equal(links[0].url,reading.url)
  assert.equal(links[0].title,reading.title)
  assert.match(links[0].note,/阅读时长 2 分钟 5 秒/)
  assert.match(links[1].title,/第二篇.*综述/)
})

test('only a fresh panel in the originating tab may open an embedded reading list', async (t) => {
  const { panelRequest } = await import('../extension/panels.js')
  const url = 'chrome-extension://test/popup.html'
  globalThis.chrome = { runtime: { getURL: () => url } }
  t.after(() => { delete globalThis.chrome })
  const sender = { url: 'https://example.org/', tab: { id: 5 }, frameId: 0 }
  const frame = { url, tab: sender.tab, frameId: 1 }
  const { nonce } = await panelRequest({ type: 'open-panel' }, sender)
  const claim = { type: 'claim-panel', nonce }
  assert.equal((await panelRequest(claim, { ...frame, tab: { id: 6 } })).ok, false)
  assert.equal((await panelRequest({ ...claim, nonce: 'other' }, frame)).ok, false)
  assert.equal((await panelRequest(claim, frame)).ok, true)
  assert.equal((await panelRequest(claim, frame)).ok, false)
  assert.equal(await panelRequest({ type: 'open-panel' }, { ...sender, tab: { id: 9, incognito: true } }), undefined)
})
