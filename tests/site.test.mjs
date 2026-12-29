import assert from 'node:assert/strict'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { chromium, webkit } from 'playwright'

const site = 'https://site.test/cyber-hamster/'
const latest = 'https://github.com/wqlttt/cyber-hamster/releases/latest'
const api = 'https://api.github.com/repos/wqlttt/cyber-hamster/releases/latest'
let browser
before(async () => {
  const engine = process.env.UI_ENGINE === 'webkit' ? webkit : chromium
  browser = await engine.launch({ executablePath: process.env.UI_BROWSER_PATH || undefined })
})
after(async () => browser?.close())

async function visit(t, response) {
  const page = await browser.newPage({ javaScriptEnabled: !!response })
  const errors = []
  page.on('pageerror', (error) => errors.push(String(error)))
  t.after(async () => {
    await page.close()
    assert.deepEqual(errors, [])
  })
  await page.route('**/*', (route) => {
    const url = route.request().url()
    if (url === api && response) {
      return route.fulfill({ headers: { 'Access-Control-Allow-Origin': '*' }, ...response })
    }
    if (!url.startsWith(site)) return route.abort()
    return route.fulfill({ path: join('docs', url.slice(site.length).split('?')[0] || 'index.html') })
  })
  await page.goto(site, { waitUntil: 'networkidle' })
  assert.equal(await page.locator('.more a').last().getAttribute('href'), latest)
  return page
}

test('all installers, checksums and notes track the latest release without JavaScript', async (t) => {
  const page = await visit(t)
  const links = await page.locator('a[href*="/releases/"]').evaluateAll((nodes) => nodes.map((a) => a.href))
  assert.deepEqual(links.sort(), [
    latest,
    latest,
    latest + '/download/CyberHamster-Windows-x64-Portable.zip',
    latest + '/download/CyberHamster-Windows-x64-Setup.exe',
    latest + '/download/CyberHamster-macOS-universal.dmg',
    latest + '/download/CyberHamster-macOS-universal.zip',
    latest + '/download/SHA256SUMS.txt',
  ])
  assert.equal(await page.textContent('#release-label'), '最新发布说明')
})

test('a published version updates the release label', async (t) => {
  const page = await visit(t, { json: { tag_name: 'v1.2.34', draft: false, prerelease: false } })
  assert.equal(await page.textContent('#release-label'), 'v1.2.34 发布说明')
})

for (const [reason, response] of Object.entries({
  'API rate limit': { status: 403 },
  'invalid tag': { json: { tag_name: '<img src=x>' } },
  draft: { json: { tag_name: 'v2.0.0', draft: true } },
  prerelease: { json: { tag_name: 'v2.0.0', prerelease: true } },
})) {
  test('keep a working, unversioned release link on ' + reason, async (t) => {
    const page = await visit(t, response)
    assert.equal(await page.textContent('#release-label'), '最新发布说明')
  })
}
