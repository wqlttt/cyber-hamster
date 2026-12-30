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
  if (options.clock) await page.clock.install()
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
      chromeInfo = {},
      readingMode = 'web_fetch',
      folders = [],
      categories = ['知识学习', '开发技术', '设计灵感', '影音娱乐', '阅读写作', '生活方式', '实用工具', '未分类'],
      existingKey = false,
      platform = 'Win32',
      needsKey = false,
      video = false,
      caption = null,
      covered = false,
      startupChange = false,
      summaryError = null,
      canRetryText = false,
      online = true,
      updateInfo = { version: '0.6.2', supported: true, reason: null },
      release = null,
      deferUpdate = false,
    }) => {
      Object.defineProperty(navigator, 'platform', { value: platform })
      const profile = {
        id: 'p',
        name: '示例服务',
        model: 'model',
        path: '/v1/messages',
        base_url: 'https://api.example.com',
        auth: 'api_key',
        mode: readingMode,
        prompt: '',
        needs_key: needsKey,
        use_keychain: existingKey,
        has_keychain: existingKey,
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
      const removed = new Map()
      const register = (name) => {
        if (name && !categories.includes(name)) categories.push(name)
      }
      const backups = { enabled: false, files: [] }
      const progress = (payload) => handlers['update-progress']({ event: 'update-progress', payload })
      const imported = (payload) => handlers['reading-imported']({ event: 'reading-imported', payload })
      const connections = { chrome: chromeInfo.registered || false, edge: false }
      const local = { version: '0.4.0', path: '/test/ReadingExtension', state: chromeInfo.state || 'available' }
      const verify = (version) => {
        chromeInfo.verified = { version, time: 1700000000 }
        handlers['chrome-verified']({ payload: chromeInfo.verified })
      }
      const cache = { enabled: false, bytes: 0, count: 0, limit: 200 * 1024 * 1024 }
      const article = payload => handlers['chrome-article']({ payload })
      window.fixture = { rows, calls, emit, make, folders, removed, backups, progress, imported, verify, cache, article }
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
            case 'categories':
              return [...categories]
            case 'change_category': {
              const { kind, name, to, names } = args.op
              if (window.fixture.onCategory) await window.fixture.onCategory(args.op)
              if ((kind === 'create' || kind === 'rename') && categories.includes(to ?? name)) {
                throw '分类名称已存在，请换个名称或使用合并'
              }
              if (kind === 'create') register(name)
              else if (kind === 'order') categories = [...names]
              else {
                const i = categories.indexOf(name)
                if (i < 0 || name === '未分类') throw '不可修改该分类'
                if (kind === 'rename') categories[i] = to
                else categories.splice(i, 1)
                for (const item of [...rows.values(), ...removed.values()]) {
                  if (item.category === name) item.category = to ?? '未分类'
                }
              }
              return [...categories]
            }
            case 'collections':
              return structuredClone(folders)
            case 'set_collection': {
              const id = args.id || folders.length + 1
              const f = { ...args, id }
              if (!args.id) folders.push(f)
              else
                Object.assign(
                  folders.find((f) => f.id === id),
                  f,
                )
              return id
            }
            case 'drop_collection':
              folders.splice(
                folders.findIndex((f) => f.id === args.id),
                1,
              )
              for (const item of rows.values()) if (item.collection_id === args.id) item.collection_id = null
              return
            case 'batch_edit':
              for (const id of args.ids) {
                const item = rows.get(id)
                const op = args.operation
                if (op.kind === 'category') {
                  register(op.name)
                  item.category = op.name
                }
                if (op.kind === 'star') item.starred = op.value
                if (op.kind === 'collection') item.collection_id = op.id
                if (op.kind === 'tags') item.tags = op.tags
                if (op.kind === 'delete') {
                  removed.set(id, item)
                  rows.delete(id)
                }
              }
              return
            case 'trash':
              return [...removed.values()].map((r) => ({ ...r, deleted: 1700000000 }))
            case 'restore_deleted':
              for (const id of args.ids) {
                if (!args.purge) rows.set(id, removed.get(id))
                removed.delete(id)
              }
              return args.ids.length
            case 'list_backups':
              return structuredClone(backups)
            case 'set_daily':
              backups.enabled = args.enabled
              return
            case 'export_backup':
              return true
            case 'preview_backup':
              return { token: 'selected-backup', links: 12, collections: 3, created: 1700000000 }
            case 'apply_backup':
              return args.mode === 'discard' ? 0 : 12
            case 'preview_links': {
              const known = new Set(Array.from(rows.values(), (r) => r.url))
              const seen = new Set()
              const input = args.html
                ? [{ url: 'https://import.example/', title: 'HTML 书签', note: '' }]
                : args.drafts
              return input.map((d) => {
                const issue = known.has(d.url) ? '已收藏' : seen.has(d.url) ? '本次重复' : null
                seen.add(d.url)
                return { ...d, category: '开发技术', issue }
              })
            }
            case 'save_batch':
              return args.drafts.map((d) => {
                const id = rows.size + 1
                rows.set(id, { ...make(id), ...d, collection_id: args.folder })
                return id
              })
            case 'check_link':
              row.health = args.id % 2 === 0 ? 'gone' : 'restricted'
              row.checked_at = 1700000000
              return row.health
            case 'organize_link': {
              const result = { title: '清晰的新标题', category: '开发技术', tags: ['开源', '仓鼠'] }
              if (args.apply) Object.assign(row, result)
              return result
            }
            case 'ai_automatic':
              settings.automatic = args.value
              return structuredClone(settings)
            case 'ai_organize_auto':
              settings.organize = args.value
              return structuredClone(settings)
            case 'ai_delete':
              settings.profiles = []
              settings.active = null
              return structuredClone(settings)
            case 'preferences':
              return { online, monitor: true }
            case 'chrome_article':
              return args.action.type === 'begin' ? 'once' : null
            case 'article_cache':
              if (args.enabled !== undefined) cache.enabled = args.enabled
              if (!cache.enabled || args.clear) cache.count = cache.bytes = 0
              return { ...cache }
            case 'chrome_setup':
              if (['prepare', 'install', 'update'].includes(args.action)) {
                connections.chrome = true
                if (args.action !== 'install') local.state = 'installed'
                if (chromeInfo.fail) throw new Error('请手动打开 Chrome')
              }
              return structuredClone({ ...chromeInfo, registered: connections.chrome, package: local })
            case 'browser_connection':
              if (args.browser === 'chrome' && !args.enabled) chromeInfo.verified = null
              if (args.browser) connections[args.browser] = args.enabled
              return { ...connections }
            case 'update_info':
              return updateInfo
            case 'check_update':
              if (fixture.onCheck) return fixture.onCheck()
              if (deferUpdate) return new Promise((resolve) => (fixture.finishCheck = resolve))
              return release
            case 'install_update':
              return new Promise((resolve, reject) => Object.assign(fixture, { finishInstall: resolve, failInstall: reject }))
            case 'ai_settings':
              return settings
            case 'ai_test':
              if (window.fixture.onProbe) return window.fixture.onProbe(args)
              return { passed: true, detail: args.probe === 'web' ? '需应用代读' : '通过' }
            case 'ai_save':
              Object.assign(profile, args.provider, {
                use_keychain: args.useKeychain,
                has_keychain: args.useKeychain,
                needs_key: false,
              })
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
              register(args.value.category)
              Object.assign(row, args.value)
              return
            case 'remove':
              removed.set(row.id, row)
              rows.delete(args.id)
              return
            case 'star':
              row.starred = args.value
              return
            case 'summarize_link':
              if (window.fixture.onSummary) return window.fixture.onSummary(args)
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
  // Allow Playwright's normal navigation timeout for cold starts on Windows CI.
  await page.goto('http://app.test/' + (options.clip ? '?clip' : ''))
  page.setDefaultTimeout(5000)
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
  assert.match(await page.textContent('#read-help'), /不另附网址.*网站简介.*最多一次模型请求/)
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

test('macOS settings point to the menu bar for reopening and quitting', async (t) => {
  const page = await boot(t, { platform: 'MacIntel' })
  await page.click('[data-action="settings"]')
  const hint = await page.getByRole('dialog', { name: '设置' }).locator('.footnote').innerText()
  assert.match(hint, /菜单栏.*重新打开.*右键.*完全退出/)
})

test('settings changes keep keyboard focus and cannot replace a newly opened dialog', async (t) => {
  const page = await boot(t)
  await page.keyboard.press('Control+,')
  const settings = page.getByRole('dialog', { name: '设置' })
  assert.match(await settings.locator('.footnote').innerText(), /系统托盘.*重新打开.*右键.*完全退出/)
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

const act = (p, name) =>
  p
    .locator('[data-action="' + name + '"]:visible')
    .first()
    .click()
const uiCalls = (p, cmd) =>
  p.evaluate((command) => fixture.calls.filter((c) => c.cmd === command).map((c) => c.args), cmd)

const release = { version: '0.7.0', notes: '改善搜索。\n<img src=x onerror=alert(1)>' }
test('article cache is opt-in, reports compressed usage and confirms both kinds of clearing', async (t) => {
  const p = await boot(t)
  await act(p,'settings')
  await act(p,'article-cache')
  const toggle = p.getByRole('switch',{name:'在本机缓存正文'})
  assert.equal(await toggle.getAttribute('aria-checked'),'false')
  await toggle.click()
  assert.equal(await toggle.getAttribute('aria-checked'),'true')
  await p.evaluate(() => Object.assign(fixture.cache,{bytes:20480,count:5}))
  await p.locator('.article-cache [data-action=settings]').click()
  await act(p,'article-cache')
  assert.match(await p.textContent('.cache-usage'), /5 篇网页.*20 KiB \/ 200 MiB/s)
  await act(p,'article-cache-clear')
  await p.getByText('取消',{exact:true}).click()
  assert.equal(await p.evaluate(()=>fixture.cache.count),5)
  await act(p,'article-cache-clear')
  await act(p,'article-cache-clear-confirmed')
  assert.equal(await toggle.getAttribute('aria-checked'),'true')
  assert.equal(await p.evaluate(()=>fixture.cache.count),0)
  await toggle.click()
  assert.equal(await p.evaluate(()=>fixture.cache.enabled),true)
  await act(p,'article-cache-disable-confirmed')
  assert.equal(await toggle.getAttribute('aria-checked'),'false')
})

test('fresh local summary bypasses cached text on demand and labels cache results', async (t) => {
  const p = await boot(t, { readingMode:'smart' })
  await p.evaluate(() => {
    Object.assign(fixture.rows.get(1),{ summary:'之前的摘要', summary_source:'cache' })
    fixture.emit(1)
  })
  await p.getByText('之前的摘要').waitFor()
  await p.click('article .hit')
  assert.equal(await p.textContent('.summary-source'),'缓存正文')
  await act(p,'summarize-fresh')
  assert.deepEqual(await uiCalls(p,'summarize_link'),[{id:1,profileId:'p',input:{type:'refresh'}}])
})

test('browser text stays in a desktop preview until the user confirms the edited text', async (t) => {
  const p = await boot(t,{chromeInfo:{registered:true}})
  await p.setViewportSize({width:780,height:560})
  await p.click('article .hit')
  await act(p,'article-begin')
  await act(p,'article-open')
  assert.deepEqual(await uiCalls(p,'chrome_article'),[{action:{type:'begin',id:1}},{action:{type:'open',ticket:'once'}}])
  await p.evaluate(()=>{
    fixture.article({id:2,ticket:'once',text:'其他收藏'})
    fixture.article({id:1,ticket:'invalid',text:'过期内容'})
  })
  assert.equal(await p.locator('.article-preview').count(),0)
  const prose = '</textarea><img src=x onerror=alert(1)> 隐私段落 ' + '可读的正文。'.repeat(80)
  await p.evaluate((text)=>fixture.article({id:1,ticket:'once',text}),prose)
  const input = p.getByRole('textbox',{name:'预览并编辑正文'})
  assert.equal(await input.inputValue(),prose)
  assert.equal(await p.locator('.article-preview img').count(),0)
  assert.match(await p.textContent('.article-target'),/示例服务.*api.example.com/s)
  assert.ok(await p.locator('dialog').evaluate(d=>d.scrollWidth<=d.clientWidth))
  assert.deepEqual(await uiCalls(p,'summarize_link'),[])
  const confirm = p.getByRole('button',{name:'确认并总结'})
  await input.fill(' ')
  assert.ok(await confirm.isDisabled())
  await input.fill('只发送这段')
  await confirm.click()
  assert.deepEqual(await uiCalls(p,'summarize_link'),[{id:1,profileId:'p',input:{type:'chrome',url:'https://example.com/1',text:'只发送这段'}}])
  await p.locator('.summary-error').waitFor()
  assert.equal(await input.count(),0)
})

test('cancelled or disconnected Chrome cannot deliver a preview or call a model', async (t)=>{
  const p=await boot(t,{chromeInfo:{registered:true}})
  await p.click('article .hit')
  await act(p,'article-begin')
  await p.getByText('取消',{exact:true}).click()
  await p.evaluate(()=>fixture.article({id:1,ticket:'once',text:'不应出现'}))
  assert.equal(await p.locator('.article-preview').count(),0)
  assert.deepEqual((await uiCalls(p,'chrome_article')).at(-1),{action:{type:'cancel',ticket:'once'}})
  assert.deepEqual(await uiCalls(p,'summarize_link'),[])
  const other=await boot(t)
  await other.click('article .hit')
  await act(other,'article-begin')
  await other.locator('.article-wait [data-action=browsers]').waitFor()
  assert.deepEqual(await uiCalls(other,'chrome_article'),[])
})

test('Chrome and Edge are opt-in independently and imports refresh the library', async (t) => {
  const p = await boot(t, { count: 0 })
  await act(p, 'settings')
  await act(p, 'browsers')
  const button = (name) => p.getByRole('button', { name, exact: true })
  await button('连接 Chrome').click()
  await p.getByText('其他浏览器').click()
  await button('连接 Edge').click()
  await button('断开 Edge').click()
  assert.ok(await button('断开 Chrome').isVisible())
  assert.ok(await button('连接 Edge').isVisible())
  await p.keyboard.press('Escape')
  await p.evaluate(() => {
    fixture.rows.set(1, { ...fixture.make(1), title: '论文记录', note: '阅读时长 5 分钟' })
    fixture.imported([1])
  })
  await p.getByText('论文记录', { exact: true }).first().waitFor()
  assert.equal((await uiCalls(p, 'browser_connection')).length, 4)
})

test('Chrome onboarding is optional and never registers or launches a browser on its own', async (t) => {
  const p = await boot(t, { count: 0, chromeInfo: { available: true } })
  await p.getByText('把仓鼠带到 Chrome').waitFor()
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [{}])
  assert.deepEqual(await uiCalls(p, 'browser_connection'), [])
  assert.equal(await p.evaluate(() => document.activeElement.textContent), '暂时跳过')
  await p.keyboard.press('Enter')
  await p.reload()
  await p.locator('.welcome').waitFor()
  assert.equal(await p.locator('dialog[open]').count(), 0)
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [])
})

test('Chrome preview guides loading and waits for a real ping before showing verification', async (t) => {
  const p = await boot(t, { count: 0, chromeInfo: { available: true } })
  await p.setViewportSize({ width: 780, height: 560 })
  await act(p, 'chrome-prepare')
  await p.getByText('在 Chrome 完成安装').waitFor()
  assert.equal(await p.locator('.chrome-path').textContent(), '/test/ReadingExtension')
  assert.match(await p.locator('.chrome-panel').textContent(), /等待插件验证/)
  assert.ok(await p.locator('dialog').evaluate((d) => d.scrollWidth <= d.clientWidth))
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [{}, { action: 'prepare' }])
  await p.evaluate(() => fixture.verify('0.3.1'))
  await p.getByText('Chrome 已验证').waitFor()
  assert.match(await p.locator('.chrome-panel').textContent(), /v0.3.1/)
  assert.equal(await p.locator('.chrome-guide').count(), 0)
  await p.getByText('断开 Chrome').click()
  await p.getByText('连接 Chrome', { exact: true }).waitFor()
  assert.doesNotMatch(await p.locator('.chrome-panel').textContent(), /已验证/)
})

test('Chrome store path only appears for configured builds and does not unpack files', async (t) => {
  const p = await boot(t, { count: 0, chromeInfo: { available: true, store: true } })
  await act(p, 'chrome-install')
  await p.getByText(/等待插件验证/).waitFor()
  assert.equal(await p.locator('.chrome-path').count(), 0)
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [{}, { action: 'install' }])
  await p.keyboard.press('Escape')
  await p.evaluate(() => fixture.verify('0.3.1'))
  assert.equal(await p.locator('dialog[open]').count(), 0)
})

