// Local preview packaging, adapted from owlzo's PR #1 (eb42a2b).
// This extension runs directly from source. Keep all build outputs outside it.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { deflateRawSync } from 'node:zlib'

const dist = join(process.cwd(), 'extension')
const store = process.argv.includes('--store')
const manifest = JSON.parse(readFileSync(join(dist, 'manifest.json'), 'utf8'))
const { version } = manifest
// The store assigns its own ID. Keep the unpacked preview key and history intact.
if (store) delete manifest.key
if (!/^\d+(?:\.\d+){1,3}$/.test(version)) throw new Error('无效的扩展版本')
const output = join('dist', store ? 'chrome-store' : 'reading-preview')
const out = join(output, `CyberHamster-${store ? 'Chrome' : 'Reading'}-${version}.zip`)
mkdirSync(output, { recursive: true })

function walk(dir) {
  const files = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name)
    if (entry.isDirectory() && entry.name === 'icons') files.push(...walk(full))
    if (entry.isFile() && /^(manifest\.json|[a-z0-9_-]+\.(?:js|html|css|png|webp))$/.test(entry.name)) files.push(full)
  }
  return files.sort()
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
  const data = store && name === 'manifest.json'
    ? Buffer.from(JSON.stringify(manifest, null, 2) + '\n')
    : readFileSync(file)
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

writeFileSync(out, Buffer.concat([...locals, ...centrals, end]))
console.log('扩展包已生成', out)
