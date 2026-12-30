import { execFileSync } from 'node:child_process'
import { createHash, createPublicKey, verify } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { compareVersions, readVersion } from './version.mjs'

const windows = 'CyberHamster-Windows-x64-Setup.exe'
const mac = 'CyberHamster-macOS-universal.app.tar.gz'
const packages = [
  windows,
  'CyberHamster-Windows-x64-Portable.zip',
  'CyberHamster-macOS-universal.dmg',
  'CyberHamster-macOS-universal.zip',
  mac,
]

export function releaseTag(before, current) {
  return compareVersions(current, before) > 0 ? 'v' + current : ''
}

function decode(value) {
  const bytes = Buffer.from(value ?? '', 'base64')
  if (!bytes.length || bytes.toString('base64') !== value) throw new Error('更新签名或公钥格式错误')
  return bytes
}

// The pinned Tauri signer emits base64-wrapped minisign ED packets. Verify
// both the package and the signed file/version comment with Node's OpenSSL.
function checkSignature(name, data, version, pubkey, signature) {
  const key = decode(decode(pubkey).toString().split(/\r?\n/)[1])
  const [, packet, comment, global] = decode(signature).toString().split(/\r?\n/)
  const signed = decode(packet)
  if (
    key.length !== 42 || key.toString('utf8', 0, 2) !== 'Ed' ||
    signed.length !== 74 || signed.toString('utf8', 0, 2) !== 'ED' ||
    !key.subarray(2, 10).equals(signed.subarray(2, 10)) ||
    !comment?.startsWith('trusted comment: ')
  ) {
    throw new Error('更新签名与公钥不匹配 ' + name)
  }
  const publicKey = createPublicKey({
    format: 'jwk',
    key: { kty: 'OKP', crv: 'Ed25519', x: key.subarray(10).toString('base64url') },
  })
  const sig = signed.subarray(10)
  const trusted = comment.slice('trusted comment: '.length)
  const fields = trusted.split('\t')
  if (
    !verify(null, createHash('blake2b512').update(data).digest(), publicKey, sig) ||
    !verify(null, Buffer.concat([sig, Buffer.from(trusted)]), publicKey, decode(global)) ||
    fields.find((s) => s.startsWith('file:')) !== 'file:' + name ||
    fields.find((s) => s.startsWith('version:')) !== 'version:' + version
  ) {
    throw new Error('更新包签名或版本校验失败 ' + name)
  }
}

