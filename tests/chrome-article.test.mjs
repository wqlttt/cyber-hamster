import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { join } from 'node:path'
import { chromium } from 'playwright'

const url = 'https://journal.example.org/paper'
const ticket = '12345678-abcd-4aaa-b123-123456789abc'
const prose = '这是一篇来自独立测试页面的文章，包含用户明确选中的研究材料。'.repeat(5)
let browser
before(async () => {
  browser = await chromium.launch({ executablePath: process.env.UI_BROWSER_PATH || undefined })
})
after(async () => browser?.close())

// Use the actual content script and popup on different offline pages. Mock
// only Chrome's message routing and the native host. Never launch the app.
async function fixture(t, options = {}) {
  const ctx = await browser.newContext({ viewport: { width: 404, height: 600 } })
  t.after(() => ctx.close())
  await ctx.route('**/*', route => {
    const link = new URL(route.request().url())
    if (link.href === url) return route.fulfill({ contentType: 'text/html', body: '<!doctype html><main></main>' })
    if (link.origin !== 'https://reader.test') return route.abort()
    return route.fulfill({ path: join('extension', link.pathname) })
  })
  const tab = await ctx.newPage()
  await tab.goto(url)
  await tab.evaluate(() => {
    window.chrome ??= {}
    chrome.runtime = {
      id: 'test', getURL: path => 'https://reader.test/' + path,
      onMessage: { addListener: fn => { window.receive = fn } },
      sendMessage: async () => ({ floating: false, position: { right: true, ratio: 0.5 } }),
    }
  })
  await tab.addScriptTag({ path: 'extension/floating.js' })
  const popup = await ctx.newPage()
  popup.setDefaultTimeout(8000)
  const reads = []
  await popup.exposeFunction('extract', async (id, message, frame) => {
    reads.push({ id, message, frame })
    return tab.evaluate(message => {
      let result
      receive(message, { id: 'test', url: 'https://reader.test/popup.html#valid' }, value => { result = value })
      return result
    }, message)
  })
  await popup.addInitScript(({ url, ticket, options }) => {
    const tab = window.tab = { active: true, id: 7, url }
    window.chrome ??= {}
    window.messages = []
    chrome.tabs = {
      query: async () => [tab],
      sendMessage: async (...args) => {
        const response = await extract(...args)
        if (options.navigate) tab.url += '/another-page'
        return response
      },
    }
    chrome.runtime = {
      sendMessage: async () => ({ entries: [], started: false, paused: true, idleSeconds: 120 }),
      sendNativeMessage: async (_, msg) => {
        messages.push(msg)
        if (msg.type === 'lookup') return {
          bookmark: { url, title: '示例', revision: '1', tags: [], note: '' },
          article_ticket: options.noTicket ? null : ticket,
        }
        return options.error ? { error: options.error } : { ok: true }
      },
    }
  }, { url, ticket, options })
  await popup.goto('https://reader.test/popup.html')
  await popup.locator('#bookmark-edit:not(:disabled)').waitFor()
  const send = popup.locator('#bookmark-send')
  const requests = () => popup.evaluate(() => messages.filter(m => m.type === 'article'))
  return { tab, popup, reads, send, requests }
}

test('a trusted click sends only visible article prose for this tab and one native ticket', async t => {
  const { tab, popup, reads, send, requests } = await fixture(t)
  await tab.locator('main').evaluate((el, prose) => {
    el.innerHTML = '<p>外层文字</p><article><nav>导航</nav><p>' + prose + '</p>' +
      '<textarea>私密输入</textarea><div contenteditable>草稿</div><form>凭据</form><div aria-hidden="true">隐藏</div>' +
      '<div style="opacity:0"><p>不可见</p></div><p style="display:none">隐藏</p><section hidden>隐藏</section>' +
      '<div style="overflow:hidden;height:0">折叠</div><section style="position:absolute;left:-9999px">不可见</section>' +
      '<script type="application/json">非正文</script><div class="post-comments">回复</div></article>'
  }, prose)
  await send.evaluate(button => button.click())
  assert.deepEqual(reads, [])
  await send.click()
  await popup.getByText(/请回到仓鼠/).waitFor()
  assert.deepEqual(reads, [{ id: 7, message: { type: 'read-article', url }, frame: { frameId: 0 } }])
  assert.deepEqual(await requests(), [{ type: 'article', url, ticket, text: prose }])
  assert.ok(await send.isHidden())
})

test('no automatic capture and no offer for missing tickets, other URLs, hovered targets or PDFs', async t => {
  const { popup, tab, reads, send } = await fixture(t, { noTicket: true })
  assert.ok(await send.isHidden())
  assert.deepEqual(reads, [])
  const replies = await tab.evaluate(({ url, prose }) => {
    document.querySelector('main').textContent = prose
    let responses = 0
    const reply = () => { responses++ }
    const panel = { id: 'test', url: 'https://reader.test/popup.html' }
    const read = { type: 'read-article', url }
    receive(read, { ...panel, id: 'other' }, reply)
    receive(read, { ...panel, url }, reply)
    receive({ ...read, url: url + '#other' }, panel, reply)
    return responses
  }, { url, prose })
  assert.equal(replies, 0)
  assert.ok(await popup.evaluate(async ({ url, ticket }) => {
    const { articleOffer } = await import('./chrome-article.js')
    const check = (address, saved, target = null) =>
      articleOffer({ article_ticket: ticket, bookmark: { url: saved } }, { url: address, tabId: 7 }, target)
    return check(url, url) && !check(url, url + '#a') && !check(url, url, { url }) && !check(url + '.pdf', url + '.pdf')
  }, { url, ticket }))
})

test('switching tabs before capture or navigating during extraction never forwards text', async t => {
  const { popup, tab, reads, send, requests } = await fixture(t, { navigate: true })
  await tab.locator('main').evaluate((el, text) => { el.textContent = text }, prose)
  await popup.evaluate(() => { tab.id = 8 })
  await send.click()
  await popup.getByText(/网页已变化/).waitFor()
  assert.equal(reads.length, 0)
  await popup.evaluate(() => { tab.id = 7 })
  await send.click()
  await popup.waitForFunction(() => tab.url.endsWith('another-page'))
  await popup.getByText(/网页已变化/).waitFor()
  assert.equal(reads.length, 1)
  assert.deepEqual(await requests(), [])
})

test('rejects login and short pages, limits Unicode output and reports expired desktop requests', async t => {
  const { popup, tab, send, requests } = await fixture(t, { error: '请求已过期' })
  for (const body of ['字数不足', '请先登录' + prose, '<input type="password">' + prose]) {
    await tab.locator('main').evaluate((el, html) => { el.innerHTML = html }, body)
    await send.click()
    await popup.getByText(/未找到足够/).waitFor()
    assert.deepEqual(await requests(), [])
  }
  await tab.locator('main').evaluate(el => { el.textContent = '🐹'.repeat(12010) })
  await send.click()
  await popup.getByText('请求已过期').waitFor()
  const [first] = await requests()
  assert.equal(first.text, '🐹'.repeat(12000))
})
