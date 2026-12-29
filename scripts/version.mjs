import { accessSync, constants, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const files = ['package.json', 'package-lock.json', 'src-tauri/tauri.conf.json', 'src-tauri/Cargo.toml', 'Cargo.lock']
const cargoVersion = /^(name\s*=\s*"cyber-hamster"\s+version\s*=\s*")([^"]*)"/m

function parts(version) {
  if (typeof version !== 'string' || !/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) {
    throw new Error(`请输入 X.Y.Z 格式的正式版本号，收到 ${version}`)
  }
  return version.split('.').map(BigInt)
}

export function compareVersions(a, b) {
  const left = parts(a)
  const right = parts(b)
  for (let i = 0; i < 3; i++) {
    if (left[i] !== right[i]) return left[i] < right[i] ? -1 : 1
  }
  return 0
}

function load(root) {
  return Object.fromEntries(files.map((file) => [file, readFileSync(join(root, file), 'utf8')]))
}

function validate(data) {
  const { version } = JSON.parse(data['package.json'])
  parts(version)
  const lock = JSON.parse(data['package-lock.json'])
  const versions = {
    'package-lock.json': lock.version,
    'package-lock.json packages[""]': lock.packages?.['']?.version,
    'src-tauri/tauri.conf.json': JSON.parse(data['src-tauri/tauri.conf.json']).version,
    'src-tauri/Cargo.toml': data['src-tauri/Cargo.toml'].match(cargoVersion)?.[2],
    'Cargo.lock': data['Cargo.lock'].match(cargoVersion)?.[2],
  }
  for (const [field, value] of Object.entries(versions)) {
    if (value !== version) throw new Error(`${field} 的版本与 package.json (${version}) 不一致`)
  }
  return version
}

export function readVersion(root = process.cwd()) {
  return validate(load(root))
}

export function setVersion(next, root = process.cwd()) {
  const data = load(root)
  const current = validate(data)
  if (compareVersions(next, current) <= 0) throw new Error(`新版本必须高于 ${current}`)

  // Keep JSON formatting, line endings and all third-party lock entries intact.
  const jsonVersion = /("version"\s*:\s*")[^"]*"/
  const lockRootVersion = /(""\s*:\s*\{[^{}]*?"version"\s*:\s*")[^"]*"/
  const replace = (_, prefix) => prefix + next + '"'
  const updated = { ...data }
  for (const file of files) {
    accessSync(join(root, file), constants.W_OK)
    updated[file] = data[file].replace(file.endsWith('.json') ? jsonVersion : cargoVersion, replace)
  }
  updated['package-lock.json'] = updated['package-lock.json'].replace(lockRootVersion, replace)
  if (validate(updated) !== next) throw new Error('无法定位版本号，未写入文件')
  for (const file of files) writeFileSync(join(root, file), updated[file])
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  try {
    if (process.argv.length !== 3) throw new Error('用法：npm run version:set -- X.Y.Z')
    setVersion(process.argv[2])
    console.log(`已将应用版本更新至 ${process.argv[2]}`)
  } catch (error) {
    console.error(error.message)
    process.exitCode = 1
  }
}
