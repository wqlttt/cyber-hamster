import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readlinkSync, renameSync, rmdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join, resolve } from 'node:path'
import { chromium } from 'playwright'

if (process.platform !== 'darwin') throw new Error('请在 macOS 上制作 DMG')
const app = resolve(process.argv[2] ?? 'dist/CyberHamster.app')
if (basename(app) !== 'CyberHamster.app') throw new Error('请选择 CyberHamster.app')

function verifyApp(path) {
  execFileSync('codesign', ['--verify', '--deep', '--strict', path])
}

verifyApp(app)
const executable = join(app, 'Contents/MacOS/cyber-hamster')
const archs = execFileSync('lipo', ['-archs', executable], { encoding: 'utf8' }).trim().split(/\s+/)
const target = archs.includes('arm64') && archs.includes('x86_64') ? 'universal' : archs[0]
const output = resolve(`dist/CyberHamster-macOS-${target}.dmg`)
const size = { width: 680, height: 428 }

async function renderBackground(dir) {
  const browser = await chromium.launch({ executablePath: process.env.UI_BROWSER_PATH || undefined })
  try {
    // dmgbuild combines both scales into a single Retina TIFF.
    for (const scale of [1, 2]) {
      const page = await browser.newPage({ viewport: size, deviceScaleFactor: scale })
      await page.goto(new URL('./layout.html', import.meta.url).href)
      await page.evaluate(async () => {
        await document.images[0].decode()
        await document.fonts.ready
      })
      await page.screenshot({ path: join(dir, scale === 1 ? 'install.png' : 'install@2x.png') })
      await page.close()
    }
  } finally {
    await browser.close()
  }
}

function verifyImage(image) {
  execFileSync('hdiutil', ['verify', '-quiet', image], { stdio: 'inherit' })
  // Keep the mount outside the build directory so cleanup can never recurse into it.
  const mount = mkdtempSync(join(tmpdir(), 'cyberhamster-'))
  let attached = false
  try {
    execFileSync('diskutil', ['image', 'attach', '--readOnly', '--nobrowse', '--mountPoint', mount, image])
    attached = true
    const bundled = join(mount, basename(app))
    verifyApp(bundled)
    execFileSync('diff', ['-qr', app, bundled])
    if (readlinkSync(join(mount, 'Applications')) !== '/Applications') {
      throw new Error('安装盘的「应用程序」快捷方式无效')
    }
  } finally {
    if (attached) execFileSync('diskutil', ['eject', mount])
    if (existsSync(mount)) rmdirSync(mount)
  }
}

mkdirSync('dist', { recursive: true })
const dir = mkdtempSync(resolve('dist/.dmg-'))
try {
  await renderBackground(dir)
  const config = join(dir, 'settings.json')
  const image = join(dir, basename(output))
  const settings = {
    title: 'CyberHamster',
    icon: join(app, 'Contents/Resources/icon.icns'),
    background: join(dir, 'install.png'),
    format: 'UDZO',
    filesystem: 'HFS+',
    'icon-size': 104,
    'text-size': 14,
    window: { position: { x: 160, y: 125 }, size },
    contents: [
      { x: 172, y: 145, type: 'file', path: app },
      { x: 508, y: 145, type: 'link', path: '/Applications' },
    ],
  }
  writeFileSync(config, JSON.stringify(settings))
  execFileSync('dmgbuild', ['-s', config, settings.title, image], { stdio: 'inherit' })
  verifyImage(image)
  renameSync(image, output)
  console.log(output)
} finally {
  rmSync(dir, { recursive: true, force: true })
}