test('an existing Chrome preview is only upgraded after an explicit backup and update', async (t) => {
  const p = await boot(t, { chromeInfo: { available: true, registered: true, state: 'outdated' } })
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [])
  await act(p, 'settings')
  await act(p, 'browsers')
  await p.getByText('备份并更新').waitFor()
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [{}])
  await act(p, 'chrome-update')
  await p.getByText('插件已更新，请在 Chrome 重新加载').waitFor()
  assert.deepEqual(await uiCalls(p, 'chrome_setup'), [{}, { action: 'update' }])
})

test('a launch failure preserves the manual instructions and shows the actual registration state', async (t) => {
  const p = await boot(t, { count: 0, chromeInfo: { available: true, fail: true } })
  await act(p, 'chrome-prepare')
  await p.getByText(/请手动打开 Chrome/).waitFor()
  await p.getByText('断开 Chrome').waitFor()
  assert.equal(await p.locator('.chrome-path').textContent(), '/test/ReadingExtension')
})

test('updates need explicit consent, display progress and recover after a failed install', async (t) => {
  const p = await boot(t, { release })
  await p.getByText('有新版本').waitFor()
  assert.equal(await p.locator('dialog[open]').count(), 0)
  assert.equal((await uiCalls(p, 'check_update')).length, 1)
  await act(p, 'settings')
  assert.match(await p.textContent('#update-status'), /当前版本 v0.6.2.*v0.7.0/)
  await p.getByRole('button', { name: '查看更新' }).click()
  assert.equal(await p.textContent('.update-notes'), release.notes)
  assert.equal(await p.locator('.update-notes img').count(), 0)
  assert.equal(await p.evaluate(() => document.activeElement.textContent), '稍后')
  await p.keyboard.press('Enter')
  assert.deepEqual(await uiCalls(p, 'install_update'), [])
  await act(p, 'settings')
  await act(p, 'update-check')
  await p.getByRole('button', { name: '更新并重启' }).dblclick()
  assert.deepEqual(await uiCalls(p, 'install_update'), [{ version: release.version }])
  await p.keyboard.press('Escape')
  await p.mouse.click(2, 2)
  await p.evaluate(() => fixture.progress({ downloaded: 1024, total: null, installing: false }))
  assert.match(await p.innerText('#update-progress'), /1 KB/)
  await p.evaluate(() => fixture.progress({ downloaded: 1024, total: 4096, installing: false }))
  assert.match(await p.innerText('#update-progress'), /25%/)
  await p.evaluate(() => fixture.progress({ downloaded: 4096, total: 4096, installing: true }))
  assert.match(await p.innerText('#update-progress'), /校验并安装/)
  await p.evaluate(() => fixture.failInstall('下载失败 <b>重试</b>'))
  assert.equal(await p.getByRole('alert').innerText(), '下载失败 <b>重试</b>')
  await p.getByRole('button', { name: '返回设置' }).click()
  await p.getByRole('button', { name: '检查更新' }).click()
  await p.getByRole('button', { name: '查看更新' }).click()
  assert.equal((await uiCalls(p, 'install_update')).length, 1)
  await act(p, 'update-install')
  await p.evaluate(() => fixture.finishInstall())
  await p.getByText('安装完成，正在重启…').waitFor()
})

