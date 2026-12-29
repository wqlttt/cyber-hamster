import assert from 'node:assert/strict'
import test from 'node:test'
import { bookmarkRequest, linkTarget } from '../extension/bookmarks.js'
import { panelRequest, syncFloating } from '../extension/panels.js'

const url = 'https://journal.example.org/paper.pdf#page=22'
const target = { url, title: '阅读与记忆' }
const sender = {
  tab: { id: 113, active: true, url: 'https://news.example.org/', title: 'Discover' },
  url: 'https://news.example.org/', frameId: 0,
}
const frame = { url: 'chrome-extension://test/popup.html', frameId: 13, tab: sender.tab }
const bookmark = { ...target, tags: ['已读'], note: '私人笔记', revision: 'first' }
function fixture(t) {
  const sent = []
  const toggles = []
  const state = { hoverSave: true, response: { bookmark } }
  globalThis.chrome = {
    runtime: {
      getURL: file => 'chrome-extension://test/' + file,
      async sendNativeMessage(host, message) {
        assert.equal(host, 'app.cyberhamster.reading')
        sent.push(message)
        return state.response
      },
    },
    tabs: {
      query: async () => [sender.tab],
      sendMessage: async (...args) => toggles.push(args),
    },
    storage: { local: { get: async defaults => ({ ...defaults, hoverSave: state.hoverSave }) } },
  }
  t.after(() => { delete globalThis.chrome })
  return { state, sent, toggles }
}

test('bookmark actions limit fields, preserve PDF location, and surface conflicts', async t => {
  const { state, sent } = fixture(t)
  assert.equal((await bookmarkRequest({ type: 'lookup', ...target, password: 'omit' })).bookmark.note, bookmark.note)
  assert.deepEqual(sent[0], { type: 'lookup', url })
  const edit = { type: 'edit', url, tags: ['新标签'], note: '更新', revision: 'first' }
  await bookmarkRequest({ ...edit, id: 123, extra: '<unsafe>' })
  assert.deepEqual(sent[1], edit)
  state.response = { conflict: true, error: '桌面已修改' }
  await assert.rejects(bookmarkRequest(edit), { conflict: true, message: '桌面已修改' })
  state.response = { added: 0 }
  await assert.rejects(bookmarkRequest({ type: 'save', ...target }), /检查桌面端/)
  await assert.rejects(bookmarkRequest({ type: 'destroy', url }))
  assert.equal(sent.length, 4)
})

test('hover action sends a single safe link only on save and never exposes notes to a content script', async t => {
  const { state, sent } = fixture(t)
  const save = { type: 'hover-save', ...target, tags: ['ignored'] }
  for (const bad of ['chrome://settings/', 'https://journal.example.org/?access_token=x', 'https://127.0.0.1/', 'https://user:pass@example.org/']) {
    assert.equal(linkTarget({ url: bad }), null)
    assert.equal((await panelRequest({ ...save, url: bad }, sender)).ok, false)
  }
  assert.equal(await panelRequest(save, frame), undefined)
  assert.equal(await panelRequest(save, { ...sender, tab: { ...sender.tab, incognito: true } }), undefined)
  state.hoverSave = false
  assert.equal((await panelRequest(save, sender)).ok, false)
  assert.equal(sent.length, 0)
  state.hoverSave = true
  assert.deepEqual(await panelRequest(save, sender), { ok: true, created: false })
  assert.deepEqual(sent[0], { type: 'save', ...target })
  state.response = { bookmark, created: true, token: 'mine' }
  assert.deepEqual(await panelRequest(save, sender), { ok: true, created: true, token: 'mine' })
  state.response = { bookmark: null }
  assert.deepEqual(await panelRequest({ type: 'hover-undo', token: 'mine', url }, sender), { ok: true })
  assert.deepEqual(sent.at(-1), { type: 'undo', url, token: 'mine' })
})

test('only the claimed extension panel receives the chosen link, toggles update independently', async t => {
  const { sent, toggles } = fixture(t)
  const { nonce } = await panelRequest({ type: 'open-panel', target }, sender)
  const claim = { type: 'claim-panel', nonce }
  assert.equal((await panelRequest(claim, { ...frame, tab: { ...sender.tab, id: 11 } })).ok, false)
  assert.deepEqual(await panelRequest(claim, frame), {
    ok: true, page: { url: sender.url, tabId: 113, title: 'Discover' }, target,
  })
  assert.equal((await panelRequest(claim, frame)).ok, false)
  assert.equal(sent.length, 0)
  await syncFloating({ hoverSave: { newValue: false } }, 'local')
  assert.deepEqual(toggles, [[113, { type: 'hover-toggle', hoverSave: false }, { frameId: 0 }]])
})
