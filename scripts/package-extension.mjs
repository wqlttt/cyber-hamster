// Package the built extension (extension/dist) into a release zip that only
// contains what the browser needs to load the unpacked extension:
// manifest.json, scripts, pages, icons and assets.
// Run: node scripts/package-extension.mjs [--out <path>]
import { createWriteStream, existsSync, mkdirSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { createRequire } from 'node:module'

const require = createRequire(import.meta.url)
// No zip dependency in package.json: build a tiny ZIP writer with zlib deflate.
import { deflateRawSync } from 'node:zlib'

const args = process.argv.slice(2)
const outIndex = args.indexOf('--out')
const root = process.cwd()
const dist = join(root, 'extension/dist')
if (!existsSync(join(dist, 'manifest.json'))) {
  throw new Error('extension/dist/manifest.json 不存在，请先运行 npm run build:extension')
}
const out = outIndex >= 0 ? join(root, args[outIndex + 1]) : join(root, 'dist/CyberHamster-Extension.zip')
mkdirSync(dirname(out), { recursive: true })

function walk(dir) {
  const files = []
  for (const name of readdirSync(dir).sort()) {
    const full = join(dir, name)
    if (statSync(full).isDirectory()) files.push(...walk(full))
    else files.push(full)
  }
  return files
}

// CRC32 table for the ZIP central directory.
const crcTable = new Uint32Array(256)
for (let n = 0; n < 256; n++) {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  crcTable[n] = c >>> 0
}
function crc32(buf) {
  let crc = 0xffffffff
  for (const byte of buf) crc = crcTable[(crc ^ byte) & 0xff] ^ (crc >>> 8)
  return (crc ^ 0xffffffff) >>> 0
}

// Fixed timestamp keeps the archive reproducible across CI runs.
const DOS_TIME = 0x0000
const DOS_DATE = 0x0021 // 1980-01-01
const locals = []
const centrals = []
let offset = 0
for (const file of walk(dist)) {
  const name = relative(dist, file).replaceAll('\\', '/')
  const nameBuf = Buffer.from(name, 'utf8')
  const data = require('node:fs').readFileSync(file)
  const compressed = deflateRawSync(data)
  const useDeflate = compressed.length < data.length
  const body = useDeflate ? compressed : data
  const method = useDeflate ? 8 : 0
  const crc = crc32(data)

  const local = Buffer.alloc(30)
  local.writeUInt32LE(0x04034b50, 0)
  local.writeUInt16LE(20, 4)
  local.writeUInt16LE(0, 6)
  local.writeUInt16LE(method, 8)
  local.writeUInt16LE(DOS_TIME, 10)
  local.writeUInt16LE(DOS_DATE, 12)
  local.writeUInt32LE(crc, 14)
  local.writeUInt32LE(body.length, 18)
  local.writeUInt32LE(data.length, 22)
  local.writeUInt16LE(nameBuf.length, 26)
  local.writeUInt16LE(0, 28)
  locals.push(local, nameBuf, body)

  const central = Buffer.alloc(46)
  central.writeUInt32LE(0x02014b50, 0)
  central.writeUInt16LE(20, 4)
  central.writeUInt16LE(20, 6)
  central.writeUInt16LE(0, 8)
  central.writeUInt16LE(method, 10)
  central.writeUInt16LE(DOS_TIME, 12)
  central.writeUInt16LE(DOS_DATE, 14)
  central.writeUInt32LE(crc, 16)
  central.writeUInt32LE(body.length, 20)
  central.writeUInt32LE(data.length, 24)
  central.writeUInt16LE(nameBuf.length, 28)
  central.writeUInt16LE(0, 30)
  central.writeUInt16LE(0, 32)
  central.writeUInt16LE(0, 34)
  central.writeUInt16LE(0, 36)
  central.writeUInt32LE(0, 38)
  central.writeUInt32LE(offset, 42)
  centrals.push(central, nameBuf)
  offset += local.length + nameBuf.length + body.length
}

const centralSize = centrals.reduce((sum, b) => sum + b.length, 0)
const end = Buffer.alloc(22)
end.writeUInt32LE(0x06054b50, 0)
end.writeUInt16LE(0, 4)
end.writeUInt16LE(0, 6)
end.writeUInt16LE(centrals.length / 2, 8)
end.writeUInt16LE(centrals.length / 2, 10)
end.writeUInt32LE(centralSize, 12)
end.writeUInt32LE(offset, 16)
end.writeUInt16LE(0, 20)

const stream = createWriteStream(out)
for (const chunk of [...locals, ...centrals, end]) stream.write(chunk)
stream.end()
await new Promise((resolve, reject) => {
  stream.on('finish', resolve)
  stream.on('error', reject)
})
console.log(`extension packaged -> ${out}`)
