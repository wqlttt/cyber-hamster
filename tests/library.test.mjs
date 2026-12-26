import test from 'node:test'
import assert from 'node:assert/strict'
import {
  changedEdits,
  extract,
  linkInput,
  visibleItems,
  samples,
  defaultProvider,
  endpoint,
  splitEndpoint,
} from '../ui/src/model.ts'

const [wiki, github] = samples
const items = [
  {
    title: '维基百科',
    url: wiki[1],
    site: wiki[0],
    category: '知识学习',
    tags: ['百科', '中文'],
    saved: Date.now() / 1000,
    description: '百科全书',
    note: '参考资料',
    starred: false,
  },
  {
    title: 'rust-lang/rust',
    url: github[1],
    site: github[0],
    category: '开发技术',
    tags: ['开源', 'Rust'],
    saved: 1,
    description: 'rustlang',
    note: '',
    starred: true,
  },
]
const all = { type: 'scope', name: '全部收藏' }
test('preserve the Douyin text for local extraction without passing unrelated text', () => {
  const url = 'https://v.douyin.com/AbCdEf/'
  const share = '6.32 复制打开抖音，看看【小陈的作品】一周家常菜 #做饭\n' + url + '\n03/23 abc:/'
  assert.deepEqual(linkInput(share), { url, share })
  assert.deepEqual(linkInput(share.replace('/\n03/23 abc:/', '/复制此链接，打开抖音')), {
    url,
    share: share.replace('/\n03/23 abc:/', '/复制此链接，打开抖音'),
  })
  assert.deepEqual(linkInput('别的文案 ' + url), { url })
  assert.deepEqual(linkInput('复制打开抖音 ' + wiki[1]), { url: wiki[1] })
  assert.deepEqual(linkInput(url), { url })
})
test('search a saved video by its author and caption', () => {
  const clip = { ...items[0], video: { author: '早安厨房', caption: '电饭锅蛋糕' } }
  assert.deepEqual(visibleItems([clip], all, '早安 蛋糕', 'new'), [clip])
})
test('extract a single link without guessing between several destinations', () => {
  assert.equal(extract('分享文章「维基百科」 ' + wiki[1] + ' 去看看'), wiki[1])
  assert.equal(extract('  ' + wiki[1] + '  '), wiki[1])
  assert.equal(extract('https://example.com/a?q=wiki#123'), 'https://example.com/a?q=wiki#123')
  const ambiguous = wiki[1] + ' ' + github[1]
  assert.equal(extract(ambiguous), ambiguous)
})
test('combine tags, notes and case-insensitive full text', () => {
  assert.deepEqual(visibleItems(items, all, '#中文 参考资料', 'new'), [items[0]])
  assert.deepEqual(visibleItems(items, all, 'GitHub RUST 开源', 'new'), [items[1]])
  assert.deepEqual(visibleItems(items, { type: 'category', name: '知识学习' }, 'Rust', 'new'), [])
  assert.deepEqual(visibleItems(items, { type: 'tag', name: '开源' }, '', 'new'), [items[1]])
})
test('recent and starred filters, sorting leaves the library intact', () => {
  assert.deepEqual(visibleItems(items, { type: 'scope', name: '最近 7 天' }, '', 'new'), [items[0]])
  assert.deepEqual(visibleItems(items, { type: 'scope', name: '星标收藏' }, '', 'new'), [items[1]])
  assert.equal(visibleItems(items, all, '', 'old')[0].site, 'GitHub')
  assert.equal(items[0].site, '维基百科')
})

test('new profiles use the requested Messages endpoint and model ID', () => {
  assert.equal(defaultProvider.mode, 'smart')
  assert.equal(defaultProvider.stream, false)
  assert.equal(defaultProvider.path, '/v1/messages')
  assert.equal(defaultProvider.model, 'claude-opus-5-5')
  assert.equal(
    endpoint({ ...defaultProvider, base_url: 'https://host.example/v1' }),
    'https://host.example/v1/messages',
  )
})

test('preserve gateway prefixes and singular and plural paths in endpoint preview', () => {
  assert.deepEqual(splitEndpoint(' https://host.example/bridge/v1/message/ ', '/v1/messages'), {
    base_url: 'https://host.example/bridge',
    path: '/v1/message',
  })
  assert.equal(
    endpoint({ base_url: 'https://host.example/v1/', path: '/v1/message' }),
    'https://host.example/v1/message',
  )
  assert.equal(
    endpoint({ base_url: 'https://host.example/v1/messages', path: '/v1/message' }),
    'https://host.example/v1/messages',
  )
  assert.equal(
    endpoint({ base_url: 'http://localhost:3000', path: '/anthropic/v1/messages' }),
    'http://localhost:3000/anthropic/v1/messages',
  )
  assert.equal(endpoint({ base_url: 'https://host.example/?k=secret', path: '/v1/message' }), '')
})
test('searches the separate one-sentence summary', () => {
  const saved = { ...items[0], summary: '查询今日历史事件。' }
  assert.deepEqual(visibleItems([saved], all, '历史事件', 'new'), [saved])
})

test('refuse adjacent links and distinguish Chinese prose from a URL title or redirect', () => {
  const url = 'https://example.com/a'
  assert.equal(linkInput(url + '?id=7，点击查看').url, url + '?id=7')
  for (const join of ['', ' ', '，', '。', '，还可以看', '；']) {
    const pair = url + join + 'HTTPS://example.org/other'
    assert.match(linkInput(pair).error, /多个链接/)
    assert.equal(extract(pair), pair)
  }
  for (const raw of ['分享 ' + url + '，请查看', url + '，点开看看', url + '。', '（' + url + '）'])
    assert.deepEqual(linkInput(raw), { url })
  for (const raw of [
    'https://example.com/wiki/你好，世界',
    url + '?next=https://other.example/a',
    url + '?q=中文，英文',
  ])
    assert.deepEqual(linkInput(raw), { url: raw })
})

test('an old edit form sends only changed fields, including explicit clears', () => {
  const before = { title: '视频', category: '知识学习', tags: '开源，教程', note: '', caption: '' }
  assert.deepEqual(changedEdits(before, before), {})
  assert.deepEqual(changedEdits(before, { ...before, note: '我的笔记' }), { note: '我的笔记' })
  assert.deepEqual(changedEdits({ ...before, caption: '文案' }, { ...before, tags: '' }), {
    caption: '',
    tags: [],
  })
  assert.deepEqual(changedEdits(before, { ...before, tags: '甲，乙、丙, 丁\n戊' }), {
    tags: ['甲', '乙', '丙', '丁', '戊'],
  })
})
