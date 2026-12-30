import { invoke } from '@tauri-apps/api/core'
import { esc, icon, iconButton } from './view'
import { heading, stamp, actions } from './desktop'
import type { Desktop } from './desktop'

type Backup = { name: string; time: number; size: number }
type Backups = { enabled: boolean; files: Backup[]; error?: string }
type Preview = { token: string; created: number; links: number; collections: number }
type Removed = { id: number; title: string; url: string; deleted: number }
const size = (n: number) =>
  n > 1048576 ? (n / 1048576).toFixed(1) + ' MB' : Math.max(1, Math.ceil(n / 1024)) + ' KB'

export class BackupPanel {
  private pending?: Preview
  private removed: Removed[] = []
  private revision = 0
  constructor(private ctx: Desktop) {}
  clear() {
    this.revision++
    this.removed = []
    const token = this.pending?.token
    this.pending = undefined
    if (token) void invoke('apply_backup', { token, mode: 'discard' }).catch(() => {})
  }
  private async open() {
    this.clear()
    const version = this.revision
    const data = await invoke<Backups>('list_backups')
    if (version !== this.revision) return
    this.ctx.show(`<section class="work-form wide">${heading('备份与恢复', 'lib-tools')}
      <p class="work-hint">JSON 备份包含收藏、分类及顺序、收藏集、笔记、封面和 AI 总结。文件为明文，不含 API Key、服务设置和回收站，请妥善保管。</p>
      <div class="transfer-actions">
        <button class="primary" data-action="lib-export">${icon('Download', 16)}导出备份</button>
        <button class="secondary" data-action="lib-restore">${icon('Upload', 16)}导入备份</button>
        <button class="text" data-action="lib-html">导出浏览器书签</button>
      </div>
      <div class="option"><div><strong>自动备份到本机</strong><p>应用运行时，非空收藏库每隔 24 小时备份一次，保留最近 7 份。关闭后保留已有文件。</p></div>
        <button class="switch" role="switch" aria-label="自动备份到本机" aria-checked="${data.enabled}" data-action="lib-daily"><span></span></button></div>
      ${data.error ? `<p class="error">上次备份失败 · ${esc(data.error)}</p>` : ''}
      <h3 class="section-name">本机备份</h3>
      ${
        data.files.length
          ? `<div class="row-list">${data.files
              .map(
                (
                  f,
                ) => `<button class="backup-row" data-action="lib-restore" data-file="${esc(f.name)}">${icon('Archive')}
        ${f.name.startsWith('daily-') ? '自动备份' : '还原前备份'}<small>${stamp(f.time)} · ${size(f.size)}</small>${icon('ChevronRight', 16)}</button>`,
              )
              .join('')}</div>`
          : '<p class="empty-note">暂无本机备份</p>'
      }
    </section>`)
  }
  private async preview(name?: string) {
    const version = ++this.revision
    const doc = await invoke<Preview | null>('preview_backup', { name: name ?? null })
    if (!doc) return
    if (version !== this.revision) {
      await invoke('apply_backup', { token: doc.token, mode: 'discard' })
      return
    }
    this.pending = doc
    this.ctx.show(`<form id="lib-restore-form" class="work-form">
      ${heading('选择恢复方式', 'lib-backups')}
      <p class="work-hint">${stamp(doc.created)} 的备份中有 ${doc.links} 条收藏、${doc.collections} 个收藏集。</p>
      <label class="choice"><input name="mode" type="radio" value="merge" checked><span><strong>合并到当前收藏库</strong><small>追加新链接和新分类，保留本机分类规则和同网址收藏。</small></span></label>
      <label class="choice"><input name="mode" type="radio" value="replace"><span><strong>替换整个收藏库</strong><small>先备份当前收藏库，再用这份备份替换。最近 3 份还原前备份会保留在本机。</small></span></label>
      <label hidden class="check-line danger"><input name="consent" type="checkbox">我确认替换当前的 ${this.ctx.items().length} 条收藏及所有分类和收藏集</label>
      ${actions('合并收藏', 'lib-backups')}
    </form>`)
    const form = this.ctx.modal.querySelector<HTMLFormElement>('#lib-restore-form')!
    form.onchange = () => {
      const replace = new FormData(form).get('mode') === 'replace'
      const ok = form.querySelector<HTMLInputElement>('[name=consent]')!
      ok.required = replace
      ok.closest('label')!.hidden = !replace
      const submit = form.querySelector<HTMLButtonElement>('[type=submit]')!
      submit.textContent = replace ? '备份并替换' : '合并收藏'
      submit.classList.toggle('destructive', replace)
    }
  }
  async apply(data: FormData) {
    const mode = data.get('mode')
    if (mode === 'replace' && !data.has('consent')) throw '请先确认替换范围'
    const token = this.pending?.token
    if (!token) throw '请重新打开备份'
    const n = await invoke<number>('apply_backup', { token, mode })
    this.pending = undefined
    this.ctx.modal.close()
    await this.ctx.reload()
    this.ctx.navigate()
    this.ctx.toast(mode === 'merge' ? `已合并 ${n} 条新收藏` : `已恢复 ${n} 条收藏，可从还原前备份找回原内容`)
  }
  private async trash() {
    const version = ++this.revision
    const rows = await invoke<Removed[]>('trash')
    if (version !== this.revision) return
    this.removed = rows
    this.ctx.show(`<section class="work-form wide">${heading('回收站', 'lib-tools')}
      <p class="work-hint">已删除的内容会一直保留到手动清理。相同网址已经重新收藏时，旧版本会留在这里。</p>
      ${
        rows.length
          ? `<div class="row-list">${rows
              .map(
                (r) => `<div class="trash-row" data-trash="${r.id}">
        <div><strong class="ellipsis">${esc(r.title)}</strong><small class="ellipsis" title="${esc(r.url)}">${stamp(r.deleted)} · ${esc(r.url)}</small></div>
        <button class="text" data-action="lib-recover">恢复</button>${iconButton('lib-purge', 'Trash2', '永久删除', 'danger')}</div>`,
              )
              .join('')}</div>
        <div class="dialog-actions"><button class="text danger" data-action="lib-purge">清空回收站</button><button class="secondary" data-action="lib-recover">${icon('Undo2', 15)}全部恢复 (${rows.length})</button></div>`
          : '<p class="empty-note">回收站是空的</p>'
      }
    </section>`)
  }
  async recover(ids: number[], purge = false, stay = false) {
    const count = await invoke<number>('restore_deleted', { ids, purge })
    if (!purge) await this.ctx.refresh(ids)
    if (stay && this.ctx.modal.open) await this.trash()
    this.ctx.toast(
      purge
        ? `已永久删除 ${count} 条`
        : `已恢复 ${count} 条${count < ids.length ? '，重复项留在回收站中' : ''}`,
    )
  }
  async act(action: string, button: HTMLButtonElement) {
    switch (action) {
      case 'lib-backups':
        return this.open()
      case 'lib-daily':
        await invoke('set_daily', { enabled: button.getAttribute('aria-checked') !== 'true' })
        if (button.isConnected) await this.open()
        break
      case 'lib-export':
      case 'lib-html':
        if (await invoke<boolean>('export_backup', { html: action === 'lib-html' }))
          this.ctx.toast(action === 'lib-html' ? '已导出书签标题与网址' : '备份已保存')
        break
      case 'lib-restore':
        return this.preview(button.dataset.file)
      case 'lib-trash':
        return this.trash()
      case 'lib-purge':
      case 'lib-purge-confirm':
      case 'lib-recover': {
        const id = Number(button.closest<HTMLElement>('[data-trash]')?.dataset.trash)
        const ids = this.removed.filter((r) => !id || r.id === id).map((r) => r.id)
        if (action === 'lib-purge') {
          this.ctx.show(`<section data-trash="${id || ''}">${heading('永久删除这些收藏？')}
          <p class="description">${ids.length} 条收藏及其笔记、总结和封面将从回收站清除，无法撤销。</p>
          <div class="dialog-actions"><button class="secondary" data-action="lib-trash" autofocus>取消</button><button class="primary destructive" data-action="lib-purge-confirm">永久删除</button></div></section>`)
        } else await this.recover(ids, action === 'lib-purge-confirm', true)
        break
      }
    }
  }
}