function summary(intro) {
  const paragraph = intro.replace(/^#{1,6}\s+.*$/gm, '').trim().split(/\r?\n\s*\r?\n/)[0]
  return paragraph.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/[`*_]/g, '').replace(/\s+/g, ' ').trim()
    || '赛博仓鼠有新版本可用。'
}

export function assets(dir, { tag, repo, intro = '', pubkey }, previous) {
  const files = new Map()
  const add = (name, data) => {
    if (!data.length) throw new Error('空文件 ' + name)
    files.set(name, { data, hash: createHash('sha256').update(data).digest('hex') })
  }
  for (const name of packages) add(name, readFileSync(join(dir, name)))
  const version = tag.slice(1)
  const prior = previous && JSON.parse(previous)
  function platform(name, target) {
    const signature = previous ? prior.platforms[target].signature : readFileSync(join(dir, name + '.sig'), 'utf8').trim()
    checkSignature(name, files.get(name).data, version, pubkey, signature)
    return { url: `https://github.com/${repo}/releases/download/${tag}/${name}`, signature }
  }
  const darwin = platform(mac, 'darwin-aarch64')
  const platforms = {
    'darwin-aarch64': darwin,
    'darwin-x86_64': darwin,
    'windows-x86_64': platform(windows, 'windows-x86_64'),
  }
  const manifest = Buffer.from(JSON.stringify({ version, notes: summary(intro), platforms }, null, 2) + '\n')
  if (previous && !manifest.equals(previous)) throw new Error('草稿更新清单与本次发布不一致')
  add('latest.json', manifest)
  const sums = [...files].map(([name, file]) => file.hash + '  ' + name + '\n').join('')
  add('SHA256SUMS.txt', Buffer.from(sums))
  return files
}

async function github(path, method = 'GET', data) {
  const file = Buffer.isBuffer(data)
  const download = path.startsWith('/releases/assets/')
  const host = file ? 'uploads.github.com' : 'api.github.com'
  const url = `https://${host}/repos/${process.env.GITHUB_REPOSITORY}${path}`
  const response = await fetch(url, {
    method,
    headers: {
      Authorization: 'Bearer ' + process.env.GH_TOKEN,
      'Content-Type': file ? 'application/octet-stream' : 'application/json',
      Accept: download ? 'application/octet-stream' : 'application/vnd.github+json',
    },
    body: file ? data : JSON.stringify(data),
  })
  if (response.status === 404 && method === 'GET' && path.startsWith('/git/ref/tags/')) return null
  if (!response.ok) throw new Error(`${method} ${path} HTTP ${response.status} ${await response.text()}`)
  return download ? Buffer.from(await response.arrayBuffer()) : response.json()
}

async function newerThanLatest(tag, request) {
  const latest = await request('/releases/latest')
  if (!latest.tag_name.startsWith('v')) throw new Error('无法确认最新正式版本')
  if (compareVersions(tag.slice(1), latest.tag_name.slice(1)) <= 0) {
    console.log('已发布相同或更高版本，跳过 ' + tag)
    return false
  }
  return true
}

function checkTag(item, tag, sha) {
  if (!item) throw new Error('远端缺少发布标签 ' + tag)
  if (item.ref !== 'refs/tags/' + tag || item.object?.type !== 'commit' || item.object.sha !== sha) {
    throw new Error('远端标签与构建提交不一致 ' + tag)
  }
}

// Pin the push before the long desktop builds. Never move an existing tag.
export async function pinTag({ tag, sha, request = github }) {
  if (!(await newerThanLatest(tag, request))) return
  const existing = await request('/git/ref/tags/' + tag)
  const ref = existing ?? await request('/git/refs', 'POST', { ref: 'refs/tags/' + tag, sha })
  checkTag(ref, tag, sha)
  console.log(`已确认 ${tag} 指向 ${sha}`)
}

// Recheck inside the release concurrency group so a slower build cannot
// replace a newer one. Only a verified remote tag binds the assets to the SHA.
export async function publish({ tag, sha, dir, repo, intro, pubkey, notes, request = github }) {
  if (!(await newerThanLatest(tag, request))) return

  const marker = `<!-- desktop-release ${sha} -->`
  function checkDraft(item) {
    if (!item.draft || item.prerelease || item.tag_name !== tag ||
        ![sha, 'main'].includes(item.target_commitish) || !item.body?.includes(marker)) {
      throw new Error('发布版本冲突 ' + tag)
    }
  }
  const releases = await request('/releases?per_page=100')
  let draft = releases.find((item) => item.tag_name === tag)
  if (draft) checkDraft(draft)

  // Re-signing produces different bytes. Only reuse the original manifest if
  // both signatures verify over this build and all other fields match exactly.
  const old = draft?.assets.find((a) => a.name === 'latest.json')
  if (old && (old.state !== 'uploaded' || old.size > 65536)) throw new Error('草稿更新清单异常')
  const previous = old && (await request('/releases/assets/' + old.id))
  const files = assets(dir, { tag, repo, intro, pubkey }, previous)
  function checkAssets(item) {
    checkDraft(item)
    for (const asset of item.assets) {
      const file = files.get(asset.name)
      if (!file || asset.state !== 'uploaded' || asset.size !== file.data.length || asset.digest !== 'sha256:' + file.hash) {
        throw new Error('上传校验失败 ' + asset.name)
      }
    }
  }
  checkTag(await request('/git/ref/tags/' + tag), tag, sha)
  if (!draft) {
    // GitHub checks workflow permissions for an explicit target_commitish
    // even with an existing tag. main may have changed during the build.
    draft = await request('/releases', 'POST', {
      tag_name: tag,
      name: '赛博仓鼠 CyberHamster ' + tag,
      body: notes + '\n\n' + marker,
      generate_release_notes: true,
      draft: true,
    })
  }
  checkAssets(draft)
  for (const [name, { data }] of files) {
    if (!draft.assets.some((a) => a.name === name)) {
      await request(`/releases/${draft.id}/assets?name=${encodeURIComponent(name)}`, 'POST', data)
    }
  }

  const uploaded = await request('/releases/' + draft.id)
  checkAssets(uploaded)
  if (uploaded.assets.length !== files.size || new Set(uploaded.assets.map((a) => a.name)).size !== files.size) {
    throw new Error('草稿文件数异常')
  }
  checkTag(await request('/git/ref/tags/' + tag), tag, sha)
  const result = await request('/releases/' + draft.id, 'PATCH', { draft: false, make_latest: 'true' })
  console.log('已发布 ' + result.html_url)
}

async function main(command) {
  const { BEFORE_SHA: before, GITHUB_SHA: sha, GITHUB_REPOSITORY: repo, GITHUB_RUN_ID: run } = process.env
  if (!/^[a-f0-9]{40}$/.test(before)) throw new Error('缺少推送前的提交 ID')
  const previous = JSON.parse(execFileSync('git', ['show', before + ':package.json'], { encoding: 'utf8' }))
  const tag = releaseTag(previous.version, readVersion())
  if (command === 'plan') return console.log('tag=' + tag)
  if (!tag || !['pin', 'publish'].includes(command)) throw new Error('没有可发布的新版本或命令无效')
  if (!process.env.GH_TOKEN || !repo || !/^[a-f0-9]{40}$/.test(sha)) throw new Error('缺少发布环境')
  if (execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim() !== sha) throw new Error('检出提交与推送提交不符')
  if (command === 'pin') return pinTag({ tag, sha })

  const file = `.github/releases/${tag}.md`
  const intro = existsSync(file) ? readFileSync(file, 'utf8').trim() + '\n\n' : ''
  const notes = intro + `[官网与下载](https://wqlttt.github.io/cyber-hamster/) · [双平台构建与测试](https://github.com/${repo}/actions/runs/${run})`
  const { pubkey } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).plugins.updater
  await publish({ tag, sha, dir: 'release', repo, intro, pubkey, notes })
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  await main(process.argv[2])
}
