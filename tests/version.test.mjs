import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import test from 'node:test'
import { compareVersions, readVersion, setVersion } from '../scripts/version.mjs'

const files = ['package.json', 'package-lock.json', 'src-tauri/tauri.conf.json', 'src-tauri/Cargo.toml', 'Cargo.lock']

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'hamster-version-'))
  t.after(() => rmSync(root, { recursive: true, force: true }))
  mkdirSync(join(root, 'src-tauri'))
  for (const file of files) copyFileSync(file, join(root, file))
  return root
}

test('compare stable versions numerically and reject ambiguous or unsafe tags', () => {
  assert.equal(compareVersions('0.9.9', '0.10.0'), -1)
  assert.equal(compareVersions('1.0.0', '0.99.99'), 1)
  assert.equal(compareVersions('1.2.3', '1.2.3'), 0)
  for (const bad of ['1.2', 'v1.2.3', '1.02.3', '1.2.3-rc', '1.2.3+test', '1.2.3\n', null]) {
    assert.throws(() => compareVersions('0.0.1', bad), /X.Y.Z/)
  }
})

test('version command updates only the six application version fields', (t) => {
  const root = fixture(t)
  const current = readVersion()
  const next = `${Number(current.split('.')[0]) + 1}.0.0`
  execFileSync(process.execPath, [resolve('scripts/version.mjs'), next], { cwd: root })
  assert.equal(readVersion(root), next)
  for (const file of files) {
    const before = readFileSync(file, 'utf8').split('\n')
    const after = readFileSync(join(root, file), 'utf8').split('\n')
    assert.equal(after.length, before.length)
    const changes = before.filter((line, i) => line !== after[i])
    assert.equal(changes.length, file === 'package-lock.json' ? 2 : 1)
    for (const line of changes) assert.ok(line.includes(`"${current}"`))
  }
})

test('invalid updates and inconsistent lockfiles leave all files unchanged', (t) => {
  const root = fixture(t)
  const snapshot = () => files.map((file) => readFileSync(join(root, file), 'utf8'))
  const before = snapshot()
  assert.throws(() => setVersion(readVersion(), root), /必须高于/)
  assert.throws(() => setVersion('0.0.0', root), /必须高于/)
  assert.throws(() => setVersion('v1.2.3', root), /X.Y.Z/)
  assert.deepEqual(snapshot(), before)
  const lock = JSON.parse(before[1])
  lock.packages[''].version = '99.0.0'
  writeFileSync(join(root, 'package-lock.json'), JSON.stringify(lock))
  const inconsistent = snapshot()
  assert.throws(() => readVersion(root), /package-lock.json/)
  assert.throws(() => setVersion('1.0.0', root), /package-lock.json/)
  assert.deepEqual(snapshot(), inconsistent)
})
