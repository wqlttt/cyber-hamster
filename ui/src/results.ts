import type { Bookmark } from './model'
import { entry } from './view'

// Keep small collections fluid. Large collections render only the visible rows
// plus overscan. CSS owns card geometry and the container-dependent column count.
export function resultsView(
  root: HTMLElement,
  load: (node: Element) => void,
  unload: (node: Element) => void,
) {
  // The spacer belongs to the content. Padding the scrollport itself can
  // grow it beyond the window when there are thousands of off-screen rows.
  const content = document.createElement('div')
  content.className = 'result-items'
  const nodes = new Map<number, { item: Bookmark; element: HTMLElement }>()
  let items: Bookmark[] = []
  let frame = 0
  let first = -1
  let last = -1
  let geometry: { cols: number; stride: number } | undefined
  function paint(force = false) {
    if (!items.length) return
    let start = 0
    let end = items.length
    let restoreScroll: number | undefined
    if (root.classList.contains('virtual')) {
      const grid = root.classList.contains('grid')
      const style = getComputedStyle(content)
      const cols = grid ? Math.max(1, style.gridTemplateColumns.split(' ').length) : 1
      const gap = parseFloat(style.rowGap) || 0
      const stride = parseFloat(style.getPropertyValue('--row-height')) + gap
      const rows = Math.ceil(items.length / cols)
      const count = Math.ceil(root.clientHeight / stride) + 5
      if (geometry && (geometry.cols !== cols || geometry.stride !== stride)) {
        // Keep the same bookmark in view when resizing or switching views.
        const anchor = Math.floor(root.scrollTop / geometry.stride) * geometry.cols
        restoreScroll =
          root.scrollTop + root.clientHeight >= root.scrollHeight - 1
            ? rows * stride
            : Math.floor(anchor / cols) * stride
      }
      geometry = { cols, stride }
      const position = restoreScroll ?? root.scrollTop
      const offset = Math.max(0, Math.min(rows - count, Math.floor(position / stride) - 2))
      start = offset * cols
      end = Math.min(items.length, (offset + count) * cols)
      content.style.height = rows * stride - gap + 'px'
      content.style.paddingTop = offset * stride + 'px'
    }
    if (!force && first === start && last === end && restoreScroll === undefined) return
    first = start
    last = end
    const visible = items.slice(start, end)
    const keep = new Set(visible)
    for (const [id, old] of nodes) {
      if (!keep.has(old.item)) {
        unload(old.element)
        old.element.remove()
        nodes.delete(id)
      }
    }
    let cursor = content.firstElementChild
    for (const item of visible) {
      const previous = nodes.get(item.id)
      if (previous) {
        if (cursor !== previous.element) content.insertBefore(previous.element, cursor)
        cursor = previous.element.nextElementSibling
      } else {
        if (cursor) cursor.insertAdjacentHTML('beforebegin', entry(item))
        else content.insertAdjacentHTML('beforeend', entry(item))
        const element = (cursor ? cursor.previousElementSibling : content.lastElementChild) as HTMLElement
        nodes.set(item.id, { item, element })
        load(element)
      }
    }
    if (restoreScroll !== undefined) root.scrollTop = restoreScroll
  }

  function schedule() {
    if (!frame && root.classList.contains('virtual')) {
      frame = requestAnimationFrame(() => {
        frame = 0
        paint()
      })
    }
  }
  root.addEventListener('scroll', schedule, { passive: true })
  new ResizeObserver(schedule).observe(root)

  return (next: Bookmark[], mode: string) => {
    if (!items.length && next.length) root.replaceChildren(content)
    items = next
    const windowed = items.length > 120
    root.className = items.length ? mode + (windowed ? ' virtual' : '') : 'center'
    if (!windowed) {
      content.style.paddingTop = ''
      content.style.height = ''
      geometry = undefined
    }
    if (!items.length) {
      for (const { element } of nodes.values()) unload(element)
      if (nodes.size) {
        content.replaceChildren()
        root.replaceChildren()
      }
      nodes.clear()
    } else paint(true)
  }
}
