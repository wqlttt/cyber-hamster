import { cpSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

export function renderSite(html, release) {
  const { tag_name: tag, draft, prerelease } = release
  if (draft !== false || prerelease !== false || !/^v\d+\.\d+\.\d+$/.test(tag)) {
    throw new Error('官网只能显示已公开的正式版本')
  }
  const label = '<span id="release-label">最新发布说明</span>'
  if (!html.includes(label)) throw new Error('找不到官网版本号位置')
  return html.replace(label, `<span id="release-label">${tag} 发布说明</span>`)
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  const page = renderSite(readFileSync('docs/index.html', 'utf8'), JSON.parse(readFileSync(0, 'utf8')))
  cpSync('docs', 'dist/site', { recursive: true })
  writeFileSync('dist/site/index.html', page)
}
