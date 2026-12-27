export type Draft = { url: string; title: string; note: string }
export type Preview = Draft & { category: string; issue: string | null }

function cleanLabel(s: string) {
  return s
    .replace(/^\s*(?:[-*+]|\d+[.)])\s+/u, '')
    .replace(/^[\s*_\x60]+|[\s*_\x60]+$/gu, '')
    .trim()
}
function unquote(url: string) {
  let raw = url.replace(/[.。；，、：！？”」』】》,;!]+$/u, '')
  for (const [left, right] of [
    ['(', ')'],
    ['（', '）'],
    ['[', ']'],
  ]) {
    const opens = raw.split(left).length
    let closes = raw.split(right).length
    while (raw.endsWith(right) && closes > opens) {
      raw = raw.slice(0, -1)
      closes--
    }
  }
  return raw
}

// Reduce [label](url) to one token first, including [url](url). Keep a
// redirect parameter like ?target=https://... inside its outer URL.
function cellLinks(cell: string) {
  const links: { url: string; label: string }[] = []
  const visible = cell.replace(
    /\[([^\]\n]{0,2048})\]\(\s*<?(https?:\/\/(?:[^()\s<>]|\([^()\s]*\))+)>?(?:\s+"[^"]*")?\s*\)/giu,
    (_, label: string, url: string) => {
      const title = /^https?:\/\//i.test(label) ? '' : cleanLabel(label)
      links.push({ url, label: title })
      return title
    },
  )
  const plain = visible.replace(/https?:\/\/[^\s<>"“”「」\x60|]+/giu, (raw: string) => {
    const separate = raw.replace(/([^=])(?=https?:\/\/)/gi, '$1\n').split('\n')
    for (const part of separate) {
      const url = unquote(part.replace(/[，。！？；、](?:点击|打开|请|查看|快来|复制此链接).*$/u, ''))
      if (url) links.push({ url, label: '' })
    }
    return ' '
  })
  return { links, label: cleanLabel(plain).replace(/^[<>]+$/, '') }
}

export function parseLinks(text: string): Draft[] {
  const entries: Draft[] = []
  const multipleLines = /[\r\n]/.test(text)
  for (const line of text.split(/\r\n?|\n/u)) {
    if (!/https?:\/\//i.test(line)) continue
    const values = line
      .trim()
      .replace(/^\||\|$/gu, '')
      .replace(/\\\|/gu, '\u0000')
      .split(/[|\t]/u)
    const cells = values.map((s) => cellLinks(s.trim().replace(/\u0000/g, '|')))
    const table = cells.length > 1
    const seen = new Set<string>()
    const firstLink = cells.findIndex((c) => c.links.length > 0)
    const name = table && firstLink >= 0 ? cells[0].label : ''
    const note = table
      ? cells
          .slice(Math.max(1, firstLink + 1))
          .filter((c) => !c.links.length)
          .map((c) => c.label)
          .filter(Boolean)
          .join(' · ')
      : ''
    for (const cell of cells) {
      for (const { url, label } of cell.links) {
        if (table && seen.has(url)) continue
        seen.add(url)
        const plain =
          multipleLines && !table && cell.links.length === 1 && !/复制打开抖音|看看【/u.test(line)
            ? cell.label.replace(/^[\s·:：–—-]+|[\s·:：–—-]+$/gu, '')
            : ''
        const title = name || label || (plain.length <= 120 ? plain : '')
        entries.push({ url, title, note })
        if (entries.length > 2000) return entries
      }
    }
  }
  return entries
}
