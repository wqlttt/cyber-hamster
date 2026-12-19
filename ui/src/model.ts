export type Metadata = {
  url: string
  site: string
  title: string
  description: string
  category: string
  tags: string[]
  image: string | null
  video?: {
    caption: string | null
    author: string | null
    from_share: boolean
  }
}
export type Bookmark = Metadata & {
  id: number
  saved: number
  starred: boolean
  status: 'pending' | 'ready' | 'unavailable' | 'local'
  summary: string | null
  summary_model: string | null
  summarizing: boolean
  summary_error: string | null
  has_cover: boolean
  custom_cover: boolean
  custom_caption: boolean
  note: string
}
export type Added = { item: Bookmark; created: boolean }
export type Preferences = { monitor: boolean; online: boolean }
export const categories = [
  '知识学习',
  '开发技术',
  '设计灵感',
  '影音娱乐',
  '阅读写作',
  '生活方式',
  '实用工具',
  '未分类',
]
export const samples = [
  ['维基百科', 'https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5'],
  ['GitHub', 'https://github.com/rust-lang/rust'],
  ['Figma', 'https://www.figma.com/'],
]
export const scopes = ['全部收藏', '星标收藏', '最近 7 天']
export type Filter = { type: 'scope' | 'category' | 'tag'; name: string }
export function matches(item: Bookmark, filter: Filter) {
  if (filter.type === 'tag') return item.tags.includes(filter.name)
  if (filter.type === 'category') return item.category === filter.name
  if (filter.name === scopes[1]) return item.starred
  if (filter.name === scopes[2]) return Date.now() / 1000 - item.saved < 7 * 86400
  return true
}
export function visibleItems(items: Bookmark[], filter: Filter, query: string, sort: string) {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  const result = items.filter((item) => {
    if (!matches(item, filter)) return false
    const text = [
      item.title,
      item.site,
      item.url,
      item.category,
      item.description,
      item.note,
      item.summary,
      item.video?.author,
      item.video?.caption,
      ...item.tags,
    ]
      .join(' ')
      .toLowerCase()
    return words.every((word) => text.includes(word.replace(/^#/, '')))
  })
  if (sort === 'old') result.reverse()
  if (sort === 'name') result.sort((a, b) => a.title.localeCompare(b.title, 'zh-CN'))
  return result
}
export function dateLabel(seconds: number) {
  const time = new Date(seconds * 1000)
  const days = (Date.now() - time.getTime()) / 86400000
  if (days >= 0 && days < 1 / 1440) return '刚刚'
  if (time.toDateString() === new Date().toDateString()) return '今天'
  return time.toLocaleDateString('zh-CN', {
    ...(time.getFullYear() !== new Date().getFullYear() && { year: 'numeric' }),
    month: 'short',
    day: 'numeric',
  })
}

export function extract(value: string) {
  const text = value.trim()
  const matches = text.match(/https?:\/\/[^\s<>“”"「」]+/giu)
  if (matches?.length !== 1 || (!/\s/u.test(text) && text === matches[0])) return text
  return matches[0].replace(/[，。！？；、）】》]+$/u, '')
}

export function linkInput(value: string) {
  const url = extract(value)
  if (url === value.trim() || !/复制打开抖音|看看【/.test(value)) return { url }
  try {
    if (/(^|\.)(?:ies)?douyin\.com$/i.test(new URL(url).hostname)) {
      return { url: url.split('复制此链接')[0], share: value }
    }
  } catch {
    // The Rust validator reports malformed or ambiguous input on submission.
  }
  return { url }
}

export type Provider = {
  name: string
  base_url: string
  path: string
  model: string
  auth: 'api_key' | 'bearer'
  mode: 'web_fetch' | 'text'
  prompt: string
}
export const defaultProvider: Provider = {
  name: '',
  base_url: '',
  path: '/v1/messages',
  model: 'claude-opus-5-5',
  auth: 'api_key',
  mode: 'web_fetch',
  prompt: '',
}
export type Profile = Provider & {
  id: string
  needs_key?: boolean
  use_keychain?: boolean
  has_keychain?: boolean
}
export type AISettings = {
  active: string | null
  automatic: boolean
  auto_video?: boolean
  profiles: Profile[]
}

// A pasted full Messages URL takes precedence over the default path.
export function splitEndpoint(base: string, path: string) {
  const clean = base.trim().replace(/\/+$/, '')
  const match = clean.match(/^(https?:\/\/[^/?#]+(?:\/[^?#]*?)?)(\/v1\/messages?)$/i)
  return { base_url: match?.[1] || clean, path: match?.[2] || path.trim() }
}

export function endpoint(provider: Pick<Provider, 'base_url' | 'path'>) {
  const { base_url, path } = splitEndpoint(provider.base_url, provider.path)
  if (!/^https?:\/\//i.test(base_url) || !/^\/[^/]/.test(path) || /[?#@\s]/.test(base_url + path))
    return ''
  const suffix = base_url.endsWith('/v1') && path.startsWith('/v1/') ? path.slice(3) : path
  return base_url + suffix
}
