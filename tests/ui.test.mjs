import assert from 'node:assert/strict'
import { after, before, test } from 'node:test'
import { join } from 'node:path'
import { chromium, webkit } from 'playwright'

let browser
before(async () => {
  const engine = process.env.UI_ENGINE === 'webkit' ? webkit : chromium
  browser = await engine.launch({ executablePath: process.env.UI_BROWSER_PATH || undefined })
})
after(async () => browser?.close())

// Exercise the production bundle in a clean, offline browser. Only the native
// IPC boundary is mocked. No access to a real clipboard, database or AI service.
async function boot(t, options = {}) {
  const page = await browser.newPage({ viewport: { width: 1152, height: 770 } })
  page.setDefaultTimeout(5000)
  const errors = []
  page.on('pageerror', (error) => errors.push(String(error)))
  t.after(async () => {
    await page.close()
    assert.deepEqual(errors, [])
  })
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url())
    if (url.origin !== 'http://app.test') return route.abort()
    return route.fulfill({ path: join('ui/dist', url.pathname === '/' ? 'index.html' : url.pathname) })
  })
  await page.addInitScript(
    ({
      count = 1,
      platform = 'Win32',
      needsKey = false,
      video = false,
      caption = null,
      covered = false,
      startupChange = false,
      summaryError = null,
      canRetryText = false,
    }) => {
      Object.defineProperty(navigator, 'platform', { value: platform })
      const profile = {
        id: 'p',
        name: '示例服务',
        model: 'model',
        path: '/v1/messages',
        base_url: 'https://api.example.com',
        auth: 'api_key',
        mode: 'web_fetch',
        prompt: '',
        needs_key: needsKey,
      }
      const settings = { active: profile.id, profiles: [profile], automatic: false }
      const make = (id) => ({
        id,
        url: 'https://example.com/' + id,
        site: '抖音',
        title: '示例链接 ' + id,
        tags: ['示例'],
        category: '知识学习',
        saved: 1700000000,
        description: '',
        note: '',
        starred: false,
        status: 'ready',
        summary: null,
        summary_model: null,
        summarizing: false,
        summary_error: summaryError,
        summary_can_retry_text: canRetryText,
        has_cover: covered,
        cover_version: 0,
        custom_cover: false,
        custom_caption: false,
        ...(video && { video: { caption, author: '小李', from_share: true } }),
      })
      const rows = new Map(Array.from({ length: count }, (_, i) => [count - i, make(count - i)]))
      const callbacks = []
      const handlers = {}
      const calls = []
      const emit = (id) => handlers['library-changed']({ event: 'library-changed', payload: id })
      window.fixture = { rows, calls, emit, make }
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn) {
          return callbacks.push(fn) - 1
        },
        async invoke(cmd, args = {}) {
          calls.push({ cmd, args })
          const row = rows.get(args.id)
          switch (cmd) {
            case 'plugin:event|listen':
              handlers[args.event] = callbacks[args.handler]
              return args.handler
            case 'configure':
              return window.fixture.onConfigure?.()
            case 'preferences':
              return { online: true, monitor: true }
            case 'ai_settings':
              return settings
            case 'ai_test':
              if (window.fixture.onProbe) return window.fixture.onProbe(args)
              return { passed: true, detail: args.probe === 'web' ? '需应用代读' : '通过' }
            case 'ai_save':
              Object.assign(profile, args.provider)
              return settings
            case 'library': {
              const result = structuredClone([...rows.values()])
              if (startupChange) {
                rows.get(1).title = '启动期间更新'
                emit(1)
              }
              return result
            }
            case 'changes': {
              const result = structuredClone(args.ids.map((id) => rows.get(id)).filter(Boolean))
              if (window.fixture.onRead) await window.fixture.onRead()
              return result
            }
            case 'update':
              Object.assign(row, args.value)
              return
            case 'remove':
              rows.delete(args.id)
              return
            case 'star':
              row.starred = args.value
              return
            case 'summarize_link':
              row.summary_can_retry_text = false
              row.summary_error = '正文总结失败。模型服务暂停了回复，请稍后重试。'
              return
            case 'retry':
            case 'open_link':
            case 'copy_link':
              return
            case 'cover':
              return (
                'data:image/svg+xml,' +
                encodeURIComponent(
                  '<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><title>revision-' +
                    row.cover_version +
                    '</title></svg>',
                )
              )
            case 'inspect_link':
              return { ...make(1), url: args.url }
            case 'save_link': {
              const item = { ...make(count + 1), url: args.url }
              rows.set(item.id, item)
              emit(item.id)
              return { item: structuredClone(item), created: true }
            }
            case 'candidate':
              return { ...make(1), url: 'https://example.com/resource?token=hidden#fragment' }
            case 'dismiss':
              return
            default:
              throw new Error('Unexpected command ' + cmd)
          }
        },
      }
    },
    options,
  )
  await page.goto('http://app.test/' + (options.clip ? '?clip' : ''))
  await page.waitForSelector(options.clip ? '.clip-card' : '#total:not(:empty)')
  return page
}