test('disabling automatic checks persists and drops a stale reply after a manual check', async (t) => {
  const p = await boot(t, { deferUpdate: true })
  await p.waitForFunction(() => !!fixture.finishCheck)
  await act(p, 'settings')
  const auto = p.getByRole('switch', { name: '自动检查更新' })
  assert.equal(await auto.getAttribute('aria-checked'), 'true')
  await auto.click()
  await p.evaluate(() => (fixture.onCheck = () => null))
  await p.getByRole('button', { name: '检查更新' }).click()
  await p.getByText(/已是最新版本/).waitFor()
  await p.evaluate((r) => fixture.finishCheck(r), release)
  assert.equal(await p.textContent('#update-indicator'), '')
  await p.reload()
  await act(p, 'settings')
  assert.equal(await auto.getAttribute('aria-checked'), 'false')
  assert.deepEqual(await uiCalls(p, 'check_update'), [])
})

test('online preference pauses daily update checks without blocking manual retry', async (t) => {
  const p = await boot(t, { clock: true, online: false })
  await act(p, 'settings')
  assert.match(await p.textContent('#update-hint'), /自动检查暂停/)
  assert.deepEqual(await uiCalls(p, 'check_update'), [])
  await p.evaluate(() => (fixture.onCheck = () => Promise.reject('网络不可用')))
  await act(p, 'update-check')
  await p.getByText(/网络不可用/).waitFor()
  await p.evaluate(() => (fixture.onCheck = () => null))
  await act(p, 'update-check')
  await p.getByText(/已是最新版本/).waitFor()
  await p.getByRole('switch', { name: '联网解析' }).click()
  await p.waitForFunction(() => fixture.calls.filter((c) => c.cmd === 'check_update').length === 3)
  await p.clock.fastForward('24:00:00')
  assert.equal((await uiCalls(p, 'check_update')).length, 4)
  await p.getByRole('switch', { name: '联网解析' }).click()
  await p.clock.fastForward('24:00:00')
  assert.equal((await uiCalls(p, 'check_update')).length, 4)
})

