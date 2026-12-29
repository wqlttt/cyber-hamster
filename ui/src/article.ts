import { invoke } from '@tauri-apps/api/core'
import { heading } from './desktop'
import type { Bookmark, Profile } from './model'
import { esc, icon } from './view'
import './article.css'

interface Cache {
  enabled: boolean
  count: number
  bytes: number
  limit: number
}
export interface Preview {
  id: number
  ticket: string
  text: string
}

function size(bytes: number) {
  if (bytes < 1024) return bytes + ' B'
  if (bytes < 1048576) return Number((bytes / 1024).toFixed(1)) + ' KiB'
  return Number((bytes / 1048576).toFixed(1)) + ' MiB'
}

function cacheView(cache: Cache) {
  const { enabled, count, bytes, limit } = cache
  return `<section class="article-cache">
    ${heading('正文缓存', 'settings')}
    <div class="option"><div><strong>在本机缓存正文</strong>
      <p>保存本机提取的正文，每篇最多 12,000 字符。下次本机总结优先复用，原网页失效时也能使用。</p></div>
      <button class="switch" role="switch" aria-label="在本机缓存正文" aria-checked="${enabled}" data-action="article-cache-${enabled ? 'disable' : 'enable'}"><span></span></button></div>
    <div class="cache-usage">
      <div><strong>${count} 篇网页</strong><span>${size(bytes)} / ${size(limit)}</span></div>
      <progress aria-label="已用缓存" value="${bytes}" max="${limit}"></progress>
      <p class="description">按压缩后正文计算，空间用满时自动清理最久没有使用的正文。关闭缓存会清空已有内容。</p>
      <button class="secondary" data-action="article-cache-clear" ${count ? '' : 'disabled'}>${icon('Trash2',15)}清空正文缓存</button>
    </div>
    <p class="privacy">${icon('LockKeyhole',16)}缓存不包含 Chrome 传来的正文，不随收藏导出或备份。只有生成总结时才会把所用内容发给配置的模型。</p>
  </section>`
}

function chromeCommand(action: object) {
  return invoke<string | null>('chrome_article', { action })
}

export class ArticleReader {
  private waiting?: { ticket: string; item: Bookmark; profile: Profile; timer: number }

  constructor(
    private modal: HTMLDialogElement,
    private show: (html: string) => void,
    private done: (id: number) => Promise<void>,
  ) {}

  cancel() {
    if (!this.waiting) return
    const { ticket, timer } = this.waiting
    this.waiting = undefined
    clearTimeout(timer)
    void chromeCommand({ type: 'cancel', ticket }).catch(() => {})
  }

  preview({ id, ticket, text }: Preview) {
    const pending = this.waiting
    if (!pending || pending.ticket !== ticket || pending.item.id !== id ||
        !this.modal.open || !this.modal.querySelector('.article-wait')) return
    const { item, profile, timer } = pending
    clearTimeout(timer)
    this.waiting = undefined
    this.show(`<section class="article-preview" data-id="${id}">
      ${heading('确认发送的正文', 'detail')}
      <h3 class="ellipsis">${esc(item.title)}</h3>
      <p class="description">来自 Chrome · 可在发送前删去私人内容。退出预览会丢弃这份正文。</p>
      <textarea aria-label="预览并编辑正文" spellcheck="false" autocomplete="off"></textarea>
      <div class="preview-count" role="status"></div>
      <div class="article-target">${icon('ShieldCheck',18)}<div><strong>发送至「${esc(profile.name)}」</strong>
        <p>${esc(profile.model)} · ${esc(new URL(profile.base_url).host)}</p></div></div>
      <p class="description">仅发送上方文字，不另附网址，不写入正文缓存。模型调用可能计费。</p>
      <div class="dialog-actions"><button class="secondary" autofocus data-action="detail">取消</button>
        <button class="primary" data-action="article-confirm" data-profile="${esc(profile.id)}">${icon('Sparkles',16)}确认并总结</button></div></section>`)
    const input = this.modal.querySelector('textarea')!
    input.value = text
    const update = () => {
      const length = Array.from(input.value).length
      this.modal.querySelector('.preview-count')!.textContent = `${length.toLocaleString()} / 12,000 字符`
      this.modal.querySelector<HTMLButtonElement>('[data-action="article-confirm"]')!.disabled = !input.value.trim() || length > 12000
    }
    input.oninput = update
    update()
  }

