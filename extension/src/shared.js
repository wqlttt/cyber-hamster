// Pure helpers shared by the content script and the service worker.
// No DOM or chrome.* access here so they can run in Node tests too.

export const PORT = 47821
export const BASE_URL = `http://127.0.0.1:${PORT}`

const TRACKING_PARAMS = /^(utm_.*|gclid|fbclid|msclkid|spm|igshid|mc_cid|mc_eid)$/i

export function stripTracking(raw) {
  try {
    const url = new URL(raw)
    for (const key of Array.from(url.searchParams.keys())) {
      if (TRACKING_PARAMS.test(key)) url.searchParams.delete(key)
    }
    return url.toString()
  } catch {
    return raw
  }
}

const PROFILE_RULES = [
  [/^https?:\/\/(?:www\.|m\.)?v2ex\.com\/member\/([\w.-]+)/i, 'https://www.v2ex.com/member/$1'],
  [/^https?:\/\/(?:www\.|m\.)?github\.com\/([A-Za-z0-9-]+)\/?$/i, 'https://github.com/$1'],
  [/^https?:\/\/(?:www\.)?youtube\.com\/(@[\w.%+-]+)\/?.*$/i, 'https://www.youtube.com/$1'],
  [/^https?:\/\/(?:www\.|m\.)?bilibili\.com\/space\/(\d+).*$/i, 'https://space.bilibili.com/$1'],
  [/^https?:\/\/(?:www\.)?zhihu\.com\/people\/([\w-]+).*$/i, 'https://www.zhihu.com/people/$1'],
  [/^https?:\/\/(?:www\.)?juejin\.cn\/user\/(\d+).*$/i, 'https://juejin.cn/user/$1'],
  [/^https?:\/\/(?:x|twitter)\.com\/([A-Za-z0-9_]+)\/?$/i, 'https://x.com/$1'],
  [/^https?:\/\/(?:www\.|old\.)?reddit\.com\/(?:user|u)\/([\w-]+).*$/i, 'https://www.reddit.com/user/$1/'],
]

/** Normalize well-known profile URLs the way utags does. Other URLs keep their path. */
export function canonicalProfileUrl(raw) {
  for (const [pattern, replacement] of PROFILE_RULES) {
    if (pattern.test(raw)) return raw.replace(pattern, replacement)
  }
  return raw
}

const CONTENT_RULES = [
  [/^https?:\/\/(?:www\.|m\.)?youtube\.com\/watch\?v=([\w-]+).*$/i, 'https://www.youtube.com/watch?v=$1'],
  [/^https?:\/\/(?:www\.)?youtube\.com\/shorts\/([\w-]+).*$/i, 'https://www.youtube.com/shorts/$1'],
  [/^https?:\/\/(?:www\.|m\.)?bilibili\.com\/video\/(BV[\w]+).*$/i, 'https://www.bilibili.com/video/$1'],
  [/^https?:\/\/(?:www\.)?zhihu\.com\/question\/(\d+)\/answer\/(\d+).*$/i, 'https://www.zhihu.com/question/$1/answer/$2'],
  [/^https?:\/\/(?:www\.)?zhuanlan\.zhihu\.com\/p\/(\d+).*$/i, 'https://zhuanlan.zhihu.com/p/$1'],
  [/^https?:\/\/(?:www\.)?xiaohongshu\.com\/explore\/([\w]+).*$/i, 'https://www.xiaohongshu.com/explore/$1'],
  [/^https?:\/\/(?:www\.)?douyin\.com\/video\/(\d+).*$/i, 'https://www.douyin.com/video/$1'],
  [/^https?:\/\/(?:www\.)?reddit\.com\/(r\/\w+\/comments\/\w+)\/.*$/i, 'https://www.reddit.com/$1/'],
  [/^https?:\/\/(?:www\.)?news\.ycombinator\.com\/item\?id=(\d+).*$/i, 'https://news.ycombinator.com/item?id=$1'],
]

/** Remove tracking parameters and per-site volatile suffixes. */
export function canonicalContentUrl(raw) {
  const cleaned = stripTracking(raw)
  for (const [pattern, replacement] of CONTENT_RULES) {
    if (pattern.test(cleaned)) return cleaned.replace(pattern, replacement)
  }
  return cleaned
}

export function isHttpUrl(raw) {
  try {
    const url = new URL(raw)
    return url.protocol === 'http:' || url.protocol === 'https:'
  } catch {
    return false
  }
}

export function sameOrigin(raw) {
  try {
    return new URL(raw).origin === location.origin
  } catch {
    return false
  }
}

export function parseTags(input) {
  return Array.from(
    new Set(
      String(input || '')
        .split(/[,，、;；\s]+/u)
        .map((tag) => tag.trim().replace(/^#+/, ''))
        .filter((tag) => tag && tag.length <= 64),
    ),
  ).slice(0, 24)
}

export function titleFromElement(element, fallback = '') {
  const attr = element?.getAttribute?.('data-utags_title')
  if (attr && attr.trim()) return attr.trim().slice(0, 500)
  const text = (element?.textContent || fallback || '').replace(/\s+/g, ' ').trim()
  return text.slice(0, 500)
}
