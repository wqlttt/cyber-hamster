import { nativeRequest } from './bookmarks.js'
import { isChrome } from './chrome-connection.js'
import { pageFor } from './tracker.js'

// The desktop issues a one-use ticket only for a specific, saved URL. Keep
// it inside this panel. Even a same-URL hover target is not a page request.
export function articleOffer(result, page, target) {
  const ticket = result.article_ticket
  if (!isChrome() || target || !Number.isInteger(page?.tabId) || result.bookmark?.url !== page.url ||
      typeof ticket !== 'string' || !/^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i.test(ticket) ||
      /\.pdf$/i.test(new URL(page.url).pathname)) return null
  return { tabId: page.tabId, url: page.url, ticket }
}

export async function sendArticle({ tabId, url, ticket }) {
  async function checkTab() {
    const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true })
    if (document.hidden || tab?.id !== tabId || pageFor(tab)?.url !== url || tab.pendingUrl) {
      throw new Error('当前网页已变化，请在收藏对应的页面重新打开插件。')
    }
  }
  await checkTab()
  let response
  try {
    response = await chrome.tabs.sendMessage(tabId, { type: 'read-article', url }, { frameId: 0 })
  } catch {
    throw new Error('无法读取当前页。请刷新普通网页后重试，PDF 阅读器暂不支持。')
  }
  await checkTab()
  const text = typeof response?.text === 'string' ? response.text.trim() : ''
  const length = Array.from(text).length
  if (response?.url !== url || length > 12000 || length < 100) {
    throw new Error('未找到足够的可见正文。请确认文章已加载，且没有登录或验证提示。')
  }
  const result = await nativeRequest({ type: 'article', url, ticket, text })
  if (result?.ok !== true) throw new Error('仓鼠未确认接收。请在桌面端重新发起读取。')
}
