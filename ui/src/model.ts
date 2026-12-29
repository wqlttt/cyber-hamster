import { pinyin } from 'pinyin-pro'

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
  collection_id?: number | null
  health?: 'ok' | 'gone' | 'restricted' | 'unknown' | null
  checked_at?: number | null
  organizing?: boolean
  organize_error?: string | null
  custom_fields?: number
  saved: number
  starred: boolean
  status: 'pending' | 'ready' | 'unavailable' | 'local'
  summary: string | null
  summary_model: string | null
  summary_source?: 'local' | 'client' | 'server' | 'intro' | 'video' | null
  summarizing: boolean
  summary_error: string | null
  summary_can_retry_text: boolean
  has_cover: boolean
  cover_version: number
  sync_error?: string | null
  custom_cover: boolean
  custom_caption: boolean
  note: string
}
export type Added = { item: Bookmark; created: boolean }
export type Preferences = { monitor: boolean; online: boolean }
export type BridgeStatus = {
  connected: boolean
  port: number
  token: string
  last_seen: number
  extension_version: string | null
}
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
export type Collection = { id: number; name: string; parent: number | null }
export type Filter = {
  type: 'scope' | 'category' | 'tag' | 'collection' | 'health' | 'duplicates' | 'failed'
  name: string
  id?: number
  ids?: Set<number>
}
export function matches(item: Bookmark, filter: Filter) {
  if (filter.type === 'collection')
    return filter.id === 0 ? item.collection_id == null : !!filter.ids?.has(item.collection_id ?? 0)
  if (filter.type === 'duplicates') return !!filter.ids?.has(item.id)
  if (filter.type === 'health') return filter.name === healthLabels[item.health ?? 'unchecked']
  if (filter.type === 'failed') return !!(item.summary_error || item.organize_error)
  if (filter.type === 'tag') return item.tags.includes(filter.name)
  if (filter.type === 'category') return item.category === filter.name
  if (filter.name === scopes[1]) return item.starred
  if (filter.name === scopes[2]) return Date.now() / 1000 - item.saved < 7 * 86400
  return true
}
export const healthLabels = {
  ok: '可访问',
  gone: '疑似失效',
  restricted: '访问受限',
  unknown: '暂时无法判断',
  unchecked: '尚未检查',
}

// These are review candidates only. Preserve the original URL and significant
// query parameters and fragments. Never merge on the basis of this key.
export function duplicateKey(raw: string) {
  try {
    const u = new URL(raw)
    for (const key of Array.from(u.searchParams.keys())) {
      if (/^(utm_.*|gclid|fbclid|msclkid|spm|igshid|mc_cid|mc_eid)$/i.test(key)) u.searchParams.delete(key)
    }
    u.searchParams.sort()
    return u.href
  } catch {
    return raw
  }
}

export function duplicateGroups(items: Bookmark[]) {
  const groups = new Map<string, Bookmark[]>()
  for (const item of items) {
    const key = duplicateKey(item.url)
    const group = groups.get(key)
    if (group) group.push(item)
    else groups.set(key, [item])
  }
  return Array.from(groups.values()).filter((g) => g.length > 1)
}

type SearchText = { title: string; labels: string; all: string; roman?: string; terms?: string[] }
const searchCache = new WeakMap<Bookmark, SearchText>()
const titles = new Intl.Collator('zh-CN')
// Keep phrases together for readings such as 重庆 and 银行. Share conversions
// only during this search so deleted titles aren't retained in a global cache.
function phonetic(text: string, phrases: Map<string, string>) {
  return text.replace(/[\u3400-\u9fff]+/gu, (run) => {
    let value = phrases.get(run)
    if (!value) {
      const syllables = pinyin(run, { type: 'array', toneType: 'none', v: true })
      value = ' ' + syllables.join('') + ' ' + syllables.map((s) => s[0]).join('') + ' '
      phrases.set(run, value)
    }
    return value
  })
}
function indexed(item: Bookmark) {
  let text = searchCache.get(item)
  if (!text) {
    const title = item.title.toLowerCase()
    const labels = [item.site, item.category, item.video?.author, ...item.tags].join(' ').toLowerCase()
    text = {
      title,
      labels,
      all: [title, labels, item.url, item.description, item.note, item.summary, item.video?.caption]
        .join(' ')
        .toLowerCase(),
    }
    searchCache.set(item, text)
  }
  return text
}

