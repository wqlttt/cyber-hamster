import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { assets, publish, releaseTag } from '../scripts/release.mjs'

const names = [
  'CyberHamster-Windows-x64-Setup.exe',
  'CyberHamster-Windows-x64-Portable.zip',
  'CyberHamster-macOS-universal.dmg',
  'CyberHamster-macOS-universal.zip',
]
const digest = (bytes) => createHash('sha256').update(bytes).digest('hex')

function packages(t) {
  const dir = mkdtempSync(join(tmpdir(), 'hamster-release-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  for (const name of names) writeFileSync(join(dir, name), name)
  return dir
}

test('only a version increase within the push is eligible', () => {
  assert.equal(releaseTag('0.6.0', '0.6.0'), '')
  assert.equal(releaseTag('0.6.1', '0.6.0'), '')
  assert.equal(releaseTag('0.6.9', '0.6.10'), 'v0.6.10')
})

test('all four packages must be present and nonempty before generating checksums', (t) => {
  const dir = packages(t)
  const files = assets(dir)
  assert.equal(files.size, 5)
  assert.equal(files.get('SHA256SUMS.txt').data.toString(), names.map((n) => digest(n) + '  ' + n + '\n').join(''))
  const path = join(dir, names[0])
  writeFileSync(path, '')
  assert.throws(() => assets(dir), /空文件/)
  rmSync(path)
  assert.throws(() => assets(dir), /ENOENT/)
})

function fixture(t) {
  const state = { latest: 'v0.6.0', drafts: [], publications: 0 }
  const request = async (path, method = 'GET', body) => {
    if (path === '/latest') return { tag_name: state.latest }
    if (path === '?per_page=100') return state.drafts
    if (method === 'POST' && !path) {
      assert.equal(body.draft, true)
      assert.equal(body.target_commitish, 'commit')
      const draft = { ...body, id: 12, assets: [] }
      state.drafts.push(draft)
      return draft
    }
    const draft = state.drafts[0]
    if (method === 'POST' && path.startsWith('/12/assets?name=')) {
      const name = path.split('=')[1]
      if (state.fail === name) throw new Error('upload failure')
      draft.assets.push({ name, size: body.length, state: 'uploaded', digest: 'sha256:' + digest(body) })
      return
    }
    assert.equal(path, '/12')
    if (method === 'GET') return draft
    assert.equal(method, 'PATCH')
    assert.deepEqual(body, { draft: false, make_latest: 'true' })
    assert.equal(draft.assets.length, 5)
    state.publications++
    state.latest = draft.tag_name
    return { html_url: 'https://example.com/release' }
  }
  state.run = () => publish({ tag: 'v0.6.1', sha: 'commit', files: assets(packages(t)), notes: 'Notes', request })
  return state
}

test('an interrupted upload preserves the old version and resumes the same draft on retry', async (t) => {
  const state = fixture(t)
  state.fail = names[1]
  await assert.rejects(state.run(), /upload failure/)
  assert.equal(state.latest, 'v0.6.0')
  state.fail = null
  await state.run()
  assert.equal(state.latest, 'v0.6.1')
  await state.run()
  state.latest = 'v0.7.0'
  await state.run()
  assert.equal(state.drafts.length, 1)
  assert.equal(state.publications, 1)
})

test('a bad uploaded hash or a conflicting draft blocks publication', async (t) => {
  const state = fixture(t)
  state.fail = 'SHA256SUMS.txt'
  await assert.rejects(state.run(), /upload failure/)
  state.fail = null
  state.drafts[0].assets[0].digest = 'corrupt'
  await assert.rejects(state.run(), /上传校验失败/)
  state.drafts[0].body = 'manual draft'
  await assert.rejects(state.run(), /发布版本冲突/)
  assert.equal(state.publications, 0)
})
