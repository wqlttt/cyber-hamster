import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { compareVersions, readVersion } from './version.mjs'

const packages = [
  'CyberHamster-Windows-x64-Setup.exe',
  'CyberHamster-Windows-x64-Portable.zip',
  'CyberHamster-macOS-universal.dmg',
  'CyberHamster-macOS-universal.zip',
]

export function releaseTag(before, current) {
  return compareVersions(current, before) > 0 ? 'v' + current : ''
}

export function assets(dir) {
  const files = new Map()
  const add = (name, data) => {
    if (!data.length) throw new Error('空文件 ' + name)
    files.set(name, { data, hash: createHash('sha256').update(data).digest('hex') })
  }
  for (const name of packages) add(name, readFileSync(join(dir, name)))
  const sums = packages.map((name) => files.get(name).hash + '  ' + name + '\n').join('')
  add('SHA256SUMS.txt', Buffer.from(sums))
  return files
}

async function github(path, method = 'GET', data) {
  const file = Buffer.isBuffer(data)
  const host = file ? 'uploads.github.com' : 'api.github.com'
  const url = `https://${host}/repos/${process.env.GITHUB_REPOSITORY}/releases${path}`
  const response = await fetch(url, {
    method,
    headers: {
      Authorization: 'Bearer ' + process.env.GH_TOKEN,
      'Content-Type': file ? 'application/octet-stream' : 'application/json',
      Accept: 'application/vnd.github+json',
    },
    body: file ? data : JSON.stringify(data),
  })
  if (!response.ok) throw new Error(`${method} ${path} HTTP ${response.status} ${await response.text()}`)
  return response.json()
}

// Only the release job has a write token. Recheck the published version inside
// its concurrency group: an older, slower build must never replace a newer one.
export async function publish({ tag, sha, files, notes, request = github }) {
  const latest = await request('/latest')
  if (!latest.tag_name.startsWith('v')) throw new Error('无法确认最新正式版本')
  if (compareVersions(tag.slice(1), latest.tag_name.slice(1)) <= 0) {
    console.log('已发布相同或更高版本，跳过 ' + tag)
    return
  }

  const marker = `<!-- desktop-release ${sha} -->`
  const releases = await request('?per_page=100')
  let draft = releases.find((item) => item.tag_name === tag)
  if (!draft) {
    draft = await request('', 'POST', {
      tag_name: tag,
      target_commitish: sha,
      name: '赛博仓鼠 CyberHamster ' + tag,
      body: notes + '\n\n' + marker,
      generate_release_notes: true,
      draft: true,
    })
  }
  // Resume only this commit's automated draft, never edit a manual release.
  if (!draft.draft || draft.prerelease || draft.target_commitish !== sha || !draft.body?.includes(marker)) {
    throw new Error('发布版本冲突 ' + tag)
  }
  for (const [name, { data }] of files) {
    if (!draft.assets.some((a) => a.name === name)) {
      await request(`/${draft.id}/assets?name=${encodeURIComponent(name)}`, 'POST', data)
    }
  }

  const uploaded = await request('/' + draft.id)
  if (!uploaded.draft || uploaded.assets.length !== files.size) throw new Error('草稿状态或文件数异常')
  for (const [name, { data, hash }] of files) {
    const asset = uploaded.assets.find((a) => a.name === name)
    if (asset?.state !== 'uploaded' || asset.size !== data.length || asset.digest !== 'sha256:' + hash) {
      throw new Error('上传校验失败 ' + name)
    }
  }
  const result = await request('/' + draft.id, 'PATCH', { draft: false, make_latest: 'true' })
  console.log('已发布 ' + result.html_url)
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const { BEFORE_SHA: before, GITHUB_SHA: sha, GITHUB_REPOSITORY: repo, GITHUB_RUN_ID: run } = process.env
  if (!/^[a-f0-9]{40}$/.test(before)) throw new Error('缺少推送前的提交 ID')
  const previous = JSON.parse(execFileSync('git', ['show', before + ':package.json'], { encoding: 'utf8' }))
  const tag = releaseTag(previous.version, readVersion())
  if (process.argv[2] === 'plan') {
    console.log('tag=' + tag)
  } else if (process.argv[2] === 'publish' && tag) {
    if (!process.env.GH_TOKEN || !repo || !/^[a-f0-9]{40}$/.test(sha)) throw new Error('缺少发布环境')
    const target = execFileSync('git', ['tag', '--list', tag, '--format=%(objectname)'], { encoding: 'utf8' }).trim()
    if (target && target !== sha) throw new Error('标签已指向其他提交 ' + tag)
    const file = `.github/releases/${tag}.md`
    const intro = existsSync(file) ? readFileSync(file, 'utf8').trim() + '\n\n' : ''
    const notes = intro + `[官网与下载](https://wqlttt.github.io/cyber-hamster/) · [双平台构建与测试](https://github.com/${repo}/actions/runs/${run})`
    await publish({ tag, sha, files: assets('release'), notes })
  } else {
    throw new Error('没有可发布的新版本或命令无效')
  }
}