  private async begin(button: HTMLButtonElement, item: Bookmark, profile: Profile) {
    const setup = await invoke<{registered: boolean}>('chrome_setup')
    if (!button.isConnected || !this.modal.open) return
    const header = `<section class="article-wait" data-id="${item.id}">${heading('从 Chrome 读取', 'detail')}
      <h3 class="ellipsis">${esc(item.title)}</h3><p class="ellipsis description">${esc(item.url)}</p>`
    if (!setup.registered) {
      this.show(`${header}<p class="description">请先连接 Chrome 并加载 0.4.0 或更新版本的「赛博仓鼠 · 阅读记录」。连接后，回到这条收藏重新发起读取。</p>
        <div class="dialog-actions"><button class="secondary" data-action="detail">返回</button>
        <button class="primary" data-action="browsers">安装与连接</button></div></section>`)
      return
    }
    const ticket = await chromeCommand({ type: 'begin', id: item.id })
    if (!ticket) return
    if (!button.isConnected || !this.modal.open) {
      await chromeCommand({ type: 'cancel', ticket })
      return
    }
    this.show(`${header}
      <ol class="article-steps"><li>在 Chrome 切到这篇文章，等正文加载完成。</li>
      <li>重新打开小仓鼠面板，点「发送正文到仓鼠」。</li>
      <li>回到这里预览文字，确认后才发送给「${esc(profile.name)}」。</li></ol>
      <p class="article-pending" role="status">${icon('Clock3',16)}等待 Chrome 发送正文，5 分钟内有效</p>
      <p class="description">需要插件 0.4.0 或更新版本。仅支持网址完全相同的普通网页，跳转后的页面和内置 PDF 阅读器不适用。</p>
      <div class="dialog-actions"><button class="secondary" data-action="detail">取消</button>
      <button class="primary" data-action="article-open">在 Chrome 打开${icon('ArrowUpRight',15)}</button></div></section>`)
    const timer = window.setTimeout(() => {
      if (this.waiting?.ticket !== ticket) return
      this.cancel()
      if (this.modal.open && this.modal.querySelector('.article-wait')) {
        this.show(`${header}<p class="description">等待已超时。如需继续，请重新发起读取。</p>
          <div class="dialog-actions"><button class="secondary" data-action="detail">返回</button>
          <button class="primary" data-action="article-begin">重新发起</button></div></section>`)
      }
    }, 300000)
    this.waiting = { item, profile, timer, ticket }
  }

  async act(button: HTMLButtonElement, item?: Bookmark, profile?: Profile) {
    const action = button.dataset.action!
    button.disabled = true
    try {
      if (action.startsWith('article-cache')) {
        if (action === 'article-cache-clear' || action === 'article-cache-disable') {
          const disable = action.endsWith('disable')
          this.show(`<section>${heading(disable ? '关闭并清空正文缓存？' : '清空正文缓存？', 'article-cache')}
            <p class="description">收藏、封面和已有总结都会保留。原网站失效后，已清除的正文可能无法再次获取。</p>
            <div class="dialog-actions"><button class="secondary" autofocus data-action="article-cache">取消</button>
            <button class="primary destructive" data-action="${action}-confirmed">${disable ? '关闭并清空' : '确认清空'}</button></div></section>`)
          return
        }
        const args = action === 'article-cache-enable' ? { enabled: true }
          : action === 'article-cache-disable-confirmed' ? { enabled: false }
          : action === 'article-cache-clear-confirmed' ? { clear: true } : {}
        const cache = await invoke<Cache>('article_cache', args)
        if (this.modal.open && button.isConnected) this.show(cacheView(cache))
      } else if (item && profile) {
        if (action === 'article-begin') return await this.begin(button, item, profile)
        if (action === 'article-open' && this.waiting) {
          await chromeCommand({ type: 'open', ticket: this.waiting.ticket })
        }
        if (action === 'article-confirm') {
          if (profile.id !== button.dataset.profile) throw new Error('AI 配置已更改，请重新读取。')
          const text = this.modal.querySelector('textarea')!.value
          await invoke('summarize_link', { id: item.id, profileId: profile.id, input: { type: 'chrome', url: item.url, text } })
          if (this.modal.open && button.isConnected) await this.done(item.id)
        }
      }
    } finally {
      button.disabled = false
    }
  }
}
