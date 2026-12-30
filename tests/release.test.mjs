import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import test, { before } from 'node:test'
import { assets, pinTag, publish, releaseTag } from '../scripts/release.mjs'

const windows = 'CyberHamster-Windows-x64-Setup.exe'
const mac = 'CyberHamster-macOS-universal.app.tar.gz'
const names = [
  windows,
  'CyberHamster-Windows-x64-Portable.zip',
  'CyberHamster-macOS-universal.dmg',
  'CyberHamster-macOS-universal.zip',
  mac,
]
const digest = (bytes) => createHash('sha256').update(bytes).digest('hex')
const release = {
  tag: 'v0.6.2', sha: 'commit', repo: 'wqlttt/cyber-hamster', notes: 'Notes',
  intro: '## 新版\r\n\r\n支持**应用内更新**，\r\n查看[说明](https://example.test/)。\r\n\r\n其他内容',
}

// Use the locked CLI with a disposable test key. No network or developer keys.
const signed = []
before(() => {
  const dir = mkdtempSync(join(tmpdir(), 'hamster-sign-'))
  try {
    const key = join(dir, 'test.key')
    const env = { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, HOME: dir, CI: 'true' }
    const signer = (...args) => execFileSync(
      process.execPath, [resolve('node_modules/@tauri-apps/cli/tauri.js'), 'signer', ...args],
      { cwd: dir, env, stdio: 'ignore' }
    )
    signer('generate', '--ci', '-p', 'temporary', '-w', key)
    release.pubkey = readFileSync(key + '.pub', 'utf8').trim()
    env.TAURI_SIGNING_PRIVATE_KEY = readFileSync(key, 'utf8').trim()
    env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = 'temporary'
    for (let i = 0; i < 2; i++) {
      const signatures = {}
      for (const name of [windows, mac]) {
        const file = join(dir, name)
        writeFileSync(file, name)
        signer('sign', '--app-version', '0.6.2', file)
        signatures[name] = readFileSync(file + '.sig', 'utf8').trim()
      }
      signed.push(signatures)
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

function packages(t, run = 0) {
  const dir = mkdtempSync(join(tmpdir(), 'hamster-release-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  for (const name of names) writeFileSync(join(dir, name), name)
  for (const name of [windows, mac]) writeFileSync(join(dir, name + '.sig'), signed[run][name])
  return dir
}

test('only a version increase within the push is eligible', () => {
  assert.equal(releaseTag('0.6.0', '0.6.0'), '')
  assert.equal(releaseTag('0.6.1', '0.6.0'), '')
  assert.equal(releaseTag('0.6.9', '0.6.10'), 'v0.6.10')
})

test('updater manifest has stable versioned URLs and full CLI signatures for all three targets', (t) => {
  const dir = packages(t)
  const files = assets(dir, release)
  assert.equal(files.size, 7)
  const manifest = JSON.parse(files.get('latest.json').data)
  assert.equal(manifest.version, '0.6.2')
  assert.equal(manifest.notes, '支持应用内更新， 查看说明。')
  assert.equal(Object.keys(manifest.platforms).length, 3)
  for (const [platform, name] of [['darwin-aarch64', mac], ['darwin-x86_64', mac], ['windows-x86_64', windows]]) {
    const item = manifest.platforms[platform]
    assert.equal(item.url, 'https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.2/' + name)
    assert.ok(item.signature === signed[0][name])
  }
  const sums = [...names, 'latest.json'].map((n) => digest(files.get(n).data) + '  ' + n + '\n').join('')
  assert.equal(files.get('SHA256SUMS.txt').data.toString(), sums)
  const fallback = assets(dir, { ...release, intro: '' })
  assert.match(JSON.parse(fallback.get('latest.json').data).notes, /新版本/)
})

test('missing files, stale signatures, invalid keys and mismatched signed versions fail closed', (t) => {
  const dir = packages(t)
  assert.throws(() => assets(dir, { ...release, tag: 'v0.6.3' }), /签名或版本/)
  assert.throws(() => assets(dir, { ...release, pubkey: 'invalid' }), /公钥/)
  writeFileSync(join(dir, mac), 'another build')
  assert.throws(() => assets(dir, release), /签名或版本/)
  writeFileSync(join(dir, mac), '')
  assert.throws(() => assets(dir, release), /空文件/)
  rmSync(join(dir, mac))
  assert.throws(() => assets(dir, release), /ENOENT/)
  rmSync(join(dir, windows + '.sig'))
  writeFileSync(join(dir, mac), mac)
  assert.throws(() => assets(dir, release), /ENOENT/)
})

test('editing the version in the trusted comment cannot re-label a signed update', (t) => {
  const dir = packages(t)
  for (const name of [windows, mac]) {
    const packet = Buffer.from(signed[0][name], 'base64').toString().replace('version:0.6.2', 'version:0.6.3')
    writeFileSync(join(dir, name + '.sig'), Buffer.from(packet).toString('base64'))
  }
  assert.throws(() => assets(dir, { ...release, tag: 'v0.6.3' }), /签名或版本/)
})

function fixture(t) {
  const ref = 'refs/tags/' + release.tag
  const state = {
    latest: 'v0.6.1', drafts: [], publications: 0, data: new Map(),
    tag: { ref, object: { type: 'commit', sha: release.sha } }, tagWrites: 0,
  }
  const request = async (path, method = 'GET', body) => {
    if (path === '/git/ref/tags/' + release.tag) {
      assert.equal(method, 'GET')
      return state.tag
    }
    if (path === '/git/refs') {
      assert.equal(method, 'POST')
      assert.deepEqual(body, { ref, sha: release.sha })
      assert.equal(state.tag, null)
      state.tagWrites++
      state.tag = { ref, object: { type: 'commit', sha: body.sha } }
      return state.tag
    }
    if (path === '/releases/latest') return { tag_name: state.latest }
    if (path === '/releases?per_page=100') return state.drafts
    if (method === 'POST' && path === '/releases') {
      assert.equal(body.draft, true)
      assert.equal('target_commitish' in body, false)
      assert.equal(state.tag.object.sha, release.sha)
      const draft = { ...body, target_commitish: 'main', id: 12, assets: [] }
      state.drafts.push(draft)
      return draft
    }
    const draft = state.drafts[0]
    if (method === 'POST' && path.startsWith('/releases/12/assets?name=')) {
      const name = path.split('=')[1]
      if (state.fail === name) throw new Error('upload failure')
      assert.ok(!state.data.has(name), 'never overwrite an existing asset')
      state.data.set(name, body)
      if (state.moveTag === name) state.tag.object.sha = 'another-commit'
      draft.assets.push({ id: state.data.size, name, size: body.length, state: 'uploaded', digest: 'sha256:' + digest(body) })
      return
    }
    if (method === 'GET' && path.startsWith('/releases/assets/')) {
      const asset = draft.assets.find((item) => path === '/releases/assets/' + item.id)
      assert.equal(asset.name, 'latest.json')
      return state.data.get(asset.name)
    }
    assert.equal(path, '/releases/12')
    if (method === 'GET') return draft
    assert.equal(method, 'PATCH')
    assert.deepEqual(body, { draft: false, make_latest: 'true' })
    assert.equal(draft.assets.length, 7)
    state.publications++
    state.latest = draft.tag_name
    return { html_url: 'https://example.com/release' }
  }
  state.pin = () => pinTag({ ...release, request })
  state.run = (run = 0) => publish({ ...release, dir: packages(t, run), request })
  return state
}

test('pin once, then publish by tag without sending the old workflow SHA as target_commitish', async (t) => {
  const state = fixture(t)
  state.tag = null
  await state.pin()
  await state.pin()
  assert.equal(state.tagWrites, 1)
  assert.equal(state.drafts.length, 0)
  assert.equal(state.latest, 'v0.6.1')
  await state.run()
  assert.equal(state.publications, 1)
  assert.equal(state.tag.object.sha, release.sha)
  assert.equal(state.latest, release.tag)
})

test('missing or conflicting remote tags never fall back to main or get overwritten', async (t) => {
  const state = fixture(t)
  state.tag.object.sha = 'other-commit'
  await assert.rejects(state.pin(), /标签与构建提交不一致/)
  await assert.rejects(state.run(), /标签与构建提交不一致/)
  state.tag = null
  await assert.rejects(state.run(), /缺少发布标签/)
  state.latest = 'v0.7.0'
  await state.pin()
  assert.equal(state.tagWrites, 0)
  assert.equal(state.drafts.length, 0)
})

test('tag movement during uploads blocks publication and resuming the draft', async (t) => {
  const state = fixture(t)
  state.moveTag = 'SHA256SUMS.txt'
  await assert.rejects(state.run(), /标签与构建提交不一致/)
  await assert.rejects(state.run(), /标签与构建提交不一致/)
  assert.equal(state.drafts.length, 1)
  assert.equal(state.publications, 0)
})

test('an interrupted upload preserves the old version and resumes the same draft on retry', async (t) => {
  const state = fixture(t)
  state.fail = names[1]
  await assert.rejects(state.run(), /upload failure/)
  assert.equal(state.latest, 'v0.6.1')
  state.fail = null
  await state.run(1)
  assert.equal(state.latest, 'v0.6.2')
  await state.run()
  state.latest = 'v0.7.0'
  await state.run()
  assert.equal(state.drafts.length, 1)
  assert.equal(state.publications, 1)
})

test('retry after manifest upload preserves original valid signatures and matching checksums', async (t) => {
  const state = fixture(t)
  state.fail = 'SHA256SUMS.txt'
  await assert.rejects(state.run(), /upload failure/)
  const existing = state.data.get('latest.json')
  assert.ok(!existing.equals(assets(packages(t, 1), release).get('latest.json').data))
  state.fail = null
  await state.run(1)
  assert.equal(state.publications, 1)
  assert.ok(state.data.get('SHA256SUMS.txt').toString().includes(digest(existing) + '  latest.json\n'))
})

test('a different manifest, bad package hash, or conflicting release never causes replacement', async (t) => {
  const state = fixture(t)
  state.fail = 'SHA256SUMS.txt'
  await assert.rejects(state.run(), /upload failure/)
  state.fail = null
  const existing = state.data.get('latest.json')
  const manifest = JSON.parse(existing)
  manifest.platforms['windows-x86_64'].url = 'https://example.invalid/'
  state.data.set('latest.json', Buffer.from(JSON.stringify(manifest, null, 2) + '\n'))
  await assert.rejects(state.run(), /更新清单/)
  manifest.platforms['windows-x86_64'].signature = signed[0][mac]
  state.data.set('latest.json', Buffer.from(JSON.stringify(manifest)))
  await assert.rejects(state.run(), /签名或版本/)
  state.data.set('latest.json', existing)
  const draft = state.drafts[0]
  draft.assets[0].digest = 'corrupt'
  await assert.rejects(state.run(), /上传校验失败/)
  draft.draft = false
  await assert.rejects(state.run(), /发布版本冲突/)
  draft.draft = true
  draft.target_commitish = 'other-commit'
  await assert.rejects(state.run(), /发布版本冲突/)
  draft.target_commitish = release.sha
  draft.body = 'manual draft'
  await assert.rejects(state.run(), /发布版本冲突/)
  assert.equal(state.publications, 0)
  assert.equal(state.data.size, 6)
})
