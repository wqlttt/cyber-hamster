import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'

// Both content scripts are classic scripts in an isolated world, not ES modules.
const { hamsterLinkUrl } = runInNewContext(
  readFileSync(new URL('../extension/hover.js', import.meta.url), 'utf8') + '\n;({ hamsterLinkUrl })',
  { URL },
)
function link(href, attribute = href) {
  return hamsterLinkUrl({ href, getAttribute: name => name === 'href' ? attribute : null })
}

test('hover saves keep PDF pages, non-tracking parameters, and specific post destinations', () => {
  assert.equal(link('https://example.org/paper.pdf?utm_source=t&id=x%20y&v=2#page=7'),
    'https://example.org/paper.pdf?id=x%20y&v=2#page=7')
  assert.equal(link('https://news.ycombinator.com/item?id=42&utm_source=hn'),
    'https://news.ycombinator.com/item?id=42')
  assert.equal(link('https://m.youtube.com/watch?v=q&t=30s'), 'https://www.youtube.com/watch?v=q&t=30s')
  assert.equal(link('https://www.bilibili.com/video/BV123?spm_id_from=333.1007'),
    'https://www.bilibili.com/video/BV123')
  assert.equal(link('https://github.com/org/project/pull/1#discussion'),
    'https://github.com/org/project/pull/1#discussion')
})

test('only matching hosts and paths are normalized for profile links', () => {
  assert.equal(link('https://twitter.com/alice/'), 'https://x.com/alice')
  assert.equal(link('https://twitter.com/alice/status/123'), 'https://x.com/alice/status/123')
  assert.equal(link('https://www.bilibili.com/space/123/video'), 'https://space.bilibili.com/123')
  assert.equal(link('https://m.v2ex.com/member/user'), 'https://www.v2ex.com/member/user')
  for (const url of ['https://twitter.com.example.org/alice', 'https://twitter.com:8123/name',
    'https://m.youtube.com/@user/videos', 'https://www.bilibili.com/space/123/video/456']) {
    assert.equal(link(url), url)
  }
})

test('hover ignores in-page anchors, credentials and unsupported schemes', () => {
  for (const url of ['javascript:void(0)', 'file:///tmp/article', 'chrome://extensions',
    'https://u:p@example.org', 'https://example.org/' + 'a'.repeat(8192), 'bad-url']) {
    assert.equal(link(url), undefined)
  }
  assert.equal(link('https://example.org/#title', ' #title'), undefined)
  assert.equal(link('https://example.org/', ''), undefined)
  assert.equal(link('https://example.org/paper', '/paper'), 'https://example.org/paper')
})