// Permit one missing, changed, inserted or transposed letter in a word.
function near(word: string, term: string) {
  if (Math.abs(word.length - term.length) > 1) return false
  let i = 0
  while (i < word.length && word[i] === term[i]) i++
  if (word.length !== term.length)
    return (
      word.slice(i + Number(word.length > term.length)) === term.slice(i + Number(term.length > word.length))
    )
  return (
    word.slice(i + 1) === term.slice(i + 1) ||
    (word[i] === term[i + 1] && word[i + 1] === term[i] && word.slice(i + 2) === term.slice(i + 2))
  )
}
function score(text: SearchText, word: string, phrases: Map<string, string>) {
  if (text.title === word) return 10
  if (text.title.includes(word)) return 8
  if (text.labels.includes(word)) return 6
  if (text.all.includes(word)) return 4
  if (/^[a-zü]{2,}$/i.test(word)) {
    text.roman ??= phonetic(text.title + ' ' + text.labels, phrases)
    if (text.roman.includes(word.replaceAll('ü', 'v'))) return 3
  }
  if (word.length < 2 || word.length > 50) return 0
  if (/^[\u3400-\u9fff]+$/u.test(word) || /^[a-z]{3,}$/i.test(word)) {
    // A bounded gap keeps short, unrelated terms from matching distant letters.
    const field = text.title + ' ' + text.labels
    for (let start = field.indexOf(word[0]); start !== -1; start = field.indexOf(word[0], start + 1)) {
      let i = 1
      for (let pos = start + 1; pos < Math.min(start + word.length + 3, field.length); pos++) {
        if (field[pos] === word[i] && ++i === word.length) return 2
      }
    }
  }
  if (/^[a-z]{4,}$/i.test(word)) {
    text.terms ??= (text.title + ' ' + text.labels).split(/[^a-z]+/i).filter(Boolean)
    if (text.terms.some((t) => near(word, t))) return 1
  }
  return 0
}
export function visibleItems(items: Bookmark[], filter: Filter, query: string, sort: string) {
  const words = query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .map((word) => word.replace(/^#/, ''))
    .filter(Boolean)
  const phrases = new Map<string, string>()
  const ranks = new Map<Bookmark, number>()
  const result = items.filter((item) => {
    if (!matches(item, filter)) return false
    if (!words.length) return true
    const text = indexed(item)
    let rank = 0
    for (const word of words) {
      const points = score(text, word, phrases)
      if (!points) return false
      rank += points
    }
    ranks.set(item, rank)
    return true
  })
  if (sort === 'old') result.reverse()
  else if (sort === 'name') result.sort((a, b) => titles.compare(a.title, b.title))
  else if (words.length) result.sort((a, b) => ranks.get(b)! - ranks.get(a)!)
  if (filter.type === 'duplicates') {
    const keys = new Map(result.map((item) => [item.id, duplicateKey(item.url)]))
    result.sort((a, b) => titles.compare(keys.get(a.id)!, keys.get(b.id)!))
  }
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

// A second scheme belongs to the same destination only as an embedded
// parameter, such as ?next=https://example.org/. Never concatenate two links.
function candidate(value: string) {
  const text = value.trim()
  const start = text.search(/https?:\/\//i)
  if (start < 0) return { url: text }
  const rest = text.slice(start)
  for (const match of rest.matchAll(/https?:\/\//gi)) {
    if (match.index === 0) continue
    const prefix = rest.slice(0, match.index)
    if (!/[?#][^\s<>“”"「」，。！？；、]*=$/u.test(prefix)) {
      return { url: text, error: '检测到多个链接，请一次只粘贴一个网址。' }
    }
  }
  let url = rest.split(/[\s<>“”"「」]/u, 1)[0]
  // Keep punctuation inside Chinese page titles and query values. An ASCII
  // destination followed by a sentence separator is a common pasted share.
  const boundary = url.search(/[，。！？；、]/u)
  if (
    boundary > 0 &&
    (start > 0 ||
      url !== text ||
      (/^[\x21-\x7e]+$/u.test(url.slice(0, boundary)) &&
        (!/[?#]/.test(url) || /^(?:点击|打开|请|查看|快来|复制此链接|$)/u.test(url.slice(boundary + 1)))))
  ) {
    url = url.slice(0, boundary)
  }
  if (start > 0 || url !== text) {
    url = url.replace(/[】》]+$/u, '')
    if (!url.includes('（')) url = url.replace(/）+$/u, '')
    if (!url.includes('(')) url = url.replace(/\)+$/u, '')
  }
  if (/^https?:\/\/(?:v\.douyin\.com\/|(?:[\w-]+\.)*(?:ies)?douyin\.com\/(?:share\/)?video\/)/i.test(url)) {
    url = url.split('复制此链接')[0]
  }
  return { url }
}

export function extract(value: string) {
  return candidate(value).url
}

export function linkInput(value: string): { url: string; share?: string; error?: string } {
  const input = candidate(value)
  const { url } = input
  if (input.error || url === value.trim() || !/复制打开抖音|看看【/.test(value)) return input
  try {
    if (/(^|\.)(?:ies)?douyin\.com$/i.test(new URL(url).hostname)) return { url, share: value }
  } catch {
    // The Rust validator reports malformed input on submission.
  }
  return input
}

type EditFields = Pick<Bookmark, 'title' | 'category' | 'note'> & {
  caption?: string
  tags: string
}

// Compare to the values the user actually saw, not a more recent library refresh.
export function changedEdits(before: EditFields, after: EditFields) {
  const patch: Partial<Omit<EditFields, 'tags'> & { tags: string[] }> = {}
  for (const key of ['title', 'category', 'note', 'caption'] as const) {
    if (after[key] !== undefined && before[key] !== after[key]) patch[key] = after[key]
  }
  if (before.tags !== after.tags) {
    patch.tags = after.tags
      .split(/[,，、\n]/u)
      .map((t) => t.trim())
      .filter(Boolean)
  }
  return patch
}

export type Provider = {
  name: string
  base_url: string
  path: string
  model: string
  auth: 'api_key' | 'bearer'
  mode: 'smart' | 'web_fetch' | 'text'
  stream: boolean
  prompt: string
  fallback?: boolean
}
export const defaultProvider: Provider = {
  name: '',
  base_url: '',
  path: '/v1/messages',
  model: 'claude-opus-5-5',
  auth: 'api_key',
  mode: 'smart',
  stream: false,
  fallback: false,
  prompt: '',
}
export const readMode = { smart: '智能总结', web_fetch: '模型读链接', text: '本机提取正文' }

export function disclosure(p: Pick<Provider, 'mode' | 'fallback'>) {
  if (p.mode === 'smart')
    return '优先发送本机提取的正文。正文不足时会发送网址（含查询参数），必要时再发送标题和网站简介。'
  if (p.mode === 'text') return '只发送本机提取的标题和正文，不另附网址。'
  return p.fallback
    ? '先发送网址（含查询参数）。如需应用代读或读取失败，还会发送本机提取的正文。'
    : '只发送网址（含查询参数），由服务读取网页。'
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
  organize?: boolean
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
  if (!/^https?:\/\//i.test(base_url) || !/^\/[^/]/.test(path) || /[?#@\s]/.test(base_url + path)) return ''
  const suffix = base_url.endsWith('/v1') && path.startsWith('/v1/') ? path.slice(3) : path
  return base_url + suffix
}
