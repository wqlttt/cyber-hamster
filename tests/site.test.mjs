import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { after, before, test } from 'node:test'
import { chromium, webkit } from 'playwright'
import { renderSite } from '../scripts/site.mjs'

const site = 'https://site.test/cyber-hamster/'
const latest = 'https://github.com/wqlttt/cyber-hamster/releases/latest'
const template = readFileSync('docs/index.html', 'utf8')
let browser
before(async () => {
  const engine = process.env.UI_ENGINE === 'webkit' ? webkit : chromium
  browser = await engine.launch({ executablePath: process.env.UI_BROWSER_PATH || undefined })
})
after(async () => browser?.close())

async function visit(t, html = template) {
  const page = await browser.newPage({ javaScriptEnabled: false })
  const errors = []
  page.on('pageerror', (error) => errors.push(String(error)))
  t.after(async () => {
    await page.close()
    assert.deepEqual(errors, [])
  })
  await page.route('**/*', (route) => {
    const url = route.request().url()
    if (url === site) return route.fulfill({ contentType: 'text/html', body: html })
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

test('a published version is visible without a browser API request', async (t) => {
  const page = await visit(t, renderSite(template, { tag_name: 'v1.2.34', draft: false, prerelease: false }))
  assert.equal(await page.textContent('#release-label'), 'v1.2.34 发布说明')
})

for (const [reason, release] of Object.entries({
  'API error': { message: 'rate limit exceeded' },
  'invalid tag': { tag_name: '<img src=x>', draft: false, prerelease: false },
  draft: { tag_name: 'v2.0.0', draft: true, prerelease: false },
  prerelease: { tag_name: 'v2.0.0', draft: false, prerelease: true },
})) {
  test('keep the previous deployment on ' + reason, () => {
    assert.throws(() => renderSite(template, release), /正式版本/)
  })
}
