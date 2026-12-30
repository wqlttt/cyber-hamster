import { invoke } from '@tauri-apps/api/core'
import { actions, heading } from './desktop'
import type { Desktop } from './desktop'
import { categoryOptions, categoryTone, esc, icon } from './view'
import './categories.css'

const fallback = '未分类'
const sidebar = '#nav [data-type=category]'
const row = '#category-list [data-name]'
type Edit =
  | { kind: 'create' | 'delete'; name: string }
  | { kind: 'rename' | 'merge'; name: string; to: string }
type Change = Edit | { kind: 'order'; names: string[] }

export class Categories {
  names: string[] = []
  private busy = false
  private revision = 0

  constructor(private ctx: Desktop) {
    document.addEventListener('contextmenu', (e) => {
      const name = (e.target as Element).closest<HTMLElement>(sidebar)?.dataset.name
      if (!name || this.ctx.modal.open) return
      e.preventDefault()
      if (this.busy) return
      if (name === fallback) this.manage(name)
      else this.edit('rename', name)
    })
    this.registerDrag()
  }

  async load() {
    const revision = ++this.revision
    const names = await invoke<string[]>('categories')
    if (revision === this.revision) this.names = names
  }

  private manage(focus?: string, action = 'lib-cat-edit') {
    const counts = new Map<string, number>()
    for (const item of this.ctx.items()) counts.set(item.category, (counts.get(item.category) ?? 0) + 1)
    const rows = this.names.map((name, i) => {
      const label = esc(name)
      const arrow = (up: boolean, disabled: boolean) => {
        const title = (up ? '上移' : '下移') + '「' + label + '」'
        return `<button class="icon-button" aria-label="${title}" title="${title}" data-action="lib-cat-${up ? 'up' : 'down'}" ${disabled ? 'disabled' : ''}>${icon(up ? 'ChevronUp' : 'ChevronDown')}</button>`
      }
      return `<li data-name="${label}" draggable="true">
        ${icon('GripVertical', 16)}
        <button class="cat-name" data-action="lib-cat-edit" title="${name === fallback ? '保留分类，可调整顺序' : label}" ${name === fallback ? 'disabled' : ''}>
          <span class="folder ${categoryTone(name)}">${icon('Folder', 18)}</span>
          <span class="ellipsis">${label}</span>
          <small>${counts.get(name) || 0}</small>
          ${name === fallback ? icon('LockKeyhole', 15) : icon('Pencil', 15)}
        </button>
        ${arrow(true, !i)}${arrow(false, i === this.names.length - 1)}
      </li>`
    })
    this.ctx.show(`<section class="work-form">${heading('管理分类')}
      <p class="work-hint">在这里或侧栏拖动排序。点分类名可改名、合并或删除。</p>
      <ul id="category-list" aria-label="分类顺序">${rows.join('')}</ul>
      <button class="cat-add" data-action="lib-cat-new">${icon('Plus', 16)}新建分类</button>
    </section>`)
    if (focus) {
      const el = Array.from(this.ctx.modal.querySelectorAll<HTMLElement>(row)).find((r) => r.dataset.name === focus)
      const target =
        el?.querySelector<HTMLElement>(`[data-action="${action}"]:enabled`) ||
        el?.querySelector<HTMLElement>('button:enabled')
      target?.focus({ preventScroll: true })
      el?.scrollIntoView({ block: 'nearest' })
    }
  }

  private edit(kind: Edit['kind'], name = '', manage = false) {
    const back = manage ? 'lib-cat-manage' : undefined
    const n = this.ctx.items().filter((item) => item.category === name).length
    const source = '「' + esc(name) + '」'
    const rename = kind === 'rename'
    let body: string
    if (kind === 'merge' || kind === 'delete') {
      const merge = kind === 'merge'
      const title = merge ? '合并分类' : '删除分类'
      const effect = n
        ? `${source}中的 ${n} 条收藏将移至${merge ? '所选分类' : '「未分类」'}，原分类将移除。`
        : `${source}下暂无收藏。移除后，回收站中使用该分类的收藏将移至${merge ? '所选分类' : '「未分类」'}。`
      body = `${heading(title, 'lib-cat-edit')}
        <p class="work-hint">${effect}${n ? '回收站中的分类也会同步更新。' : ''}所有收藏、笔记和标签都会保留。</p>
        ${merge ? `<label class="field">合并到<select name="to" autofocus required>
          <option value="" disabled selected>选择目标分类</option>
          ${categoryOptions(this.names.filter((other) => other !== name))}
        </select></label>` : ''}
        ${actions(merge ? '确认合并' : '删除分类', 'lib-cat-edit', !merge)}`
    } else {
      body = `${heading(rename ? '编辑分类' : '新建分类', back)}
        <label class="field">分类名称<input name="name" value="${esc(name)}" required maxlength="32" placeholder="例如，科研论文" autocomplete="off" autofocus></label>
        <p class="work-hint">${rename && n ? `改名会同步更新该分类下的 ${n} 条收藏和回收站中的分类。` : ''}AI 整理时会发送分类名称，优先匹配自定义分类。</p>
        ${rename ? `<div class="cat-tools">
          <button type="button" data-action="lib-cat-merge">${icon('Merge', 15)}合并到其他分类</button>
          <button type="button" class="danger" data-action="lib-cat-delete">${icon('Trash2', 15)}删除分类</button>
        </div>` : ''}
        ${actions(rename ? '保存修改' : '创建分类', back)}`
    }
    this.ctx.show(`<form class="work-form" id="lib-cat-form" data-kind="${kind}" data-name="${esc(name)}" ${manage ? 'data-manage' : ''}>${body}</form>`)
    if (rename) this.ctx.modal.querySelector<HTMLInputElement>('input[name=name]')!.select()
  }