test('Windows shortcuts, adjacent link rejection, single save and incremental removal', async (t) => {
  const page = await boot(t, { count: 0 })
  assert.equal(await page.textContent('kbd'), 'Ctrl+K')
  await page.keyboard.press('Control+k')
  assert.equal(await page.evaluate(() => document.activeElement.id), 'search')
  await page.keyboard.press('Control+n')
  await page.fill('#url', 'https://example.com/a，https://example.org/b')
  await page.click('#add-form button')
  assert.match(await page.textContent('.under-input'), /多个链接/)
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'save_link').length), 0)
  await page.fill('#url', '推荐 https://example.com/hello，点击查看')
  await page.waitForSelector('.destination')
  assert.equal(await page.textContent('.destination'), 'https://example.com/hello')
  await page.click('#add-form button')
  await page.click('article .hit')
  assert.equal(await page.locator('.video-info').count(), 0)
  assert.match(await page.textContent('#modal'), /打开链接/)
  await page.click('[data-action="delete"]')
  await page.click('[data-action="remove"]')
  await page.waitForSelector('.welcome')
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'library').length), 1)
})

test('late video enrichment and summary survive a note-only edit', async (t) => {
  const page = await boot(t, { video: true })
  await page.click('article .hit')
  assert.equal(await page.locator('[data-action="summarize"]').count(), 0)
  await page.click('#modal [data-action="retry"]')
  assert.equal(await page.evaluate(() => fixture.calls.find((c) => c.cmd === 'retry')?.args.id), 1)
  await page.click('#modal .summary-block [data-action="edit"]')
  await page.fill('[name="note"]', '只改笔记')
  await page.evaluate(() => {
    const item = fixture.rows.get(1)
    item.title = '新的标题'
    item.tags = ['更新后的标签']
    item.video.caption = '页面补齐的文案'
    item.summary = '已经生成的总结'
    fixture.emit(1)
  })
  await page.waitForFunction(() => document.querySelector('article h2').textContent.includes('新的标题'))
  await page.click('#edit-form .primary')
  await page.waitForSelector('.video-ai-entry > .video-ai-mark')
  assert.deepEqual(await page.evaluate(() => fixture.calls.find((c) => c.cmd === 'update').args.value), {
    note: '只改笔记',
  })
  assert.equal(await page.textContent('.video-ai-result'), '已经生成的总结')
  assert.equal(await page.locator('.video-ai-entry [data-action="summarize"]').count(), 1)
})

test('stale covers, startup notifications and events during a read converge on the latest row', async (t) => {
  const page = await boot(t, { count: 3, covered: true, startupChange: true })
  await page.waitForFunction(() =>
    document.querySelector('[data-id="1"] h2').textContent.includes('启动期间更新'),
  )
  await page.waitForSelector('article [data-cover="3"][src*="revision-0"]')
  await page.evaluate(() => {
    window.untouched = document.querySelector('[data-id="2"]')
    fixture.rows.get(3).title = '中间状态'
    fixture.onRead = async () => {
      fixture.onRead = undefined
      fixture.rows.get(3).title = '最终状态'
      fixture.rows.get(3).cover_version = 2
      fixture.emit(3)
      await new Promise((resolve) => setTimeout(resolve, 40))
    }
    for (let i = 0; i < 20; i++) fixture.emit(3)
  })
  await page.waitForSelector('article [data-cover="3"][src*="revision-2"]')
  assert.equal(await page.evaluate(() => document.querySelector('[data-id="2"]') === window.untouched), true)
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'changes').length), 3)
  assert.match(await page.textContent('[data-id="3"] h2'), /最终状态/)
})

