import { invoke } from '@tauri-apps/api/core'
import { parseLinks } from './batch'
import type { Preview } from './batch'
import { esc, icon } from './view'
import { folderPicker } from './collections'
import { actions, formNumber, heading } from './desktop'
import type { Desktop, Folders } from './desktop'

const PAGE = 50
const MAX = 8 * 1024 * 1024
export class Imports {
  private text = ''
  private rows: Preview[] = []
  private picked = new Set<number>()
  private page = 0
  private revision = 0
  constructor(
    private ctx: Desktop,
    private folders: Folders,
  ) {}
  reset() {
    this.revision++
    this.text = ''
    this.rows = []
    this.picked.clear()
  }
  open(text = '') {
    this.text = text
    this.ctx.show(`<form class="work-form wide" id="lib-import-form">${heading('批量导入')}
      <p class="work-hint">粘贴多个网址或 Markdown 表格。名称会保留为标题，说明会放进笔记。</p>
      <textarea name="text" autofocus rows="6" spellcheck="false" aria-label="链接文本" placeholder="https://github.com/wqlttt&#10;https://chatgpt.com/&#10;https://www.apple.com/">${esc(text)}</textarea>
      <div class="file-line"><button type="button" class="text" data-action="lib-pick-file">${icon('Upload', 15)}选择文件</button>
        <span>浏览器书签 HTML、TXT、MD · 最多 2,000 条</span></div>
      ${actions('预览链接')}
    </form>`)
    const form = this.ctx.modal.querySelector('form')!
    form
      .querySelector('textarea')!
      .addEventListener('input', () => (this.text = form.querySelector('textarea')!.value))
  }
  pick() {
    const picker = document.createElement('input')
    picker.type = 'file'
    picker.accept = '.txt,.md,.markdown,.htm,.html,.tsv'
    picker.onchange = () => {
      const f = picker.files?.[0]
      if (!f) return
      if (f.size > MAX) return this.ctx.fail('文件请控制在 8 MB 内')
      const form = this.ctx.modal.querySelector('form')!
      void f
        .text()
        .then((text) => {
          if (!form?.isConnected || !this.ctx.modal.open) return
          if (/\.html?$/i.test(f.name)) return this.preview('', text)
          this.open(text)
          return this.preview(text)
        })
        .catch(this.ctx.fail)
    }
    picker.click()
  }
  async preview(text: string, html?: string) {
    const version = ++this.revision
    this.text = text
    if (text.length > MAX) throw '文本过长，请分批粘贴'
    const drafts = html ? [] : parseLinks(text)
    if (!drafts.length && !html) throw '没有找到完整的 http 或 https 链接'
    if (drafts.length > 2000) throw '每次最多导入 2,000 条，请分批处理'
    const rows = await invoke<Preview[]>('preview_links', { drafts, html: html ?? null })
    if (
      version !== this.revision ||
      !this.ctx.modal.open ||
      !this.ctx.modal.querySelector('#lib-import-form')
    )
      return
    this.rows = rows
    this.page = 0
    this.picked = new Set(rows.flatMap((row, i) => (row.issue ? [] : [i])))
    const skip = rows.length - this.picked.size
    const filter = this.ctx.filter()
    this.ctx
      .show(`<form class="work-form wide" id="lib-preview-form">${heading('确认导入', 'lib-import-back')}
      <div class="preview-status"><label class="check-line"><input id="pick-all" type="checkbox">全选</label>
      <span>识别 ${rows.length} 条${skip ? ' · 跳过 ' + skip + ' 条' : ''}</span><strong id="picked-count"></strong></div>
      <div id="preview-rows" class="row-list"></div>
      ${rows.length > PAGE ? `<div class="page-buttons"><button type="button" class="text" data-action="lib-prev">上一页</button><small></small><button type="button" class="text" data-action="lib-next">下一页</button></div>` : ''}
      ${folderPicker(this.folders(), filter.type === 'collection' ? filter.id : null)}
      ${this.ctx.online() ? '<label class="check-line"><input type="checkbox" name="read">保存后联网补全网页信息和封面</label>' : ''}
      <p class="work-hint">保留原有收藏和笔记。批量导入不会自动调用 AI。</p>
      ${actions('确认收藏', 'lib-import-back')}
    </form>`)
    const form = this.ctx.modal.querySelector<HTMLFormElement>('#lib-preview-form')!
    const available = rows.length - skip
    const all = form.querySelector<HTMLInputElement>('#pick-all')!
    const sync = () => {
      all.checked = available > 0 && this.picked.size === available
      all.indeterminate = this.picked.size > 0 && !all.checked
      all.disabled = !available
      form.querySelector('#picked-count')!.textContent = `已选 ${this.picked.size} 条`
      const submit = form.querySelector<HTMLButtonElement>('[type="submit"]')!
      submit.disabled = !this.picked.size
      submit.textContent = `收藏选中项 (${this.picked.size})`
    }
    form.onchange = (e) => {
      const el = e.target as HTMLInputElement
      if (el === all) {
        this.picked.clear()
        if (el.checked)
          rows.forEach((r, i) => {
            if (!r.issue) this.picked.add(i)
          })
        this.list(0)
      } else if (el.dataset.row != null) {
        const i = Number(el.dataset.row)
        if (el.checked) this.picked.add(i)
        else this.picked.delete(i)
      }
      sync()
    }
    this.list(0)
    sync()
  }
  private list(delta: number) {
    this.page += delta
    const first = this.page * PAGE
    const list = this.ctx.modal.querySelector('#preview-rows')!
    list.innerHTML = this.rows
      .slice(first, first + PAGE)
      .map((row, i) => {
        const at = first + i
        return `<label class="import-row ${row.issue ? 'skip' : ''}"><input type="checkbox" data-row="${at}" ${row.issue ? 'disabled' : this.picked.has(at) ? 'checked' : ''}>
      <span><strong class="ellipsis" title="${esc(row.title || row.url)}">${esc(row.title || row.url)}</strong>
      ${row.title ? `<small class="ellipsis" title="${esc(row.url)}">${esc(row.url)}</small>` : ''}
      ${row.note ? `<small class="ellipsis" title="${esc(row.note)}">${esc(row.note)}</small>` : ''}</span>
      <em title="${esc(row.issue || row.category)}">${esc(row.issue || row.category)}</em></label>`
      })
      .join('')
    list.scrollTop = 0
    const controls = this.ctx.modal.querySelector('.page-buttons')
    if (controls) {
      controls.querySelector('small')!.textContent =
        `${this.page + 1} / ${Math.ceil(this.rows.length / PAGE)}`
      controls.querySelectorAll('button')[0].disabled = this.page === 0
      controls.querySelectorAll('button')[1].disabled = first + PAGE >= this.rows.length
    }
  }
  act(action: string) {
    switch (action) {
      case 'lib-import':
        this.open(document.querySelector<HTMLInputElement>('#url')?.value ?? '')
        break
      case 'lib-import-back':
        this.open(this.text)
        break
      case 'lib-pick-file':
        this.pick()
        break
      case 'lib-prev':
        this.list(-1)
        break
      case 'lib-next':
        this.list(1)
        break
      default:
        return false
    }
    return true
  }
  async save(data: FormData) {
    const drafts = this.rows.flatMap(({ url, title, note }, i) =>
      this.picked.has(i) ? [{ url, title, note }] : [],
    )
    if (!drafts.length) throw '请先勾选要保存的链接'
    const folder = formNumber(data, 'folder')
    const ids = await invoke<number[]>('save_batch', {
      drafts,
      folder,
      readPages: data.has('read') && this.ctx.online(),
    })
    if (this.ctx.modal.querySelector('#lib-preview-form')) this.ctx.modal.close()
    await this.ctx.refresh(ids)
    const filter = this.ctx.filter()
    this.ctx.navigate(filter.type === 'collection' && (filter.id || null) === folder ? filter : undefined)
    const skipped = drafts.length - ids.length
    this.ctx.toast(`已收藏 ${ids.length} 条` + (skipped ? `，另有 ${skipped} 条已存在` : ''))
  }
}