test('a check can outlive settings without replacing an editor or starting an install', async (t) => {
  const p = await boot(t, { online: false, deferUpdate: true })
  await act(p, 'settings')
  await act(p, 'update-check')
  await p.keyboard.press('Escape')
  await act(p, 'settings')
  assert.ok(await p.getByRole('button', { name: '检查更新' }).isDisabled())
  await p.keyboard.press('Escape')
  await p.keyboard.press('Control+n')
  await p.fill('#url', 'https://example.org/draft')
  await p.evaluate((r) => fixture.finishCheck(r), release)
  assert.equal(await p.inputValue('#url'), 'https://example.org/draft')
  assert.equal(await p.evaluate(() => document.activeElement.id), 'url')
  assert.deepEqual(await uiCalls(p, 'install_update'), [])
})

test('an unsubmitted welcome link prevents an update restart', async (t) => {
  const p = await boot(t, { count: 0, release })
  await p.fill('#url', 'https://example.org/draft')
  await act(p, 'settings')
  await act(p, 'update-check')
  await act(p, 'update-install')
  await p.getByText(/还有未收藏的链接/).waitFor()
  assert.deepEqual(await uiCalls(p, 'install_update'), [])
  await p.keyboard.press('Escape')
  assert.equal(await p.inputValue('#url'), 'https://example.org/draft')
})

test('unsupported builds explain why updates are unavailable without going online', async (t) => {
  const updateInfo = { version: '0.6.2', supported: false, reason: '免安装版请手动更新。' }
  const p = await boot(t, { updateInfo })
  await act(p, 'settings')
  assert.match(await p.textContent('#update-status'), /v0\.6\.2.*免安装版请手动更新/)
  assert.ok(await p.getByRole('button', { name: '检查更新' }).isDisabled())
  assert.deepEqual(await uiCalls(p, 'check_update'), [])
})

const folders = [
  { id: 1, name: '项目', parent: null },
  { id: 2, name: '资料', parent: 1 },
]
const paste = (p, text) =>
  p.evaluate((content) => {
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', { value: { getData: () => content, files: [] } })
    document.activeElement.dispatchEvent(event)
  }, text)

test('pinyin search finds travel titles and place names in the production UI', async (t) => {
  const p = await boot(t, { count: 2 })
  await p.evaluate(() => {
    Object.assign(fixture.rows.get(1), { title: '旅游参考', tags: ['重庆'] })
    fixture.emit(1)
  })
  await p.getByText('旅游参考', { exact: true }).first().waitFor()
  for (const query of ['ly', 'lyck', 'lvyoucankao', 'chongqing']) {
    await p.fill('#search', query)
    assert.equal(await p.textContent('#total'), '1 个链接', query)
    assert.equal(await p.locator('article').getAttribute('data-id'), '1', query)
  }
})

test('preview a Markdown table, skip known links and import only checked rows without launching AI', async (t) => {
  const p = await boot(t, { folders })
  await p.setViewportSize({ width: 780, height: 560 })
  await act(p, 'add')
  await paste(
    p,
    '| Graphify | [GitHub](https://github.com/safishamsi/graphify) | 代码知识图谱 |\nhttps://example.com/1\nhttps://www.apple.com/\nhttps://www.apple.com/',
  )
  await p.waitForSelector('#lib-preview-form')
  assert.equal(await p.locator('.import-row.skip').count(), 2)
  assert.equal(await p.locator('.import-row input:checked').count(), 2)
  assert.equal((await uiCalls(p, 'save_batch')).length, 0)
  await p.uncheck('[data-row="2"]')
  await p.selectOption('#lib-preview-form [name=folder]', '2')
  await p.click('#lib-preview-form .primary')
  await p.waitForSelector('article[data-id="2"]')
  assert.deepEqual(await uiCalls(p, 'save_batch'), [
    {
      drafts: [{ title: 'Graphify', url: 'https://github.com/safishamsi/graphify', note: '代码知识图谱' }],
      folder: 2,
      readPages: false,
    },
  ])
  assert.equal((await uiCalls(p, 'summarize_link')).length, 0)
  assert.equal((await uiCalls(p, 'organize_link')).length, 0)
  await p.click('[data-folder="1"] .nav-row')
  assert.equal(await p.locator('article').count(), 1)
  await p.fill('#search', 'graphfy')
  assert.equal(await p.locator('article').count(), 1)
  await p.click('article .hit')
  assert.match(await p.textContent('#modal'), /项目 \/ 资料/)
})
test('large previews preserve individual choices across pages and browser HTML uses the local preview', async (t) => {
  const p = await boot(t, { count: 0 })
  await paste(p, Array.from({ length: 71 }, (_, i) => 'https://example.org/' + i).join('\n'))
  await p.waitForSelector('#lib-preview-form')
  await p.uncheck('#pick-all')
  await p.check('[data-row="0"]')
  await act(p, 'lib-next')
  await p.check('[data-row="64"]')
  await act(p, 'lib-prev')
  assert.equal(await p.isChecked('[data-row="0"]'), true)
  assert.match(await p.textContent('#picked-count'), /2 条/)
  await p.click('#lib-preview-form .primary')
  await p.waitForSelector('article')
  assert.equal(await p.locator('article').count(), 2)
  await act(p, 'add')
  await act(p, 'lib-import')
  const chooser = p.waitForEvent('filechooser')
  await act(p, 'lib-pick-file')
  await (
    await chooser
  ).setFiles({
    name: 'favorites.html',
    mimeType: 'text/html',
    buffer: Buffer.from('<A HREF="https://import.example/">HTML 书签</A>'),
  })
  await p.waitForSelector('#lib-preview-form')
  assert.match(await p.textContent('.import-row'), /HTML 书签/)
  assert.match((await uiCalls(p, 'preview_links')).at(-1).html, /import.example/)
  await p.keyboard.press('Escape')
  assert.equal((await uiCalls(p, 'save_batch')).length, 1)
})