test('a transient read failure is retried without replacing an unrelated open detail', async (t) => {
  const page = await boot(t, { count: 2 })
  await page.click('article[data-id="1"] .hit')
  await page.evaluate(() => {
    window.detail = document.querySelector('#modal > :first-child')
    fixture.rows.get(2).title = '第二次读取成功'
    fixture.onRead = () => {
      fixture.onRead = undefined
      throw new Error('temporarily busy')
    }
    fixture.emit(2)
  })
  await page.waitForFunction(() =>
    document.querySelector('[data-id="2"] h2').textContent.includes('第二次读取成功'),
  )
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'changes').length), 2)
  assert.equal(await page.evaluate(() => window.detail.isConnected), true)
})

test('horizontal cards, long metadata and view controls fit narrow and wide windows', async (t) => {
  const page = await boot(t, { count: 150, platform: 'MacIntel' })
  await page.evaluate(() => {
    Object.assign(fixture.rows.get(150), {
      title: '很长的标题'.repeat(18),
      site: 'long-domain.example.org'.repeat(6),
      category: '长分类名'.repeat(6),
      tags: ['标签一'.repeat(8), 'long-tag'.repeat(5), '另一个标签'],
      summary: '长总结'.repeat(80),
    })
    fixture.emit(150)
  })
  await page.waitForSelector('article[data-id="150"] .summary-preview')
  for (const mode of ['grid', 'list']) {
    await page.click('[data-action="' + mode + '"]')
    for (const width of [780, 950, 1152, 1440]) {
      await page.setViewportSize({ width, height: 560 })
      await page.evaluate(
        () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
      )
      const layout = await page.evaluate(() => {
        const rect = (s) => document.querySelector(s).getBoundingClientRect()
        const card = rect('article')
        const results = document.querySelector('#results')
        return {
          sidebar: rect('#sidebar').width,
          horizontal: rect('article .artwork').right <= rect('article h2').left,
          contained: ['.info', '.actions', '.tag-line', '.summary-preview'].every((s) => {
            const r = rect('article ' + s)
            return (
              r.left >= card.left && r.right <= card.right && r.top >= card.top && r.bottom <= card.bottom
            )
          }),
          overflow: results.scrollWidth > results.clientWidth || rect('#top .new').right > innerWidth,
          columns: getComputedStyle(document.querySelector('.result-items')).gridTemplateColumns.split(' ')
            .length,
        }
      })
      const context = JSON.stringify({ width, mode, layout })
      assert.equal(layout.sidebar, width <= 970 ? 201 : 218, context)
      assert.ok(layout.contained && layout.horizontal && !layout.overflow, context)
      if (mode === 'grid' && width === 1152) assert.equal(layout.columns, 2)
    }
  }
})

test('5,000 items use a bounded DOM in both views, including resize, search and empty states', async (t) => {
  const page = await boot(t, { count: 5000 })
  for (const mode of ['grid', 'list']) {
    await page.click('[data-action="' + mode + '"]')
    await page.setViewportSize({ width: mode === 'grid' ? 820 : 1280, height: 630 })
    await page.locator('#results').evaluate((el) => {
      el.scrollTop = el.scrollHeight
    })
    await page.waitForSelector('article[data-id="1"]')
    const metrics = await page.evaluate(() => ({
      count: document.querySelectorAll('article').length,
      last: document.querySelector('article:last-child').getBoundingClientRect().bottom,
      height: document.querySelector('#results').clientHeight,
    }))
    assert.ok(metrics.count < 50 && metrics.count > 1, JSON.stringify(metrics))
    assert.ok(metrics.last > 150 && metrics.last <= 630 && metrics.height < 630, JSON.stringify(metrics))
    await page.fill('#search', '不存在的条目')
    await page.waitForSelector('#results .empty')
    await page.fill('#search', '示例链接 4321')
    assert.equal(await page.locator('article').count(), 1)
    assert.equal(await page.getAttribute('article', 'data-id'), '4321')
    await page.fill('#search', '')
    await page.waitForSelector('article[data-id="5000"]')
  }
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'library').length), 1)
})

test('a reader error allows a single explicit text attempt and explains what will be sent', async (t) => {
  const page = await boot(t, { summaryError: '网页读取暂停', canRetryText: true })
  await page.click('article .hit')
  const button = page.getByRole('button', { name: '改用本机提取正文' })
  assert.equal(await button.count(), 1)
  assert.match(await page.textContent('.summary-block'), /正文发给「示例服务」.*再次计费/)
  await button.click()
  await page.getByText(/正文总结失败/).waitFor()
  assert.equal(await button.count(), 0)
  assert.deepEqual(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'summarize_link')), [
    { cmd: 'summarize_link', args: { id: 1, profileId: 'p', textOnce: true } },
  ])
})

