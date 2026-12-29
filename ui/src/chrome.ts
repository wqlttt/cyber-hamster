import { invoke } from '@tauri-apps/api/core'
import { heading } from './desktop'
import { esc, icon } from './view'
import './chrome.css'

export interface Verification {
  version: string
  time: number
}
interface Status {
  available: boolean
  registered: boolean
  verified: Verification | null
  store: boolean
  package: {
    version: string
    path: string
    state: 'available' | 'installed' | 'outdated' | 'blocked'
  }
}
const intro = `<div class="chrome-intro"><img src="/mark.png" width="52" height="52" alt="">
  <div><strong>赛博仓鼠 · 阅读记录</strong><p>悬停收藏链接，按阅读时长找回论文。</p></div></div>`
const installButton = (store: boolean) => store
  ? `<button class="primary" data-action="chrome-install">前往 Chrome 商店${icon('ArrowUpRight', 16)}</button>`
  : `<button class="primary" data-action="chrome-prepare">准备 Chrome 插件${icon('ArrowUpRight', 16)}</button>`

function instructions(status: Status, updated: boolean) {
  const { state, path, version } = status.package
  if (state === 'outdated') return `<div class="option"><div><strong>本地插件可更新到 v${esc(version)}</strong>
    <p>更新会备份旧目录并开启本机连接。之后请在 Chrome 里重新加载插件。</p></div>
    <button class="primary" data-action="chrome-update">备份并更新</button></div>`
  if (state === 'blocked') return `<p class="description">插件文件有改动或版本更高。仓鼠已保留原目录，请检查以下路径。</p>
    <code class="chrome-path">${esc(path)}</code>`
  if (status.verified && status.registered) return ''
  if (status.store && state === 'available') return `<div class="option"><div><strong>从商店安装</strong>
    <p>同时开启本机连接。请在 Chrome 确认添加扩展程序。</p></div>${installButton(true)}</div>`
  if (state === 'available') return `<div class="option"><div><strong>安装本地插件 v${esc(version)}</strong>
    <p>将开启本机连接。请在 Chrome 开启开发者模式并加载插件。</p></div>${installButton(false)}</div>`
  return `<div class="chrome-guide">
    <strong>${updated ? '插件已更新，请在 Chrome 重新加载' : '在 Chrome 完成安装'}</strong>
    <ol class="description">
      ${updated
        ? '<li>在扩展程序页面找到「赛博仓鼠 · 阅读记录」，点「重新加载」。</li>'
        : '<li>在 chrome://extensions/ 右上角开启「开发者模式」。</li><li>点「加载已解压的扩展程序」，选择下方文件夹。已有插件只需重新加载。</li>'}
      <li>刷新已打开的普通网页，即可看到小仓鼠。</li>
    </ol>
    <code class="chrome-path">${esc(path)}</code>
    <div><button class="secondary" data-action="chrome-extensions">打开扩展程序${icon('ArrowUpRight', 15)}</button>
    <button class="secondary" data-action="chrome-reveal">${icon('FolderOpen', 16)}显示文件夹</button></div>
  </div>`
}

function connection(status: Status) {
  const { registered, verified } = status
  const label = registered ? '断开 Chrome' : '连接 Chrome'
  const detail = !registered ? '已安装插件？开启本机连接后，打开插件即可验证。'
    : verified ? `插件 v${esc(verified.version)} · 上次验证 ${new Date(verified.time * 1000).toLocaleTimeString('zh-CN', { hour12: false })}`
    : '等待插件验证。打开插件，或在「记录设置」中点「重新检测」。'
  return `<div class="option"><div role="status"><strong>${registered && verified ? 'Chrome 已验证' : 'Chrome 本机连接'}</strong>
    <p>${detail}</p></div><button class="secondary" data-action="chrome-toggle" data-browser="chrome" data-connected="${registered}">${label}</button></div>`
}

export class ChromeSetup {
  private status?: Status
  private edge = false
  private updated = false
  private busy = false

  constructor(private modal: HTMLDialogElement, private show: (html: string) => void) {}

  async offer() {
    if (localStorage.getItem('chrome-offered')) return
    const status = await invoke<Status>('chrome_setup').catch(() => null)
    if (!status?.available || status.registered || status.package.state !== 'available') return
    if (this.modal.open || document.querySelector('input:focus, textarea:focus')) return
    localStorage.setItem('chrome-offered', '1')
    this.status = status
    this.show(`<section class="chrome-panel">${heading('把仓鼠带到 Chrome')}${intro}
      <p class="description">${status.store ? '前往商店后，在 Chrome 确认添加扩展程序。' : '插件已随应用附带。准备好后，在 Chrome 开启开发者模式，选择插件文件夹。'}安装时将开启本机连接，方便你把选中的记录导入仓鼠。</p>
      <p class="privacy">${icon('LockKeyhole', 16)}阅读计时默认关闭。稍后也可以在「设置 → 浏览器插件」中安装。</p>
      <div class="dialog-actions"><button class="secondary" autofocus data-action="close">暂时跳过</button>${installButton(status.store)}</div></section>`)
  }

  verified(receipt: Verification) {
    if (this.busy || !this.status?.registered || !this.modal.open || !this.modal.querySelector('.chrome-panel')) return
    this.status.verified = receipt
    if (receipt.version === this.status.package.version) this.updated = false
    this.render()
  }

  private render() {
    const status = this.status!
    const edgeLabel = this.edge ? '断开 Edge' : '连接 Edge'
    this.show(`<section class="settings chrome-panel">${heading('浏览器插件', 'settings')}${intro}
      ${connection(status)}
      ${instructions(status, this.updated)}
      <p class="privacy">${icon('LockKeyhole', 16)}插件通过本机连接查询和编辑收藏。仅在你主动发送时提取正文，预览确认后才会发给 AI。</p>
      <p class="footnote">请保持仓鼠运行。断开后仍可单独计时，已保存的阅读记录会保留。</p>
      <details class="chrome-other"${this.edge ? ' open' : ''}><summary>其他浏览器</summary>
        <div class="option"><strong>Edge</strong><button class="secondary" data-action="chrome-toggle" data-browser="edge" data-connected="${this.edge}">${edgeLabel}</button></div>
      </details></section>`)
  }

  async act(button: HTMLButtonElement) {
    if (this.busy) return
    this.busy = button.disabled = true
    const { action, browser, connected } = button.dataset
    const other = this.modal.querySelector<HTMLDetailsElement>('.chrome-other')?.open
    try {
      if (action === 'browsers' || action === 'chrome-toggle') {
        const result = await invoke<{ edge: boolean }>('browser_connection', browser ? { browser, enabled: connected !== 'true' } : {})
        this.edge = result.edge
        this.status = await invoke<Status>('chrome_setup')
      } else {
        this.status = await invoke<Status>('chrome_setup', { action: action?.slice('chrome-'.length) })
        if (action === 'chrome-update') this.updated = true
        if (action === 'chrome-prepare') this.updated = false
      }
      if (!button.isConnected || !this.modal.open) return
      this.render()
      if (other) this.modal.querySelector<HTMLDetailsElement>('.chrome-other')!.open = true
    } catch (error) {
      // Opening Chrome can fail after the files or host registration succeeded.
      const status = await invoke<Status>('chrome_setup').catch(() => null)
      if (status && button.isConnected && this.modal.open) {
        this.status = status
        this.render()
      }
      throw error
    } finally {
      this.busy = button.disabled = false
    }
  }
}