test('nested collections, drag moves and removal keep bookmarks in the library', async (t) => {
  const p = await boot(t, { count: 3, folders })
  await p.click('.folder-heading [data-action=lib-new]')
  await p.fill('#lib-folder-form [name=name]', '比赛')
  await p.selectOption('#lib-folder-form [name=parent]', '1')
  await p.click('#lib-folder-form .primary')
  await p.waitForSelector('.collection-row[data-folder="3"]')
  await p.dragAndDrop('article[data-id="2"] .hit', '[data-folder="3"] .nav-row')
  await p.waitForFunction(() => fixture.rows.get(2).collection_id === 3)
  assert.deepEqual(await uiCalls(p, 'batch_edit'), [{ ids: [2], operation: { kind: 'collection', id: 3 } }])
  await p.click('[data-folder="3"] .nav-row')
  await p.waitForFunction(() => document.querySelectorAll('article').length === 1)
  await p.click('[data-folder="3"] .edit-folder')
  await act(p, 'lib-drop')
  await act(p, 'lib-drop-confirm')
  await p.waitForFunction(() => document.querySelectorAll('article').length === 3)
  assert.equal(await p.evaluate(() => fixture.rows.get(2).collection_id), null)
  assert.equal(await p.evaluate(() => fixture.rows.size), 3)
})

test('selection persists across virtual scrolling, only the filtered set is changed, and undo restores all', async (t) => {
  const p = await boot(t, { count: 327 })
  await p.setViewportSize({ width: 780, height: 560 })
  await act(p, 'lib-select')
  await p.click('article[data-id="327"] .hit')
  await p.locator('#results').evaluate((el) => (el.scrollTop = el.scrollHeight))
  await p.click('article[data-id="1"] .hit')
  assert.match(await p.textContent('#selection'), /已选 2/)
  await act(p, 'lib-tags')
  await p.fill('#lib-batch-form input', '仓鼠，灵感')
  await p.click('#lib-batch-form .primary')
  await p.waitForFunction(() => fixture.rows.get(1).tags[0] === '仓鼠')
  await p.waitForSelector('#modal', { state: 'hidden' })
  await p.fill('#search', 'cs')
  await p.waitForFunction(() => document.querySelectorAll('article').length === 2)
  await act(p, 'lib-select')
  await p.keyboard.press('Control+a')
  await act(p, 'lib-category')
  await p.fill('#lib-batch-form input', '灵感库')
  await p.click('#lib-batch-form .primary')
  await p.waitForFunction(() => fixture.rows.get(1).category === '灵感库')
  const args = await uiCalls(p, 'batch_edit')
  assert.deepEqual(args[0].operation, { kind: 'tags', mode: 'add', tags: ['仓鼠', '灵感'] })
  assert.deepEqual(args[1].ids, [327, 1])
  await p.waitForSelector('#modal', { state: 'hidden' })
  await act(p, 'lib-select')
  await act(p, 'lib-all')
  await act(p, 'lib-delete')
  await p.click('#lib-batch-form .primary')
  await p.waitForSelector('#toast.show [data-action=lib-undo]')
  assert.equal(await p.evaluate(() => fixture.rows.size), 325)
  await act(p, 'lib-undo')
  await p.waitForFunction(() => fixture.rows.size === 327)
  assert.deepEqual(await uiCalls(p, 'restore_deleted'), [{ ids: [327, 1], purge: false }])
  await p.waitForSelector('article')
  await act(p, 'lib-select')
  await p.keyboard.press('Escape')
  assert.ok(await p.isHidden('#selection'))
})
test('key persistence and organization require opt-in, connection probes use current storage', async (t) => {
  const p = await boot(t, { platform: 'MacIntel' })
  await act(p, 'configure-ai')
  assert.equal(await p.getAttribute('[data-action=ai-organize-auto]', 'aria-checked'), 'false')
  await act(p, 'ai-edit')
  assert.ok(!(await p.isChecked('[name=useKeychain]')))
  await p.check('[name=useKeychain]')
  assert.match(await p.textContent('.vault-option'), /macOS 钥匙串/)
  await act(p, 'ai-probe')
  assert.equal((await uiCalls(p, 'ai_test'))[0].useKeychain, false)
  await p.click('#provider-form [type=submit]')
  await p.waitForSelector('.key-storage')
  assert.equal((await uiCalls(p, 'ai_save'))[0].useKeychain, true)
  await act(p, 'ai-organize-auto')
  assert.equal(await p.getAttribute('[data-action=ai-organize-auto]', 'aria-checked'), 'true')
  assert.equal(await p.getAttribute('[data-action=ai-auto]', 'aria-checked'), 'false')
  await act(p, 'ai-probe')
  assert.equal((await uiCalls(p, 'ai_test'))[1].useKeychain, true)
  await act(p, 'ai-delete')
  await act(p, 'ai-remove')
  assert.deepEqual(await uiCalls(p, 'ai_delete'), [{ id: 'p', removeKeychain: true }])
  const q = await boot(t, { existingKey: true })
  await act(q, 'configure-ai')
  await act(q, 'ai-edit')
  assert.match(await q.textContent('.vault-option'), /Windows 凭据管理器/)
  await q.uncheck('[name=useKeychain]')
  assert.match(await q.textContent('.vault-hint'), /移除/)
  await q.click('#provider-form [type=submit]')
  assert.equal((await uiCalls(q, 'ai_save'))[0].useKeychain, false)
})
test('AI suggestions do not write until confirmed and users can keep the original title', async (t) => {
  const p = await boot(t)
  await p.click('article .hit')
  await act(p, 'lib-suggest')
  await act(p, 'lib-request')
  await p.waitForSelector('#lib-apply-suggestion')
  assert.deepEqual(await uiCalls(p, 'organize_link'), [{ id: 1, profileId: 'p', apply: false }])
  assert.equal((await uiCalls(p, 'update')).length, 0)
  await p.uncheck('[name=title]')
  await p.click('#lib-apply-suggestion .primary')
  await p.waitForFunction(() => fixture.rows.get(1).category === '开发技术')
  assert.deepEqual(await uiCalls(p, 'update'), [
    { id: 1, value: { category: '开发技术', tags: ['开源', '仓鼠'] } },
  ])
  assert.match(await p.textContent('article h2'), /示例链接/)
})

