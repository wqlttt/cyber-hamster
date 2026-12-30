import { invoke } from '@tauri-apps/api/core'
import { duplicateGroups, healthLabels } from './model'
import type { Bookmark, Collection, Filter } from './model'
import { icon, iconButton, esc, categoryOptions } from './view'
import { actions, heading, tool, formNumber } from './desktop'
import type { Desktop } from './desktop'
import { collectionNav, folderForm, folderPicker, options, subtree, tree } from './collections'
import { Categories } from './categories'
import { BackupPanel } from './backups'
import { Imports } from './imports'
import { Jobs } from './jobs'
import './workspace.css'

export class Workspace {
  folders: Collection[] = []
  categories: Categories
  imports: Imports
  jobs: Jobs
  backups: BackupPanel
  selecting = false
  private selected = new Set<number>()
  private closed = new Set<number>()
  private visible: Bookmark[] = []
  private nav?: HTMLElement
  private editing: number[] = []
  private drag?: { folder?: number; ids?: number[] }
  private undo: number[] = []
  private selection = document.querySelector<HTMLElement>('#selection')!

  constructor(private ctx: Desktop) {
    this.categories = new Categories(ctx)
    this.imports = new Imports(ctx, () => this.folders)
    this.backups = new BackupPanel(ctx)
    this.jobs = new Jobs(ctx, () => this.endSelection())
    this.registerDrag()
  }
  async load() {
    const [folders] = await Promise.all([invoke<Collection[]>('collections'), this.categories.load()])
    this.folders = folders
    this.nav = undefined
  }
  closedModal() {
    this.imports.reset()
    this.backups.clear()
    this.editing = []
  }
  picker() {
    const filter = this.ctx.filter()
    return folderPicker(this.folders, filter.type === 'collection' ? filter.id : undefined)
  }
  folderName(id?: number | null) {
    return id ? tree(this.folders).find((f) => f.id === id)?.path : undefined
  }
  private folderFilter(id: number): Filter | undefined {
    const name = id ? this.folders.find((f) => f.id === id)?.name : '未分组'
    if (name) return { type: 'collection', name, id, ids: subtree(this.folders, id) }
  }
  private async afterFolderChange() {
    await this.load()
    const filter = this.ctx.filter()
    if (filter.type === 'collection') this.ctx.navigate(this.folderFilter(filter.id!))
    else this.ctx.render()
  }
  private renderNav() {
    this.nav = document.querySelector<HTMLElement>('#collections')!
    this.nav.innerHTML = collectionNav(this.folders, this.ctx.items(), this.ctx.filter(), this.closed)
  }
  render(visible: Bookmark[]) {
    this.visible = visible
    if (!this.nav?.isConnected) this.renderNav()
    if (this.selected.size) {
      const ids = new Set(visible.map((row) => row.id))
      for (const id of this.selected) if (!ids.has(id)) this.selected.delete(id)
    }
    if (!this.ctx.items().length) this.selecting = false
    this.sync()
  }
  card(el: Element) {
    if (!(el instanceof HTMLElement) || !el.matches('article')) return
    const id = Number(el.dataset.id)
    const selected = this.selected.has(id)
    const compare = this.ctx.filter().type === 'duplicates'
    const label = el.querySelector('.compare-label')
    if (compare && !label) {
      const row = this.visible.find((i) => i.id === id)
      if (row) {
        const link = document.createElement('span')
        link.className = 'compare-label ellipsis'
        link.textContent = link.title = row.url
        el.querySelector('.info')!.append(link)
        el.querySelector<HTMLElement>('.hit')!.title = row.url
      }
    } else if (!compare) label?.remove()
    el.classList.toggle('picked', selected)
    const hit = el.querySelector<HTMLElement>('.hit')!
    const title = el.querySelector('h2')?.textContent ?? ''
    hit.setAttribute('aria-label', (this.selecting ? '选择 ' : '查看 ') + title)
    if (this.selecting) {
      hit.setAttribute('aria-pressed', String(selected))
      hit.title = selected ? '取消选择' : '选择收藏'
    } else {
      hit.removeAttribute('aria-pressed')
      hit.title = el.querySelector<HTMLElement>('.compare-label')?.title || '查看详情'
    }
    el.querySelectorAll<HTMLButtonElement>('.actions button,.tag').forEach(
      (b) => (b.tabIndex = this.selecting ? -1 : 0),
    )
  }
  private sync() {
    const n = this.selected.size
    this.selection.hidden = !this.selecting
    document.querySelector<HTMLElement>('.tools')!.hidden = this.selecting || !this.ctx.items().length
    document.querySelector<HTMLElement>('#total')!.hidden = this.selecting
    const root = document.querySelector('#results')!
    root.classList.toggle('selecting', this.selecting)
    root.classList.toggle('comparing', this.ctx.filter().type === 'duplicates')
    if (this.selecting) {
      const disabled = n ? '' : 'disabled'
      const all = n && n === this.visible.length
      this.selection.innerHTML = `<button data-action="lib-all" aria-pressed="${!!all}" ${this.visible.length ? '' : 'disabled'}>${icon('CheckSquare', 16)}${all ? '全不选' : '全选'}</button>
      <span>已选 ${n}</span>
      <button data-action="lib-move" ${disabled}>${icon('FolderOpen', 16)}移动</button>
      <button data-action="lib-category" ${disabled}>分类</button>
      <button data-action="lib-tags" ${disabled}>标签</button>
      <button data-action="lib-more" ${disabled}>更多${icon('ChevronDown', 14)}</button>
      <button data-action="lib-delete" aria-label="删除所选" title="删除所选" class="danger" ${disabled}>${icon('Trash2', 16)}</button>
      ${iconButton('lib-end', 'X', '退出多选')}`
    }
    root.querySelectorAll('article').forEach((el) => this.card(el))
  }
  endSelection() {
    this.selecting = false
    this.selected.clear()
    this.sync()
  }
  toggle(id: number) {
    this.selecting = true
    if (!this.selected.delete(id)) this.selected.add(id)
    this.sync()
  }
  all(force = false) {
    this.selecting = true
    this.selected =
      !force && this.visible.length === this.selected.size
        ? new Set()
        : new Set(this.visible.map((i) => i.id))
    this.sync()
  }
  deleted(ids: number[]) {
    this.undo = ids
    this.ctx.toast(`已移入回收站 · ${ids.length} 条`, false, ids)
  }
  private async edit(ids: number[], operation: Record<string, unknown>) {
    await invoke('batch_edit', { ids, operation })
    this.ctx.modal.close()
    this.endSelection()
    await this.ctx.refresh(ids)
    if (operation.kind === 'delete') this.deleted(ids)
    else this.ctx.toast(`已更新 ${ids.length} 条收藏`)
  }
  private batchForm(mode: string, ids: number[], item?: Bookmark) {
    this.editing = ids
    const n = ids.length
    if (!n) throw '请先选择收藏'
    const category = mode === 'category'
    const tags = mode === 'tags'
    const move = mode === 'move'
    const title = category ? '调整分类' : tags ? '编辑标签' : move ? '移动到收藏集' : '移入回收站？'
    const fields = category
      ? `<label class="field">分类名称<input name="name" list="categories" maxlength="32" autofocus required placeholder="选择或输入新分类"></label>
      <datalist id="categories">${categoryOptions(this.categories.names)}</datalist>`
      : tags
        ? `<label class="field">操作<select name="mode"><option value="add">添加标签</option><option value="remove">移除指定标签</option><option value="replace">替换全部标签</option></select></label>
      <label class="field">标签<input name="tags" required autofocus placeholder="用逗号分隔多个标签"></label>`
        : move
          ? `<label class="field">收藏集<select name="folder">${options(this.folders, item?.collection_id)}</select></label>
        <button type="button" class="text" data-action="lib-new-move">${icon('Plus', 15)}新建收藏集并移入</button>`
          : ''
    this.ctx.show(`<form class="work-form" id="lib-batch-form" data-kind="${mode}">
      ${heading(title)}<p class="work-hint">${fields ? `将修改 ${n} 条收藏。` : `${n} 条收藏及其笔记、封面和总结将移入回收站，可以恢复。`}</p>
      ${fields}${actions(!fields ? '移入回收站' : move ? '移动' : '应用修改', 'close', !fields)}</form>`)
  }
  private tools() {
    const items = this.ctx.items()
    const duplicates = duplicateGroups(items).length
    const failed = items.filter((i) => i.summary_error || i.organize_error).length
    this.ctx.show(`<section class="work-form">${heading('整理与数据管理')}
      ${tool('import', 'Files', '批量导入', '粘贴文本、Markdown 表格或浏览器书签')}
      ${items.length ? tool('duplicates', 'Copy', '查看疑似重复', '忽略常见跟踪参数，逐条核对', duplicates) : ''}
      ${items.length ? tool('review', 'Link2Off', '检查链接', '查看访问状态，找出疑似失效的链接', items.filter((i) => i.health === 'gone').length) : ''}
      ${failed ? tool('failed', 'Sparkles', 'AI 失败项', '查看并重试总结或整理', failed) : ''}
      <div class="tool-divider"></div>
      ${tool('trash', 'Trash2', '回收站', '恢复误删的收藏，或彻底清除')}
      ${tool('backups', 'Archive', '备份与恢复', '导出收藏、自动备份和还原')}
    </section>`)
  }
  private more() {
    const ids = this.selected
    const allStar = this.ctx
      .items()
      .filter((i) => ids.has(i.id))
      .every((i) => i.starred)
    this.ctx.show(`<section class="work-form">${heading(`批量操作 · ${ids.size} 条`)}
      ${tool(allStar ? 'unstar' : 'star', 'Star', allStar ? '取消星标' : '添加星标', '更新所选收藏的星标状态')}
      ${
        !this.ctx.online()
          ? tool('settings', 'Globe2', '联网解析已关闭', '在设置中开启后，可批量处理 AI 任务和检查链接')
          : (this.ctx.profile()
              ? tool('summary', 'Sparkles', '批量总结', '保留已有总结，失败后支持单独重试') +
                tool('organize', 'ListChecks', 'AI 整理', '优化标题、分类和标签，保留手动编辑')
              : tool('configure-ai', 'Sparkles', '配置 AI 服务', '启用服务后可批量总结和整理')) +
            tool('check', 'Globe2', '检查链接', '仅检查所选网址的访问状态')
      }
    </section>`)
  }
  private review() {
    const items = this.ctx.items()
    const keys = ['gone', 'restricted', 'unknown', 'ok', 'unchecked'] as const
    this.ctx.show(`<section class="work-form">${heading('检查链接', 'lib-tools')}
      <p class="work-hint">只有网站明确返回 404 或 410 才会标为疑似失效。需要登录、限流和网络错误会单独列出。</p>
      <div class="report-counts">${keys
        .map((k) => {
          const count = items.filter((i) => (i.health ?? 'unchecked') === k).length
          return `<button class="report-count" data-action="lib-health" data-health="${k}" ${count ? '' : 'disabled'}>${healthLabels[k]}<b>${count}</b></button>`
        })
        .join('')}</div>
      <div class="dialog-actions"><button class="secondary" data-action="lib-check-unknown" ${items.some((i) => !i.health) ? '' : 'disabled'}>只检查未查项</button>
      <button class="primary" data-action="lib-check-all">检查全部 (${items.length})</button></div></section>`)
  }
  private failures() {
    const items = this.ctx.items()
    this.ctx.show(`<section class="work-form">${heading('AI 失败项', 'lib-tools')}
    ${tool('view-failed', 'ListChecks', '查看失败的收藏', '打开详情可查看原因')}
    ${items.some((i) => i.summary_error) ? tool('retry-summary', 'RefreshCw', '重试总结', '仅处理总结失败的收藏', items.filter((i) => i.summary_error).length) : ''}
    ${items.some((i) => i.organize_error) ? tool('retry-organize', 'RefreshCw', '重试整理', '仅处理整理失败的收藏', items.filter((i) => i.organize_error).length) : ''}
    </section>`)
  }
  async submit(form: HTMLFormElement) {
    if (form.getAttribute('aria-busy') === 'true') return
    form.setAttribute('aria-busy', 'true')
    const data = new FormData(form)
    const confirm = form.querySelector<HTMLButtonElement>('[type=submit],button.primary')!
    if (confirm) confirm.disabled = true
    try {
      switch (form.id) {
        case 'lib-cat-form':
          return await this.categories.submit(form, data)
        case 'lib-job-form':
          return this.jobs.start(data)
        case 'lib-import-form':
          return await this.imports.preview(String(data.get('text')))
        case 'lib-preview-form':
          return await this.imports.save(data)
        case 'lib-restore-form':
          return await this.backups.apply(data)
        case 'lib-folder-form': {
          const id = Number(form.dataset.folder) || null
          const parent = formNumber(data, 'parent')
          const folder = await invoke<number>('set_collection', { id, name: data.get('name'), parent })
          if (parent) this.closed.delete(parent)
          const moving = form.hasAttribute('data-move') ? [...this.editing] : []
          this.ctx.modal.close()
          await this.afterFolderChange()
          if (moving.length) await this.edit(moving, { kind: 'collection', id: folder })
          else this.ctx.toast(id ? '已更新收藏集' : '已创建收藏集')
          return
        }
        case 'lib-batch-form': {
          const kind = form.dataset.kind
          if (kind === 'tags') {
            const tags = String(data.get('tags'))
              .split(/[,，、]/u)
              .map((t) => t.trim().replace(/^#+/u, ''))
              .filter(Boolean)
            if (!tags.length) throw '请填写至少一个标签'
            return await this.edit(this.editing, { kind, mode: data.get('mode'), tags })
          }
          return await this.edit(
            this.editing,
            kind === 'move'
              ? { kind: 'collection', id: formNumber(data, 'folder') }
              : kind === 'category'
                ? { kind, name: data.get('name') }
                : { kind: 'delete' },
          )
        }
      }
    } finally {
      form.removeAttribute('aria-busy')
      if (confirm) confirm.disabled = false
    }
  }
  async act(button: HTMLButtonElement, item?: Bookmark) {
    const action = button.dataset.action!
    if (button.disabled) return
    button.disabled = true
    try {
      if (action.startsWith('lib-cat-')) return await this.categories.act(button)
      if (this.imports.act(action) || this.jobs.act(action)) return
      const ids = item ? [item.id] : [...this.selected]
      const folder = Number(button.closest<HTMLElement>('[data-folder]')?.dataset.folder)
      const items = this.ctx.items()
      const filter = this.ctx.filter()
      switch (action) {
        case 'lib-tools':
          return this.tools()
        case 'lib-folder':
          return this.ctx.navigate(this.folderFilter(folder))
        case 'lib-expand':
          if (!this.closed.delete(folder)) this.closed.add(folder)
          this.renderNav()
          return
        case 'lib-new':
        case 'lib-new-move':
        case 'lib-rename':
          this.ctx.show(
            folderForm(
              this.folders,
              action === 'lib-rename' ? this.folders.find((f) => f.id === folder) : undefined,
              filter.type === 'collection' ? filter.id : undefined,
            ),
          )
          if (action === 'lib-new-move') this.ctx.modal.querySelector('form')!.setAttribute('data-move', '')
          return
        case 'lib-drop':
          if (this.folders.some((c) => c.parent === folder)) throw '请先移走下面的子收藏集'
          this.ctx.show(`<section data-folder="${folder}">${heading('删除收藏集？')}
          <p class="description">删除「${esc(this.folderName(folder) ?? '')}」后，其中的链接将回到未分组，笔记和分类都会保留。</p>
          <div class="dialog-actions"><button class="secondary" data-action="close" autofocus>取消</button><button class="primary destructive" data-action="lib-drop-confirm">删除收藏集</button></div></section>`)
          return
        case 'lib-drop-confirm': {
          const affected = items.filter((i) => i.collection_id === folder).map((i) => i.id)
          await invoke('drop_collection', { id: folder })
          this.ctx.modal.close()
          await this.afterFolderChange()
          await this.ctx.refresh(affected)
          this.ctx.toast('已删除收藏集，链接已保留')
          return
        }
        case 'lib-select':
          this.selecting = true
          this.sync()
          return
        case 'lib-end':
          return this.endSelection()
        case 'lib-all':
          return this.all()
        case 'lib-more':
          return this.more()
        case 'lib-category':
        case 'lib-tags':
        case 'lib-move':
        case 'lib-delete':
          return this.batchForm(action.slice(4), ids, item)
        case 'lib-star':
        case 'lib-unstar':
          return await this.edit(ids, { kind: 'star', value: action === 'lib-star' })
        case 'lib-undo':
          return await this.backups.recover(this.undo)
        case 'lib-duplicates': {
          const groups = duplicateGroups(items)
          if (!groups.length) {
            this.ctx.toast('未发现疑似重复链接')
            return
          }
          this.ctx.navigate({
            type: 'duplicates',
            name: '疑似重复',
            ids: new Set(groups.flat().map((i) => i.id)),
          })
          this.ctx.toast('同组链接已排在一起，请核对地址后再选择删除')
          return
        }
        case 'lib-review':
          return this.review()
        case 'lib-health':
          return this.ctx.navigate({
            type: 'health',
            name: healthLabels[button.dataset.health as keyof typeof healthLabels],
          })
        case 'lib-check-all':
        case 'lib-check-unknown':
          return this.jobs.confirm(
            'check',
            items.filter((i) => action === 'lib-check-all' || !i.health).map((i) => i.id),
          )
        case 'lib-failed':
          return this.failures()
        case 'lib-view-failed':
          return this.ctx.navigate({ type: 'failed', name: 'AI 失败项' })
        case 'lib-retry-summary':
        case 'lib-retry-organize': {
          const summary = action === 'lib-retry-summary'
          return this.jobs.confirm(
            summary ? 'summary' : 'organize',
            items.filter((i) => (summary ? i.summary_error : i.organize_error)).map((i) => i.id),
          )
        }
        case 'lib-summary':
        case 'lib-organize':
        case 'lib-check':
          return this.jobs.confirm(action.slice(4) as 'summary' | 'organize' | 'check', ids)
        case 'lib-suggest':
          if (item) this.jobs.offer(item)
          return
        case 'lib-request':
          if (item) await this.jobs.request(item, button)
          return
        default:
          return await this.backups.act(action, button)
      }
    } finally {
      button.disabled = false
    }
  }
  private registerDrag() {
    const target = (e: DragEvent) =>
      (e.target as Element).closest<HTMLElement>('#collections [data-folder],#nav [data-type=category]')
    const clear = () => document.querySelector('.drop-target')?.classList.remove('drop-target')
    document.addEventListener('dragstart', (e) => {
      if (this.ctx.modal.open || !e.dataTransfer) return
      const el = (e.target as Element).closest<HTMLElement>('[draggable=true]')
      if (!el) return
      const id = Number(el.dataset.id)
      const folder = Number(el.closest<HTMLElement>('[data-folder]')?.dataset.folder)
      if (!id && !folder) return
      this.drag = id ? { ids: this.selected.has(id) ? [...this.selected] : [id] } : { folder }
      e.dataTransfer.effectAllowed = 'move'
      e.dataTransfer.setData('text/plain', folder ? '移动收藏集' : '移动收藏')
    })
    document.addEventListener('dragover', (e) => {
      if (!this.drag) return
      const dest = target(e)
      if (
        !dest ||
        (this.drag.folder && (dest.dataset.type || Number(dest.dataset.folder) === this.drag.folder))
      ) {
        clear()
        return
      }
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
      if (!dest.classList.contains('drop-target')) {
        clear()
        dest.classList.add('drop-target')
      }
    })
    document.addEventListener('drop', (e) => {
      const drag = this.drag
      this.drag = undefined
      clear()
      if (!drag) return
      e.preventDefault()
      const dest = target(e)
      if (!dest) return
      const parent = Number(dest.dataset.folder) || null
      if (drag.folder) {
        const f = this.folders.find((c) => c.id === drag.folder)
        if (!f || dest.dataset.type || f.id === parent || f.parent === parent) return
        if (parent) this.closed.delete(parent)
        void invoke('set_collection', { id: f.id, name: f.name, parent })
          .then(() => this.afterFolderChange())
          .catch(this.ctx.fail)
      } else if (drag.ids)
        void this.edit(
          drag.ids,
          dest.dataset.type
            ? { kind: 'category', name: dest.dataset.name }
            : { kind: 'collection', id: parent },
        ).catch(this.ctx.fail)
    })
    document.addEventListener('dragend', () => {
      this.drag = undefined
      clear()
    })
  }
}