test('authentication failures do not suggest sending the article', async (t) => {
  const page = await boot(t, { summaryError: 'HTTP 401 · 认证失败' })
  await page.click('article .hit')
  await page.getByText(/认证失败/).waitFor()
  assert.equal(await page.locator('[data-action="summarize-local"]').count(), 0)
  assert.equal(await page.evaluate(() => fixture.calls.some((c) => c.cmd === 'summarize_link')), false)
})

test('a missing session key stays required and article fallback requires consent', async (t) => {
  const page = await boot(t, { needsKey: true, platform: 'MacIntel' })
  assert.match(await page.textContent('kbd'), /⌘/)
  assert.equal(await page.textContent('#ai-indicator'), '需填写 Key')
  await page.click('[data-action="configure-ai"]')
  await page.click('[data-action="ai-edit"]')
  const key = page.locator('[name="key"]')
  assert.equal(await key.evaluate((input) => input.required), true)
  assert.doesNotMatch(await key.getAttribute('placeholder'), /留空/)
  await page.fill('[name="base_url"]', 'https://different.example')
  await page.fill('[name="base_url"]', 'https://api.example.com')
  assert.equal(await key.evaluate((input) => input.required), true)
  assert.doesNotMatch(await key.getAttribute('placeholder'), /留空/)
  assert.equal(await page.isChecked('[name="fallback"]'), false)
  await page.check('[name="mode"][value="text"]')
  assert.equal(await page.isVisible('.fallback-option'), false)
})

test('smart profiles disclose inputs, retain the response format and verify both transports on demand', async (t) => {
  const page = await boot(t)
  await page.click('[data-action="configure-ai"]')
  await page.click('[data-action="ai-new"]')
  assert.equal(await page.isChecked('[name="mode"][value="smart"]'), true)
  assert.match(await page.textContent('#read-help'), /网址.*网站简介/)
  assert.equal(await page.isVisible('.fallback-option'), false)
  await page.fill('[name="base_url"]', 'https://test.example')
  await page.fill('[name="key"]', 'test-only')
  await page.selectOption('#transport', 'sse')
  await page.click('.capabilities summary')
  assert.match(await page.textContent('.capabilities'), /最多 8 次/)
  const tests = () =>
    page.evaluate(() =>
      fixture.calls.filter((c) => c.cmd === 'ai_test').map((c) => [c.args.probe, c.args.provider.stream]),
    )
  assert.deepEqual(await tests(), [])
  await page.click('[data-action="ai-diagnose"]')
  await page.waitForSelector('[data-test="true-client"].passed')
  assert.deepEqual(
    await tests(),
    [false, true].flatMap((stream) => ['basic', 'web', 'client'].map((p) => [p, stream])),
  )
  assert.equal(await page.textContent('[data-test="false-web"]'), '需应用代读')
  assert.equal(await page.inputValue('#transport'), 'sse')
  for (const [width, height] of [
    [780, 560],
    [1152, 770],
  ]) {
    await page.setViewportSize({ width, height })
    assert.ok(await page.locator('#modal').evaluate((d) => d.scrollWidth <= d.clientWidth + 1))
  }
  await page.click('#provider-form [type="submit"]')
  await page.waitForSelector('[data-action="ai-edit"]')
  const saved = await page.evaluate(() => fixture.calls.find((c) => c.cmd === 'ai_save').args.provider)
  assert.equal(saved.stream, true)
  assert.equal(saved.mode, 'smart')
  assert.equal(saved.fallback, false)
  await page.click('[data-action="ai-edit"]')
  assert.equal(await page.inputValue('#transport'), 'sse')
  assert.equal(await page.isChecked('[name="mode"][value="smart"]'), true)
})

test('closing diagnostics cannot launch more calls or replace a new panel', async (t) => {
  const page = await boot(t)
  await page.evaluate(() => {
    fixture.onProbe = () =>
      new Promise((resolve) => {
        fixture.endProbe = resolve
      })
  })
  await page.click('[data-action="configure-ai"]')
  await page.click('[data-action="ai-edit"]')
  await page.click('.capabilities summary')
  await page.click('[data-action="ai-diagnose"]')
  await page.waitForFunction(() => !!fixture.endProbe)
  await page.keyboard.press('Escape')
  await page.click('[data-action="configure-ai"]')
  await page.evaluate(() => fixture.endProbe({ passed: true, detail: '旧测试结果' }))
  assert.equal(await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'ai_test').length), 1)
  assert.equal(await page.locator('.diagnose-results').count(), 0)
})