async function task(page, action) {
  await act(page, 'lib-select')
  await act(page, 'lib-all')
  await act(page, 'lib-more')
  await act(page, action)
  await page.click('#lib-job-form .primary')
}
test('summary queue waits for completion, caps concurrency and retries only affected IDs', async (t) => {
  const p = await boot(t, { count: 5 })
  await p.evaluate(() => {
    fixture.active = fixture.peak = 0
    fixture.onSummary = async (args) => {
      fixture.peak = Math.max(fixture.peak, ++fixture.active)
      await new Promise((resolve) => setTimeout(resolve, 70))
      fixture.active--
      const row = fixture.rows.get(args.id)
      if (args.id === 2 && !args.textOnce) {
        row.summary_error = '无法读网页'
        row.summary_can_retry_text = true
        throw row.summary_error
      }
      row.summary = '已总结'
      row.summary_error = null
    }
  })
  await task(p, 'lib-summary')
  await p.waitForSelector('[data-action=lib-report]')
  assert.equal(await p.evaluate(() => fixture.peak), 2)
  assert.equal((await uiCalls(p, 'summarize_link')).length, 5)
  await act(p, 'lib-report')
  assert.match(await p.textContent('#modal'), /无法读网页/)
  await act(p, 'lib-retry-local')
  assert.match(await p.textContent('#lib-job-form'), /本机提取/)
  await p.click('#lib-job-form .primary')
  await p.waitForSelector('#queue', { state: 'hidden' })
  const calls = await uiCalls(p, 'summarize_link')
  assert.deepEqual(calls.map((a) => a.id).sort(), [1, 2, 2, 3, 4, 5])
  assert.ok(calls.every((a) => a.wait))
  assert.ok(calls.at(-1).textOnce)
  assert.equal(await p.locator('.summary-preview').count(), 5)
})
test('authentication errors and explicit stop prevent new requests', async (t) => {
  const p = await boot(t, { count: 9 })
  await p.evaluate(
    () =>
      (fixture.onSummary = async () => {
        throw 'HTTP 401 · 请检查 API Key'
      }),
  )
  await task(p, 'lib-summary')
  await p.waitForSelector('[data-action=lib-resume]')
  assert.ok((await uiCalls(p, 'summarize_link')).length <= 2)
  await act(p, 'lib-hide')
  await p.evaluate(() => {
    fixture.resolvers = []
    fixture.onSummary = async () => new Promise((resolve) => fixture.resolvers.push(resolve))
  })
  const before = (await uiCalls(p, 'summarize_link')).length
  await task(p, 'lib-summary')
  await p.waitForFunction(() => fixture.resolvers.length === 2)
  await act(p, 'lib-stop')
  await p.evaluate(() => fixture.resolvers.forEach((f) => f()))
  await p.waitForSelector('[data-action=lib-resume]')
  assert.equal((await uiCalls(p, 'summarize_link')).length, before + 2)
})
test('bulk organization, duplicate review and link checks never remove a bookmark', async (t) => {
  const p = await boot(t, { count: 4 })
  await p.evaluate(() => {
    fixture.rows.get(2).url = 'https://example.com/1?utm_source=share'
    fixture.emit(2)
  })
  await task(p, 'lib-organize')
  await p.waitForSelector('#queue', { state: 'hidden' })
  await p.waitForFunction(() =>
    [...document.querySelectorAll('article h2')].every((h) => h.textContent === '清晰的新标题'),
  )
  assert.equal((await uiCalls(p, 'organize_link')).filter((a) => a.apply).length, 4)
  await act(p, 'lib-tools')
  await act(p, 'lib-duplicates')
  assert.equal(await p.locator('article').count(), 2)
  assert.equal(await p.locator('.compare-label').count(), 2)
  assert.match(await p.textContent('#results'), /utm_source=share/)
  await act(p, 'lib-tools')
  await act(p, 'lib-review')
  await act(p, 'lib-check-all')
  assert.equal((await uiCalls(p, 'check_link')).length, 0)
  await p.click('#lib-job-form .primary')
  await p.waitForSelector('[data-action=lib-report]')
  await act(p, 'lib-report')
  await p.click('[data-health=gone]')
  assert.equal(await p.locator('article').count(), 2)
  assert.equal(await p.locator('.health-chip.gone').count(), 2)
  assert.equal(await p.evaluate(() => fixture.rows.size), 4)
  assert.equal((await uiCalls(p, 'remove')).length, 0)
})
test('backup preview binds the selected file, merge is default and replacement needs explicit confirmation', async (t) => {
  const p = await boot(t, { count: 3 })
  await act(p, 'lib-tools')
  await act(p, 'lib-backups')
  await act(p, 'lib-daily')
  await p.waitForSelector('[data-action=lib-daily][aria-checked=true]')
  await act(p, 'lib-export')
  assert.deepEqual(await uiCalls(p, 'export_backup'), [{ html: false }])
  await act(p, 'lib-restore')
  assert.ok(await p.isChecked('[value=merge]'))
  assert.equal((await uiCalls(p, 'apply_backup')).length, 0)
  await p.keyboard.press('Escape')
  await p.waitForFunction(() =>
    fixture.calls.some((c) => c.cmd === 'apply_backup' && c.args.mode === 'discard'),
  )
  await act(p, 'lib-tools')
  await act(p, 'lib-backups')
  await act(p, 'lib-restore')
  await p.check('[value=replace]')
  await p.click('#lib-restore-form .primary')
  assert.equal((await uiCalls(p, 'apply_backup')).length, 1)
  await p.check('[name=consent]')
  await p.click('#lib-restore-form .primary')
  await p.waitForFunction(() => fixture.calls.filter((c) => c.cmd === 'library').length === 2)
  assert.deepEqual((await uiCalls(p, 'apply_backup')).at(-1), { token: 'selected-backup', mode: 'replace' })
})
test('trash supports restoration after dismissing the undo toast and deletion needs confirmation', async (t) => {
  const p = await boot(t, { count: 2 })
  await p.click('article .hit')
  await act(p, 'delete')
  await act(p, 'remove')
  await p.waitForSelector('[data-action=lib-undo]')
  await act(p, 'lib-tools')
  await act(p, 'lib-trash')
  await act(p, 'lib-purge')
  assert.equal((await uiCalls(p, 'restore_deleted')).length, 0)
  await act(p, 'lib-trash')
  await act(p, 'lib-recover')
  await p.waitForFunction(() => fixture.rows.size === 2)
  await p.waitForSelector('#modal .empty-note')
  assert.equal(await p.locator('article').count(), 2)
})

test('reading popup sorts by time, imports only visible selections and shows a manual fallback', async (t) => {
  const page = await browser.newPage({ viewport: { width: 404, height: 600 } })
  t.after(() => page.close())
  await page.route('**/*', (route) => {
    const url = new URL(route.request().url())
    if (url.origin !== 'https://reading.test') return route.abort()
    return route.fulfill({ path: join('extension', url.pathname) })
  })
  await page.addInitScript(() => {
    const entries = ['第二篇', '第一篇 <img src=x>'].map((title, i) => ({
      title, url: 'https://journal.example.org/' + i + '.pdf#page=8', ms: 61000 * (i + 1), visits: 2, lastAt: Date.now(),
    }))
    window.sent = []
    window.chrome ??= {}
    window.chrome.runtime = {
      sendMessage: async () => ({ entries, started: true, paused: true, idleSeconds: 120 }),
      sendNativeMessage: async (name, data) => {
        window.sent.push({ name, data })
        if (window.sent.length > 1) throw new Error('desktop unavailable')
        return { added: 1 }
      },
    }
  })
  await page.goto('https://reading.test/popup.html')
  const rows = page.locator('.entry')
  await rows.first().waitFor()
  assert.equal(await rows.first().locator('strong').textContent(), '第一篇 <img src=x>')
  assert.equal(await rows.locator('img').count(), 0)
  assert.equal(await page.locator('.pick:checked').count(), 0)
  assert.equal(await rows.first().locator('a').getAttribute('href'), 'https://journal.example.org/1.pdf#page=8')
  await page.locator('#all').check()
  await page.locator('#search').fill('第二篇')
  await page.locator('#import').click()
  await page.getByText('已导入 1 条。').waitFor()
  const [request] = await page.evaluate(() => window.sent)
  assert.equal(request.name, 'app.cyberhamster.reading')
  assert.equal(request.data.items.length, 1)
  assert.equal(request.data.items[0].title, '第二篇')
  await page.locator('.pick').check()
  await page.locator('#import').click()
  await page.getByRole('button', { name: '复制导入文本' }).waitFor()
  assert.ok(await page.locator('.pick').isChecked())
})

