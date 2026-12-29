import { nativeRequest } from './bookmarks.js'

function note({ ms, visits, lastAt }) {
  const seconds = Math.max(1, Math.floor(ms / 1000))
  const duration = [
    seconds >= 3600 && Math.floor(seconds / 3600) + ' 小时',
    seconds % 3600 >= 60 && Math.floor((seconds % 3600) / 60) + ' 分钟',
    seconds % 60 && seconds % 60 + ' 秒',
  ].filter(Boolean).join(' ')
  const date = new Date(lastAt).toLocaleString('zh-CN', {
    year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false,
  })
  return '阅读时长 ' + duration + ' · 访问 ' + visits + ' 次 · 最后阅读 ' + date
}

function drafts(entries) {
  if (!entries.length || entries.length > 500) throw new Error('请选择 1 到 500 条记录')
  return entries.map((entry) => ({
    url: entry.url,
    title: entry.title.replace(/[\r\n\t]/g, ' ').trim(),
    note: note(entry),
  }))
}

export async function importReadings(entries) {
  const items = drafts(entries)
  const reply = await nativeRequest({ type: 'import', items })
  if (!Number.isInteger(reply?.added) || reply.added < 0 || reply.added > items.length)
    throw new Error('仓鼠没有返回导入结果，请查看收藏库后重试。')
  return { added: reply.added, skipped: items.length - reply.added }
}

// Compatible with the desktop bulk import on versions without native messaging.
export function exportText(entries) {
  return drafts(entries).map(({ title, url, note }) =>
    [title.replaceAll('|', '｜').replace(/https?:\/\//ig, ''), url.replaceAll('|', '%7C'), note].join('\t'),
  ).join('\n')
}
