import { pageFor } from './tracker.js'

export async function nativeRequest(request) {
  let response
  try {
    response = await chrome.runtime.sendNativeMessage('app.cyberhamster.reading', request)
  } catch {
    throw new Error('请打开仓鼠桌面端，在「设置 → 浏览器插件」中连接当前浏览器。')
  }
  if (response?.error) {
    const error = new Error(response.error)
    error.conflict = response.conflict === true
    throw error
  }
  return response
}

// Use the same URL restrictions for link actions and tab saves as for reading
// history. Never pass a raw browser tab or a website-provided object to native.
export function linkTarget(link) {
  if (typeof link?.url !== 'string') return null
  const title = typeof link.title === 'string' ? link.title.replace(/[\r\n\t]/g, ' ') : ''
  const page = pageFor({ active: true, url: link.url, title })
  return page && { url: page.url, title: page.title }
}

export async function bookmarkRequest(message) {
  const target = linkTarget(message)
  if (!target) throw new Error('此链接不支持收藏，或网址含敏感参数。')
  const { type, revision, tags, note, token } = message
  const request = { type, url: target.url }
  switch (type) {
    case 'lookup': break
    case 'save': request.title = target.title; break
    case 'edit': Object.assign(request, { revision, tags, note }); break
    case 'undo': request.token = token; break
    default: throw new Error('未知收藏操作。')
  }
  const result = await nativeRequest(request)
  const item = result?.bookmark
  if (item === null && (type === 'lookup' || type === 'undo')) return result
  if (!item || type === 'undo' || typeof item.url !== 'string' || typeof item.title !== 'string' ||
      typeof item.revision !== 'string' || !Array.isArray(item.tags) || typeof item.note !== 'string' ||
      !item.tags.every(tag => typeof tag === 'string')) {
    throw new Error('未收到收藏结果，请检查桌面端版本和收藏库。')
  }
  return result
}
