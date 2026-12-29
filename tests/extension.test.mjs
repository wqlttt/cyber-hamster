import test from 'node:test'
import assert from 'node:assert/strict'
import {
  canonicalContentUrl,
  canonicalProfileUrl,
  isHttpUrl,
  parseTags,
  stripTracking,
  titleFromElement,
} from '../extension/src/shared.js'

test('canonical URLs drop tracking parameters and volatile site suffixes', () => {
  assert.equal(
    stripTracking('https://example.com/post?id=1&utm_source=x&utm_medium=y'),
    'https://example.com/post?id=1',
  )
  assert.equal(
    canonicalContentUrl('https://www.youtube.com/watch?v=abc123&t=30s&list=xyz'),
    'https://www.youtube.com/watch?v=abc123',
  )
  assert.equal(
    canonicalContentUrl('https://www.bilibili.com/video/BV1xx411c7mD?spm_id_from=333.1007'),
    'https://www.bilibili.com/video/BV1xx411c7mD',
  )
  assert.equal(
    canonicalContentUrl('https://www.zhihu.com/question/123/answer/456?utm_campaign=a'),
    'https://www.zhihu.com/question/123/answer/456',
  )
  assert.equal(
    canonicalContentUrl('https://news.ycombinator.com/item?id=42&utm_source=hn'),
    'https://news.ycombinator.com/item?id=42',
  )
})

test('profile URLs are normalized to the same key the desktop library uses', () => {
  assert.equal(canonicalProfileUrl('https://github.com/rust-lang'), 'https://github.com/rust-lang')
  assert.equal(canonicalProfileUrl('https://x.com/alice/'), 'https://x.com/alice')
  assert.equal(canonicalProfileUrl('https://www.v2ex.com/member/pipecraft'), 'https://www.v2ex.com/member/pipecraft')
  assert.equal(canonicalProfileUrl('https://www.bilibili.com/space/12345/video'), 'https://space.bilibili.com/12345')
  // Non-profile content URLs are left untouched by the profile normalizer.
  assert.equal(
    canonicalProfileUrl('https://github.com/rust-lang/rust/issues/1'),
    'https://github.com/rust-lang/rust/issues/1',
  )
})

test('tags are parsed from Chinese and ASCII separators and bounded', () => {
  assert.deepEqual(parseTags('前端, 工具，工具、 #收藏'), ['前端', '工具', '收藏'])
  assert.deepEqual(parseTags(''), [])
  assert.equal(parseTags(Array.from({ length: 40 }, (_, i) => `t${i}`).join(',')).length, 24)
})

test('only http(s) URLs and titles are accepted', () => {
  assert.equal(isHttpUrl('https://example.com'), true)
  assert.equal(isHttpUrl('http://example.com'), true)
  assert.equal(isHttpUrl('javascript:alert(1)'), false)
  assert.equal(isHttpUrl('chrome://extensions'), false)
  assert.equal(titleFromElement({ getAttribute: () => '自定义标题', textContent: 'x' }), '自定义标题')
  assert.equal(titleFromElement({ getAttribute: () => null, textContent: '  多个\n空格  ' }), '多个 空格')
})