test('summary provenance is visible, including a site introduction without a full article', async (t) => {
  const page = await boot(t)
  await page.evaluate(() => {
    Object.assign(fixture.rows.get(1), {
      summary: '这是设计参考站。',
      summary_source: 'intro',
      summary_model: 'demo',
    })
    fixture.emit(1)
  })
  await page.getByText('这是设计参考站。').first().waitFor()
  await page.click('article .hit')
  assert.equal(await page.textContent('.summary-source'), '根据网站简介')
})

test('settings changes keep keyboard focus and cannot replace a newly opened dialog', async (t) => {
  const page = await boot(t)
  await page.keyboard.press('Control+,')
  const settings = page.getByRole('dialog', { name: '设置' })
  const monitor = settings.getByRole('switch', { name: '剪贴板提醒' })
  await monitor.focus()
  await page.keyboard.press('Space')
  await page.waitForSelector('#switch [aria-checked="false"]')
  assert.equal(await monitor.getAttribute('aria-checked'), 'false')
  assert.ok(await monitor.evaluate((button) => button === document.activeElement))

  await page.evaluate(() => {
    fixture.onConfigure = () => new Promise((resolve) => (fixture.finish = resolve))
  })
  await page.keyboard.press('Space')
  await page.waitForFunction(() => !!fixture.finish)
  await page.evaluate(() => {
    fixture.onConfigure = undefined
  })
  await settings.getByRole('switch', { name: '联网解析' }).press('Space')
  await page.keyboard.press('Escape')
  await page.keyboard.press('Control+n')
  await page.fill('#url', 'https://example.org/draft')
  await page.evaluate(() => fixture.finish())
  await page.waitForSelector('#switch [aria-checked="true"]')
  await page.waitForFunction(() => fixture.calls.filter((c) => c.cmd === 'configure').length === 3)
  assert.deepEqual(
    await page.evaluate(() => fixture.calls.filter((c) => c.cmd === 'configure').map((c) => c.args.value)),
    [
      { monitor: false, online: true },
      { monitor: true, online: true },
      { monitor: true, online: false },
    ],
  )
  assert.equal(await page.getByRole('dialog', { name: '添加链接' }).count(), 1)
  assert.equal(await page.inputValue('#url'), 'https://example.org/draft')
  assert.equal(await page.evaluate(() => document.activeElement.id), 'url')
})

test('keyboard users can edit a bookmark and cancel deletion without losing focus', async (t) => {
  const page = await boot(t)
  await page.locator('article .hit').press('Enter')
  const detail = page.getByRole('dialog', { name: '收藏详情' })
  await detail.getByRole('button', { name: '编辑' }).press('Enter')
  const edit = page.getByRole('dialog', { name: '编辑收藏' })
  assert.ok(await edit.getByLabel('标题').evaluate((input) => input === document.activeElement))
  await edit.getByRole('button', { name: '取消' }).press('Enter')
  await detail.getByRole('button', { name: '删除收藏' }).press('Enter')
  const cancel = page.getByRole('dialog', { name: '删除这条收藏？' }).getByRole('button', { name: '取消' })
  assert.ok(await cancel.evaluate((button) => button === document.activeElement))
  await page.keyboard.press('Enter')
  assert.ok(await detail.isVisible())
  assert.equal(await page.evaluate(() => fixture.rows.size), 1)
})

test('clipboard preview hides query strings and never fetches the candidate', async (t) => {
  const page = await boot(t, { clip: true })
  await page.setViewportSize({ width: 368, height: 116 })
  const popup = page.getByRole('main')
  assert.equal(await popup.getByRole('heading', { level: 1 }).count(), 1)
  assert.ok(
    await popup.evaluate((el) => el.scrollHeight <= el.clientHeight && el.scrollWidth <= el.clientWidth),
  )
  assert.equal(await page.textContent('.clip-url'), 'example.com/resource')
  await page.click('[data-action="dismiss"]')
  assert.deepEqual(await page.evaluate(() => fixture.calls.map((c) => c.cmd)), [
    'plugin:event|listen',
    'candidate',
    'dismiss',
  ])
})
