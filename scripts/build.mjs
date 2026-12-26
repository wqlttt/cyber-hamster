import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { run } from '@tauri-apps/cli'

const args = process.argv.slice(2)
const index = args.indexOf('--target')
const target = index >= 0 ? args[index + 1] : args.find((arg) => arg.startsWith('--target='))?.slice(9)
const windows = target ? target.includes('windows') : process.platform === 'win32'
const mac = target ? target.includes('apple-darwin') : process.platform === 'darwin'
if (!windows && !mac) throw new Error('请在 macOS 或 Windows 上构建，或指定支持的 --target')

// Tauri switches the process working directory into src-tauri.
const root = process.cwd()
await run(['build', ...args])
process.chdir(root)
if (args.includes('--no-bundle')) process.exit(0)
const release = join(
  process.env.CARGO_TARGET_DIR || 'target',
  target || '',
  args.includes('--debug') ? 'debug' : 'release',
)
mkdirSync('dist', { recursive: true })
if (windows) {
  const dir = join(release, 'bundle', 'nsis')
  const installers = readdirSync(dir).filter((file) => file.endsWith('-setup.exe'))
  if (!installers.length) throw new Error('未找到 NSIS 安装包')
  for (const installer of installers) copyFileSync(join(dir, installer), join('dist', installer))
  copyFileSync(join(release, 'cyber-hamster.exe'), join('dist', 'CyberHamster.exe'))
  // GNU builds dynamically link the loader. Keep it beside the unpacked app.
  const loader = 'WebView2Loader.dll'
  if (existsSync(join(release, loader))) copyFileSync(join(release, loader), join('dist', loader))
} else {
  const app = 'CyberHamster.app'
  execFileSync('ditto', [join(release, 'bundle', 'macos', app), join('dist', app)])
  execFileSync('codesign', ['--verify', '--deep', '--strict', join('dist', app)])
}
