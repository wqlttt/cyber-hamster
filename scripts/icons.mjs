import { copyFileSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { run } from '@tauri-apps/cli'

const root = process.cwd()
const dir = mkdtempSync(join(tmpdir(), 'cyber-hamster-icons-'))
try {
  await run(['icon', 'assets/hamster.png', '--output', dir])
  process.chdir(root)
  mkdirSync('src-tauri/icons', { recursive: true })
  for (const file of ['32x32.png', '128x128.png', '128x128@2x.png', 'icon.icns', 'icon.png', 'icon.ico'])
    copyFileSync(join(dir, file), join('src-tauri/icons', file))
  copyFileSync(join(dir, '128x128.png'), join('ui/public', 'mark.png'))
  copyFileSync(join(dir, '128x128.png'), join('docs', 'mark.png'))
} finally {
  rmSync(dir, { recursive: true, force: true })
}