test('floating hamster recovers from page rewrites without overriding a deliberate hide', async (t) => {
  const page = await browser.newPage({ viewport: { width: 920, height: 680 } })
  t.after(() => page.close())
  await page.setContent('<!doctype html><html><body><main>Paper</main></body></html>')
  await page.evaluate(() => {
    const id = 'reading-test'
    window.chrome ??= {}
    window.chrome.runtime = {
      id,
      getURL: () => 'about:blank',
      onMessage: { addListener: (listener) => {
        window.toggle = (floating) => listener({ type: 'floating-toggle', floating }, { id })
      } },
      sendMessage: async () => ({ floating: true, position: { right: false, ratio: 0.45 } }),
    }
  })
  await page.addScriptTag({ path: 'extension/floating.js' })
  const ball = page.locator('#cyber-hamster-reading')
  await ball.waitFor()
  const initial = await ball.boundingBox()
  assert.equal(initial.x, 12)
  await ball.evaluate((node) => node.remove())
  await ball.waitFor({ timeout: 3000 })
  await ball.evaluate((node) => { node.style.cssText = 'display:none!important' })
  await ball.waitFor({ timeout: 3000 })
  await page.evaluate(() => {
    const html = document.documentElement
    window.launcher = document.querySelector('#cyber-hamster-reading')
    html.replaceWith(html.cloneNode(true))
  })
  await page.waitForFunction(() => window.launcher.isConnected, null, { timeout: 3000 })
  assert.equal(await ball.count(), 1)
  assert.deepEqual(await ball.boundingBox(), initial)
  await page.evaluate(() => {
    document.querySelector('#cyber-hamster-reading').remove()
    queueMicrotask(() => window.toggle(false))
  })
  await page.waitForTimeout(350)
  assert.equal(await ball.count(), 0)
  await page.evaluate(() => window.toggle(true))
  await ball.waitFor({ timeout: 3000 })
  assert.deepEqual(await ball.boundingBox(), initial)
})

test('a paused reader can save, undo and resolve a desktop revision conflict without losing a draft', async (t) => {
  const p = await browser.newPage({ viewport: { width: 404, height: 600 } })
  t.after(() => p.close())
  await p.route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.origin !== 'https://reader.test') return route.abort()
    return route.fulfill({ path: join('extension', url.pathname) })
  })
  await p.addInitScript(() => {
    const tab = { id: 7, active: true, url: 'https://journal.example.org/1', title: '合成论文' }
    window.chrome ??= {}
    chrome.tabs = { query: async () => [tab] }
    window.saved = null
    window.messages = []
    chrome.runtime = {
      sendMessage: async () => ({ entries: [], started: false, paused: true, idleSeconds: 120 }),
      sendNativeMessage: async (_, msg) => {
        window.messages.push(msg.type)
        if (msg.type === 'save') {
          saved = { url: msg.url, title: msg.title, note: '', tags: [], revision: '1' }
          return { bookmark: structuredClone(saved), created: true, token: 'once' }
        }
        if (msg.type === 'undo') {
          if (msg.token !== 'once') throw Error('wrong token')
          saved = null
        }
        if (msg.type === 'edit') {
          if (msg.revision !== saved.revision) return { conflict: true, error: '收藏已变更' }
          saved = { ...saved, note: msg.note, tags: msg.tags, revision: '3' }
        }
        return { bookmark: structuredClone(saved) }
      },
    }
  })
  await p.goto('https://reader.test/popup.html')
  await p.locator('#start').waitFor()
  await p.locator('#bookmark-save').click()
  await p.locator('#bookmark-undo').click()
  await p.locator('#bookmark-save').click()
  await p.locator('#bookmark-edit').click()
  await p.fill('#bookmark-note', '浏览器草稿')
  await p.fill('#bookmark-tags', '机器学习，待精读，机器学习')
  await p.evaluate(() => {
    saved.note = '桌面端的笔记 <img src=x>'
    saved.revision = '2'
  })
  await p.locator('#bookmark-submit').click()
  await p.locator('#bookmark-status.error').waitFor()
  await p.locator('#bookmark-reload').click()
  await p.locator('#bookmark-compare').waitFor()
  assert.equal(await p.locator('#bookmark-note').inputValue(), '浏览器草稿')
  assert.equal(await p.locator('#bookmark-remote img').count(), 0)
  assert.match(await p.locator('#bookmark-remote').textContent(), /桌面端的笔记/)
  await p.locator('#bookmark-keep').click()
  await p.locator('#bookmark-submit').click()
  await p.locator('#bookmark-edit').waitFor()
  const { saved, messages } = await p.evaluate(() => ({ saved: window.saved, messages: window.messages }))
  assert.deepEqual(saved.tags, ['机器学习', '待精读'])
  assert.equal(saved.note, '浏览器草稿')
  assert.equal(saved.revision, '3')
  assert.equal(messages.filter(kind => kind === 'save').length, 2)
  assert.ok(await p.locator('#bookmark-undo').isHidden())
  assert.ok(await p.locator('#start').isVisible())
})

const catList = '#nav [data-type=category]'
const category = (p, name) => p.locator(catList).filter({ hasText: name })
const categoryForm = '#lib-cat-form'
const saveCategory = async (p, name) => {
  if (name) await p.fill(categoryForm + ' input[name=name]', name)
  await p.click(categoryForm + ' button[type=submit]')
}
const catNames = (p) => p.locator(catList).evaluateAll((els) => els.map((el) => el.dataset.name))

test('category creation preserves empty categories and never injects markup or duplicates', async (t) => {
  const p = await boot(t, { count: 0, categories: ['知识学习', '未分类'] })
  assert.deepEqual(await catNames(p), ['知识学习', '未分类'])
  await act(p, 'lib-cat-new')
  await saveCategory(p, '知识学习')
  await p.waitForSelector('#modal .warning')
  assert.match(await p.textContent('#modal .warning'), /已存在/)
  assert.equal(await p.inputValue('#lib-cat-form input'), '知识学习')
  const name = '论文 <b>Research</b> & "A"'
  await saveCategory(p, '  ' + name + '  ')
  await p.waitForSelector('#modal', { state: 'hidden' })
  assert.deepEqual(await catNames(p), ['知识学习', '未分类', name])
  assert.equal(await p.locator(catList + ' b').count(), 0)
  await category(p, 'Research').click()
  assert.equal(await p.textContent('#title'), name)
  assert.equal(await p.textContent('#total'), '0 个链接')
  await act(p, 'lib-cat-manage')
  assert.equal(await p.locator('#category-list li').count(), 3)
  assert.equal(await p.locator('#category-list [data-name="未分类"] button[data-action=lib-cat-edit]:enabled').count(), 0)
  assert.equal(await p.locator('#category-list li b').count(), 0)
})