  async act(button: HTMLButtonElement) {
    if (this.busy) return
    const name = button.closest<HTMLElement>('[data-name]')?.dataset.name ?? ''
    const manage = !!button.closest('#category-list, [data-manage]')
    const action = button.dataset.action!
    switch (action) {
      case 'lib-cat-manage':
        return this.manage(name)
      case 'lib-cat-new':
        return this.edit('create', '', this.ctx.modal.open)
      case 'lib-cat-edit':
        return this.edit('rename', name, manage)
      case 'lib-cat-delete':
        return this.edit('delete', name, manage)
      case 'lib-cat-merge':
        return this.edit('merge', name, manage)
      case 'lib-cat-up':
      case 'lib-cat-down':
        return this.move(name, this.names.indexOf(name) + (action === 'lib-cat-up' ? -1 : 1), action)
    }
  }

  async submit(form: HTMLFormElement, data: FormData) {
    if (this.busy) return
    const kind = form.dataset.kind as Edit['kind']
    const name = form.dataset.name!
    const value = String(data.get('name') ?? '').trim()
    const op: Edit =
      kind === 'create' ? { kind, name: value }
        : kind === 'delete' ? { kind, name }
          : { kind, name, to: kind === 'rename' ? value : String(data.get('to')) }
    if (kind === 'rename' && value === name) {
      if (form.hasAttribute('data-manage')) this.manage(name)
      else this.ctx.modal.close()
      return
    }
    await this.change(op)
    const to = 'to' in op ? op.to : kind === 'create' ? value : fallback
    if (!form.isConnected || !this.ctx.modal.open) return
    if (form.hasAttribute('data-manage')) this.manage(to)
    else {
      this.ctx.modal.close()
      if (kind === 'create') {
        const el = Array.from(document.querySelectorAll<HTMLElement>(sidebar)).find((r) => r.dataset.name === to)
        el?.scrollIntoView({ block: 'nearest' })
      }
      this.ctx.toast({ create: '已创建分类', rename: '已更新分类', merge: '已合并分类', delete: '已删除分类，收藏已保留' }[kind])
    }
  }

  private async change(op: Change) {
    this.busy = true
    try {
      this.names = await invoke<string[]>('change_category', { op })
      this.revision++
      if (op.kind !== 'create' && op.kind !== 'order') {
        const to = 'to' in op ? op.to : fallback
        this.ctx.retargetCategory(op.name, to)
        const ids = this.ctx.items().filter((item) => item.category === op.name).map((item) => item.id)
        if (ids.length) await this.ctx.refresh(ids)
        // The user may have dismissed the waiting form and started a note.
        // Keep the new draft, but don't offer or resubmit a removed category.
        const field = this.ctx.modal.querySelector<HTMLInputElement>('#edit-form [name=category]')
        if (field?.defaultValue === op.name) {
          if (field.value === op.name) field.value = to
          field.defaultValue = to
        }
      }
      const list = this.ctx.modal.querySelector('#categories')
      if (list) list.innerHTML = categoryOptions(this.names)
      this.ctx.render()
    } finally {
      this.busy = false
    }
  }

  private async move(name: string, index: number, action?: string) {
    const from = this.names.indexOf(name)
    if (this.busy || index === from || from < 0 || index < 0 || index >= this.names.length) return
    const names = this.names.slice()
    names.splice(from, 1)
    names.splice(index, 0, name)
    await this.change({ kind: 'order', names })
    if (this.ctx.modal.open && this.ctx.modal.querySelector('#category-list')) this.manage(name, action)
  }

  private registerDrag() {
    const target = (e: DragEvent) => (e.target as Element).closest<HTMLElement>(sidebar + ', ' + row)
    let source: string | undefined
    let marked: HTMLElement | undefined
    const clear = () => {
      marked?.removeAttribute('data-insert')
      marked = undefined
    }
    document.addEventListener('dragstart', (e) => {
      source = target(e)?.dataset.name
      if (!source || !e.dataTransfer) return
      e.dataTransfer.effectAllowed = 'move'
      e.dataTransfer.setData('text/plain', '调整分类顺序')
    })
    document.addEventListener('dragover', (e) => {
      if (!source) return
      const dest = target(e)
      if (marked !== dest) clear()
      if (!dest || dest.dataset.name === source) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
      const rect = dest.getBoundingClientRect()
      const offset = e.clientY - rect.top - rect.height / 2
      const after = Math.abs(offset) < 2
        ? this.names.indexOf(source) < this.names.indexOf(dest.dataset.name!)
        : offset > 0
      dest.dataset.insert = after ? 'after' : 'before'
      marked = dest
    })
    document.addEventListener('drop', (e) => {
      if (!source) return
      e.preventDefault()
      const dest = target(e)
      if (dest && dest === marked) {
        const index = this.names.indexOf(dest.dataset.name!)
        const next = index + Number(dest.dataset.insert === 'after') - Number(this.names.indexOf(source) < index)
        void this.move(source, next).catch(this.ctx.fail)
      }
      clear()
      source = undefined
    })
    document.addEventListener('dragend', () => {
      source = undefined
      clear()
    })
  }
}
