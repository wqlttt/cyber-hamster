import { invoke } from '@tauri-apps/api/core'
import { disclosure, healthLabels } from './model'
import type { Bookmark, Profile } from './model'
import { actions, heading } from './desktop'
import type { Desktop } from './desktop'
import { esc, icon, iconButton } from './view'

type Job = 'summary' | 'organize' | 'check'
type Run = {
  type: Job
  ids: number[]
  next: number
  done: number
  failed: Map<number, string>
  results: Map<number, string>
  stop: boolean
  finished: boolean
  profile?: Profile
  local: boolean
}
const names = { summary: 'AI 总结', organize: 'AI 整理', check: '检查链接' }
const suggestions = '发送分类名称（最多 128 项，自定义分类优先）和网页标题、来源与简介。视频改用文案。不会发送笔记，调用可能计费。'
type Suggestion = Pick<Bookmark, 'title' | 'category' | 'tags'>
const selectable = (item: Bookmark, job: Job) =>
  job === 'check' ||
  (item.status !== 'pending' &&
    (!item.video || item.video.caption?.trim()) &&
    (job === 'summary' ? !item.summarizing : !item.organizing && item.custom_fields !== 7))

export class Jobs {
  private active?: Run
  private prepared?: { type: Job; rows: Bookmark[]; profile?: Profile }
  private queue = document.querySelector<HTMLElement>('#queue')!
  constructor(
    private ctx: Desktop,
    private clearSelection: () => void,
  ) {}
  get running() {
    return !!this.active && !this.active.finished
  }
  stop() {
    if (this.running) {
      this.active!.stop = true
      this.paint()
    }
  }
  reset() {
    this.stop()
    this.active = undefined
    this.paint()
  }
  confirm(type: Job, ids: number[], local = false) {
    if (this.running) throw '上一组任务仍在运行，请稍候或停止'
    if (!this.ctx.online()) throw '请先在设置中开启联网解析'
    const profile = this.ctx.profile()
    if (type !== 'check' && !profile) throw '请先在 AI 配置中启用一项服务并填写 Key'
    const wanted = new Set(ids)
    const rows = this.ctx.items().filter((i) => wanted.has(i.id) && selectable(i, type))
    if (!rows.length)
      throw type === 'check' ? '没有可检查的收藏' : '无可处理的收藏，请检查解析状态、文案或手动编辑项'
    this.prepared = { type, rows, profile }
    const skipped = wanted.size - rows.length
    const existing = type === 'summary' ? rows.filter((i) => i.summary && !i.summary_error).length : 0
    const count = rows.length - existing
    const intro =
      type === 'check'
        ? '会访问所选网址，检查网站返回的状态。不会下载视频或删除收藏。'
        : `使用「${esc(profile!.name)}」。` +
          (type === 'summary'
            ? (local ? '本次只发送本机提取的标题和正文。' : disclosure(profile!)) +
              '视频只发送文案。调用可能产生费用。'
            : '直接应用建议的标题、分类和标签，跳过手动编辑过的字段。' + suggestions)
    this.ctx.show(`<form class="work-form" id="lib-job-form">
      ${heading(names[type])}
      <p class="work-hint">${intro}</p>
      <div class="task-total">${icon(type === 'check' ? 'Globe2' : 'Sparkles', 18)}<strong>准备处理 <b>${count}</b> 条收藏</strong>
        ${skipped ? `<small>跳过 ${skipped} 条暂不可处理的收藏</small>` : ''}</div>
      ${existing ? `<label class="check-line"><input name="replace" type="checkbox" ${!count ? 'required' : ''}>重新生成已有的 ${existing} 条总结</label>` : ''}
      ${local ? '<input type="hidden" name="local" value="true">' : ''}
      <p class="work-hint">最多同时处理 2 条，可以随时停止后续任务。</p>
      ${actions('开始' + (type === 'check' ? '检查' : type === 'summary' ? '总结' : '整理'))}
    </form>`)
    const form = this.ctx.modal.querySelector<HTMLFormElement>('#lib-job-form')!
    form.onchange = () =>
      (form.querySelector('b')!.textContent = String(new FormData(form).has('replace') ? rows.length : count))
  }
  start(data: FormData) {
    const pending = this.prepared
    if (!pending || this.running) return
    this.prepared = undefined
    const { type, rows, profile } = pending
    const ids = rows
      .filter((item) => type !== 'summary' || data.has('replace') || !item.summary || item.summary_error)
      .map((i) => i.id)
    if (!ids.length) throw '没有需要处理的收藏'
    this.ctx.modal.close()
    this.clearSelection()
    const batch: Run = {
      type,
      ids,
      profile,
      local: data.has('local'),
      next: 0,
      done: 0,
      failed: new Map(),
      results: new Map(),
      stop: false,
      finished: false,
    }
    this.active = batch
    this.paint()
    void this.run(batch).catch(this.ctx.fail)
  }
  private async run(batch: Run) {
    const { type, ids, profile } = batch
    const worker = async () => {
      while (!batch.stop && batch.next < ids.length) {
        if (!this.ctx.online() || (type !== 'check' && this.ctx.profile() !== profile)) {
          batch.stop = true
          break
        }
        const id = ids[batch.next++]
        try {
          if (type === 'check') {
            const health = await invoke<string>('check_link', { id })
            batch.results.set(id, health)
            if (health === 'unknown') batch.failed.set(id, '暂时无法判断，可稍后重试')
          } else if (type === 'summary')
            await invoke('summarize_link', { id, profileId: profile!.id, wait: true, textOnce: batch.local })
          else await invoke('organize_link', { id, profileId: profile!.id, apply: true })
        } catch (err) {
          const message = String(err)
          batch.failed.set(id, message)
          if (/HTTP (401|403|429)|配置已变更|联网已关闭|请先开启联网|API Key|系统凭据/.test(message))
            batch.stop = true
        }
        batch.done++
        if (this.active !== batch) return
        this.paint()
        try {
          await this.ctx.refresh([id])
        } catch (e) {
          this.ctx.fail(e)
        }
      }
    }
    await Promise.all([worker(), worker()])
    batch.finished = true
    this.paint()
    if (this.active === batch && type !== 'check' && !batch.failed.size && batch.done === ids.length) {
      this.ctx.toast(`${names[type]}完成 · ${ids.length} 条`)
      this.reset()
    }
  }
  private paint() {
    const run = this.active
    this.queue.hidden = !run
    if (!run) {
      this.queue.replaceChildren()
      return
    }
    const { type, ids, done, stop, failed, finished, next } = run
    const status = finished ? (next === ids.length ? '已完成' : '已停止') : stop ? '正在收尾' : '进行中'
    const left = ids.length - next
    this.queue.innerHTML = `<span>${names[type]}${status} · ${done}/${ids.length}</span>
      <progress value="${done}" max="${ids.length}" aria-label="完成进度"></progress>
      ${failed.size ? `<small>${failed.size} 条${type === 'check' ? '待确认' : '失败'}</small>` : ''}
      ${
        finished
          ? `<button class="text" data-action="lib-report">查看结果</button>${left ? '<button class="text" data-action="lib-resume">继续</button>' : ''}${iconButton('lib-hide', 'X', '关闭任务结果')}`
          : `<button class="text" data-action="lib-stop" ${stop ? 'disabled' : ''}>停止</button>`
      }`
  }
  act(action: string) {
    const batch = this.active
    if (!batch) return false
    const { failed, type, ids, next, local } = batch
    switch (action) {
      case 'lib-stop':
        this.stop()
        break
      case 'lib-hide':
        this.reset()
        break
      case 'lib-resume':
        this.confirm(type, ids.slice(next).concat([...failed.keys()]), local)
        break
      case 'lib-retry-jobs':
      case 'lib-retry-local': {
        const useText = action === 'lib-retry-local'
        const retry = useText
          ? this.ctx
              .items()
              .filter((i) => failed.has(i.id) && i.summary_can_retry_text)
              .map((i) => i.id)
          : [...failed.keys()]
        this.confirm(type, retry, local || useText)
        break
      }
      case 'lib-report': {
        const byId = new Map(this.ctx.items().map((i) => [i.id, i]))
        const counts = ['gone', 'restricted', 'unknown', 'ok'] as const
        const result =
          type === 'check'
            ? counts
                .map((key) => {
                  const n = Array.from(batch.results.values()).filter((v) => v === key).length
                  return n
                    ? `<button class="report-count" data-action="lib-health" data-health="${key}">${healthLabels[key]}<b>${n}</b></button>`
                    : ''
                })
                .join('')
            : ''
        const canUseText =
          type === 'summary' &&
          !local &&
          batch.profile?.mode === 'web_fetch' &&
          [...failed.keys()].some((id) => byId.get(id)?.summary_can_retry_text)
        this.ctx.show(`<section class="work-form wide">
          ${heading(names[type] + '结果')}
          <p class="work-hint">完成 ${batch.done} 条，${failed.size} 条${type === 'check' ? '可重试' : '失败'}，${ids.length - next} 条未开始。</p>
          ${result ? `<div class="report-counts">${result}</div><small>点击状态，在收藏库中查看同类链接。</small>` : ''}
          ${
            failed.size
              ? `<div class="row-list">${[...failed].map(([id, error]) => `<div class="failed-row"><strong>${esc(byId.get(id)?.title || '已删除的链接')}</strong><small>${esc(error)}</small></div>`).join('')}</div>
            <div class="dialog-actions">${canUseText ? '<button class="secondary" data-action="lib-retry-local">用本机正文重试</button>' : ''}
            <button class="primary" data-action="lib-retry-jobs">重试失败项</button></div>`
              : ''
          }
        </section>`)
        break
      }
      default:
        return false
    }
    return true
  }
  offer(item: Bookmark) {
    const profile = this.ctx.profile()
    if (!profile || !this.ctx.online()) throw '请先配置 AI 并开启联网解析'
    this.ctx.show(`<section data-id="${item.id}">${heading('AI 整理建议', 'detail')}
      <p class="work-hint">使用「${esc(profile.name)}」生成标题、分类和标签建议。${suggestions}</p>
      <p class="description">你可以逐项选择，确认后才会修改收藏。</p>
      <div class="dialog-actions"><button class="secondary" data-action="detail">取消</button>
      <button class="primary" data-action="lib-request" data-profile="${esc(profile.id)}">${icon('Sparkles', 15)}生成建议</button></div></section>`)
  }
  async request(item: Bookmark, button: HTMLButtonElement) {
    const id = item.id
    button.textContent = '正在生成…'
    try {
      const result = await invoke<Suggestion>('organize_link', {
        id,
        profileId: button.dataset.profile,
        apply: false,
      })
      if (!button.isConnected || !this.ctx.modal.open) return
      const row = (field: keyof Suggestion, label: string, mask: number) => {
        const join = (s: string | string[]) => (Array.isArray(s) ? s.join('，') : s)
        const changed = join(result[field]) !== join(item[field])
        const custom = !!((item.custom_fields ?? 0) & mask)
        return `<label class="suggestion"><span class="check-line"><input type="checkbox" name="${field}" ${!changed ? 'disabled' : !custom ? 'checked' : ''}>${label}${custom ? ' · 已手动编辑' : ''}</span>
          <small>${esc(join(item[field]) || '暂无')}</small>
          <strong>${esc(join(result[field]))}</strong></label>`
      }
      this.ctx
        .show(`<form id="lib-apply-suggestion" class="work-form" data-id="${id}">${heading('选择要采用的建议', 'detail')}
        ${row('title', '标题', 1)}${row('category', '分类', 2)}${row('tags', '标签', 4)}
        ${actions('应用所选建议', 'detail')}
      </form>`)
      const form = this.ctx.modal.querySelector<HTMLFormElement>('#lib-apply-suggestion')!
      const sync = () =>
        (form.querySelector<HTMLButtonElement>('[type=submit]')!.disabled = !new FormData(form).keys().next()
          .value)
      form.onchange = sync
      sync()
      form.onsubmit = (event) => {
        event.preventDefault()
        event.stopPropagation()
        const fields = new FormData(form)
        const value = Object.fromEntries(Object.entries(result).filter(([key]) => fields.has(key)))
        const submit = form.querySelector<HTMLButtonElement>('[type=submit]')!
        if (submit.disabled) return
        submit.disabled = true
        const apply = async () => {
          if (fields.has('category')) {
            const names = await invoke<string[]>('categories')
            if (!names.includes(result.category)) throw '分类已改变，请重新生成建议'
            if (!form.isConnected || !this.ctx.modal.open) return
          }
          await invoke('update', { id, value })
          if (form.isConnected) this.ctx.modal.close()
          await this.ctx.refresh([id])
          this.ctx.toast('已应用整理建议')
        }
        void apply()
          .catch(this.ctx.fail)
          .finally(() => (submit.disabled = false))
      }
    } finally {
      if (button.isConnected) button.textContent = '重新生成'
      await this.ctx.refresh([id])
    }
  }
}
