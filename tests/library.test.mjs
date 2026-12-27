import test from 'node:test'
import assert from 'node:assert/strict'
import {
  duplicateGroups,
  changedEdits,
  extract,
  linkInput,
  visibleItems,
  samples,
  defaultProvider,
  endpoint,
  splitEndpoint,
} from '../ui/src/model.ts'

import { parseLinks } from '../ui/src/batch.ts'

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

test('batch input reads table notes, link labels and embedded redirects exactly once', () => {
  assert.deepEqual(
    parseLinks(
      [
        '## 编码 Skills',
        '| 名称 | 仓库地址 | 内容 |',
        '| --- | --- | --- |',
        '| **Graphify** | [https://github.com/safishamsi/graphify](https://github.com/safishamsi/graphify) | 构建知识图谱 |',
        '| [r](https://www.rareui.com/)are-UI | https://www.rareui.com/ | UI 参考 |',
        '[ChatGPT](https://chatgpt.com/)',
        'https://apple.com/，https://example.com/?next=https://redirect.test/x',
        'https://zh.wikipedia.org/wiki/Syntax_(programming_languages)',
        '链接\thttps://www.example.com/\t备注',
      ].join('\n'),
    ),
    [
      { title: 'Graphify', url: 'https://github.com/safishamsi/graphify', note: '构建知识图谱' },
      { title: 'rare-UI', url: 'https://www.rareui.com/', note: 'UI 参考' },
      { title: 'ChatGPT', url: 'https://chatgpt.com/', note: '' },
      { title: '', url: 'https://apple.com/', note: '' },
      { title: '', url: 'https://example.com/?next=https://redirect.test/x', note: '' },
      { title: '', url: 'https://zh.wikipedia.org/wiki/Syntax_(programming_languages)', note: '' },
      { title: '链接', url: 'https://www.example.com/', note: '备注' },
    ],
  )
  assert.deepEqual(parseLinks('not a URL'), [])
  assert.equal(parseLinks('https://example.com/\n'.repeat(2500)).length, 2001)
})
test('search accepts pinyin, initials, nearby characters and one Latin typo, with exact titles first', () => {
  const row = { ...items[0], title: '赛博仓鼠', tags: ['设计灵感', 'Graphify'] }
  const exact = { ...items[1], title: 'sbcs' }
  for (const term of ['SAIBOCANGSHU', 'sbcs', 'sjlg', '赛鼠', 'graphfy', 'grpahify', 'wjbk sjlg']) {
    assert.deepEqual(visibleItems([row], all, term, 'new'), [row], term)
  }
  assert.deepEqual(visibleItems([row, exact], all, 'sbcs', 'new'), [exact, row])
  assert.deepEqual(visibleItems([row], all, 'hahaha', 'new'), [])
})
test('pinyin uses the reading of the phrase, including ü and polyphonic characters', () => {
  const travel = { ...items[0], title: '旅游参考', site: '重庆银行', category: '音乐', tags: ['旅行'] }
  for (const term of ['lyck', 'lvyoucankao', 'lüyou', 'chongqing', 'yh', 'yinhang', 'lx', 'yinyue']) {
    assert.deepEqual(visibleItems([travel], all, term, 'new'), [travel], term)
  }
})
test('only tracking parameters are ignored for duplicate review', () => {
  const rows = [
    '?b=1&a=2',
    '?utm_source=x&a=2&b=1',
    '?a=2&b=1&fbclid=id',
    '?a=4&b=1',
    '?a=2&b=1#intro',
    '?a=2&b=1&page=2',
  ].map((q, i) => ({ ...items[0], id: i + 1, url: 'https://example.com/article' + q }))
  assert.deepEqual(duplicateGroups(rows), [rows.slice(0, 3)])
  assert.equal(rows[1].url, 'https://example.com/article?utm_source=x&a=2&b=1')
  const collection = { type: 'collection', id: 5, name: '素材', ids: new Set([5, 6]) }
  assert.equal(visibleItems([{ ...rows[0], collection_id: 6 }, rows[1]], collection, '', 'new').length, 1)
})