test('category rename, merge and delete follow the selected sidebar and retain all bookmarks', async (t) => {
  const p = await boot(t, { count: 2, categories: ['知识学习', '论文', '未分类'] })
  await category(p, '知识学习').click()
  await category(p, '知识学习').click({ button: 'right' })
  await saveCategory(p, '研究材料')
  await p.waitForSelector('#modal', { state: 'hidden' })
  assert.equal(await p.textContent('#title'), '研究材料')
  assert.equal(await p.textContent('#total'), '2 个链接')
  assert.deepEqual(await catNames(p), ['研究材料', '论文', '未分类'])
  await category(p, '研究材料').click({ button: 'right' })
  await act(p, 'lib-cat-merge')
  assert.match(await p.textContent('#lib-cat-form'), /2 条收藏/)
  assert.equal(await p.locator('#lib-cat-form option[value="研究材料"]').count(), 0)
  await p.selectOption('#lib-cat-form select[name=to]', '论文')
  await saveCategory(p)
  await p.waitForSelector('#modal', { state: 'hidden' })
  assert.equal(await p.textContent('#title'), '论文')
  assert.deepEqual(await catNames(p), ['论文', '未分类'])
  await category(p, '论文').click({ button: 'right' })
  await act(p, 'lib-cat-delete')
  assert.match(await p.textContent('#lib-cat-form'), /未分类/)
  await p.click('#lib-cat-form .secondary')
  assert.equal(await p.inputValue('#lib-cat-form input[name=name]'), '论文')
  assert.equal((await uiCalls(p, 'change_category')).length, 2)
  await act(p, 'lib-cat-delete')
  await saveCategory(p)
  await p.waitForSelector('#modal', { state: 'hidden' })
  assert.deepEqual(await catNames(p), ['未分类'])
  assert.equal(await p.textContent('#title'), '未分类')
  assert.equal(await p.textContent('#total'), '2 个链接')
  assert.deepEqual(await p.evaluate(() => [...fixture.rows.values()].map((r) => r.category)), ['未分类', '未分类'])
  assert.equal((await uiCalls(p, 'remove')).length, 0)
})

test('dragging categories changes order only, dragging bookmarks reclassifies, and keyboard moves work', async (t) => {
  const p = await boot(t, { categories: ['知识学习', '科研论文', '未分类'] })
  await category(p, '知识学习').dragTo(category(p, '科研论文'), { targetPosition: { x: 22, y: 25 } })
  await p.waitForFunction(() => document.querySelector('#nav [data-type=category]').dataset.name === '科研论文')
  assert.deepEqual(await catNames(p), ['科研论文', '知识学习', '未分类'])
  assert.equal((await uiCalls(p, 'batch_edit')).length, 0)
  await p.locator('article .hit').dragTo(category(p, '科研论文'))
  await p.waitForFunction(() => fixture.rows.get(1).category === '科研论文')
  assert.equal((await uiCalls(p, 'change_category')).length, 1)
  await act(p, 'lib-cat-manage')
  const up = p.locator('#category-list [data-name="未分类"] [data-action=lib-cat-up]')
  await up.press('Enter')
  await p.waitForFunction(() => document.querySelectorAll('#category-list li')[1]?.dataset.name === '未分类')
  assert.deepEqual(await catNames(p), ['科研论文', '未分类', '知识学习'])
  await p.locator('#category-list [data-name="科研论文"] .cat-name').click()
  await saveCategory(p, '科研笔记')
  await p.waitForSelector('#category-list [data-name="科研笔记"]')
  assert.deepEqual(await catNames(p), ['科研笔记', '未分类', '知识学习'])
})

test('typed categories sync with the sidebar, empty names survive and failed moves keep the order', async (t) => {
  const p = await boot(t, { categories: ['知识学习', '论文', '未分类'] })
  await p.click('article .hit')
  await act(p, 'edit')
  await p.fill('#edit-form input[name=category]', '新分组')
  await p.click('#edit-form .primary')
  await p.waitForSelector('#nav [data-name="新分组"]')
  await p.keyboard.press('Escape')
  await act(p, 'lib-cat-manage')
  await p.evaluate(() => { fixture.onCategory = () => { throw '保存分类失败' } })
  await p.click('#category-list [data-name="新分组"] [data-action=lib-cat-up]')
  await p.waitForSelector('#modal .warning')
  assert.match(await p.textContent('#modal .warning'), /保存分类失败/)
  assert.deepEqual(await catNames(p), ['知识学习', '论文', '未分类', '新分组'])
})

test('a delayed category rename keeps the search and any newer bookmark draft', async (t) => {
  const p = await boot(t)
  await category(p, '知识学习').click()
  await p.fill('#search', '示例')
  await p.evaluate(() => {
    fixture.onCategory = () => new Promise((resolve) => { fixture.finishRename = resolve })
  })
  await category(p, '知识学习').click({ button: 'right' })
  await saveCategory(p, '笔记本')
  await p.waitForFunction(() => !!fixture.finishRename)
  await p.keyboard.press('Escape')
  await p.click('article .hit')
  await act(p, 'edit')
  await p.fill('#edit-form [name=note]', '正在编辑的笔记')
  await p.evaluate(() => fixture.finishRename())
  await p.waitForFunction(() => document.querySelector('#edit-form [name=category]')?.value === '笔记本')
  assert.equal(await p.inputValue('#edit-form [name=note]'), '正在编辑的笔记')
  assert.equal(await p.inputValue('#search'), '示例')
  assert.equal(await p.textContent('#title'), '笔记本')
  assert.equal(await p.locator('#categories option[value="知识学习"]').count(), 0)
  await p.click('#edit-form .primary')
  assert.deepEqual((await uiCalls(p, 'update'))[0].value, { note: '正在编辑的笔记' })
})

test('AI preview cannot silently recreate a category that no longer exists', async (t) => {
  const p = await boot(t, { categories: ['知识学习', '未分类'] })
  await p.click('article .hit')
  await act(p, 'lib-suggest')
  assert.match(await p.textContent('#modal'), /发送分类名称/)
  await act(p, 'lib-request')
  await p.click('#lib-apply-suggestion .primary')
  await p.waitForSelector('#modal .warning')
  assert.match(await p.textContent('#modal .warning'), /分类已改变/)
  assert.deepEqual(await uiCalls(p, 'update'), [])
  await p.uncheck('#lib-apply-suggestion [name=category]')
  await p.click('#lib-apply-suggestion .primary')
  await p.waitForSelector('#modal', { state: 'hidden' })
  assert.equal(await p.evaluate(() => fixture.rows.get(1).category), '知识学习')
  assert.deepEqual(await catNames(p), ['知识学习', '未分类'])
})
