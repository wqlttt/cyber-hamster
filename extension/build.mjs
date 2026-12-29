// Build the companion extension into extension/dist with esbuild.
// Run: node extension/build.mjs
import { build } from 'esbuild'
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'

const root = process.cwd()
const ext = join(root, 'extension')
const dist = join(ext, 'dist')
rmSync(dist, { recursive: true, force: true })
mkdirSync(join(dist, 'icons'), { recursive: true })

await build({
  entryPoints: {
    background: join(ext, 'src/background.js'),
    content: join(ext, 'src/content.js'),
    options: join(ext, 'src/options.js'),
    popup: join(ext, 'src/popup.js'),
  },
  outdir: dist,
  bundle: true,
  format: 'iife',
  target: 'chrome110',
  logLevel: 'warning',
})

copyFileSync(join(ext, 'manifest.json'), join(dist, 'manifest.json'))
copyFileSync(join(ext, 'options.html'), join(dist, 'options.html'))
copyFileSync(join(ext, 'popup.html'), join(dist, 'popup.html'))
mkdirSync(join(dist, 'assets'), { recursive: true })
copyFileSync(
  join(ext, 'assets/cyber_hamster_pocket.gif'),
  join(dist, 'assets/cyber_hamster_pocket.gif'),
)

const iconSources = ['src-tauri/icons/32x32.png', 'src-tauri/icons/128x128.png']
for (const source of iconSources) {
  if (!existsSync(join(root, source))) throw new Error(`missing icon: ${source}`)
  copyFileSync(join(root, source), join(dist, 'icons', source.endsWith('32x32.png') ? '32.png' : '128.png'))
}

const files = readdirSync(dist)
console.log(`extension built -> ${dist}: ${files.join(', ')}`)
