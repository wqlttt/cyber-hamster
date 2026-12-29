import { invoke } from '@tauri-apps/api/core'
import { heading } from './desktop'
import { esc, icon } from './view'

type Info = { version: string; supported: boolean; reason: string | null }
type Release = { version: string; notes: string }
export type UpdateProgress = { downloaded: number; total: number | null; installing: boolean }

const day = 24 * 60 * 60 * 1000
const size = (bytes: number) =>
  bytes < 1048576 ? Math.round(bytes / 1024) + ' KB' : (bytes / 1048576).toFixed(1) + ' MB'

export class Updates {
  private info?: Info
  private available?: Release | null
  private automatic = localStorage.getItem('autoCheckUpdates') !== 'false'
  private request?: { automatic: boolean }
  private status = ''
  installing = false

  constructor(
    private modal: HTMLDialogElement,
    private show: (body: string) => void,
    private online: () => boolean,
    private jobsRunning: () => boolean,
  ) {}

  start() {
    void this.check(true)
    window.setInterval(() => void this.check(true), day)
  }

  private get enabled() {
    return this.automatic && this.online()
  }

  preferencesChanged() {
    // A native check may finish after automatic checks have been disabled.
    if (this.info && !this.enabled && this.request?.automatic) this.request = undefined
    this.paint()
    if (this.enabled) void this.check(true)
  }

  // Only touch the settings controls that still exist. Never open a dialog
  // from a background check or replace an edit form while its reply is pending.
  paint() {
    const { info, available, request } = this
    document.getElementById('update-indicator')!.textContent = available ? '有新版本' : ''
    const panel = this.modal.querySelector('#update-settings')
    if (!panel) return
    const unsupported = info?.supported === false
    let message = this.status
    if (unsupported) message = info.reason || '此版本不支持应用内更新。'
    else if (request) message = info ? '正在检查…' : '正在读取版本…'
    else if (available) message = '发现新版本 v' + available.version
    panel.querySelector('#update-status')!.textContent =
      [info && '当前版本 v' + info.version, message].filter(Boolean).join(' · ')
    const button = panel.querySelector('button')!
    button.disabled = !!request || unsupported
    button.textContent = available && !request ? '查看更新' : '检查更新'
    panel.querySelector<HTMLElement>('.update-auto')!.hidden = unsupported
    panel.querySelector('.switch')!.setAttribute('aria-checked', String(this.automatic))
    panel.querySelector('#update-hint')!.textContent = this.online()
      ? '启动时及每 24 小时向 GitHub 检查一次。确认后才下载。'
      : '已关闭联网解析，自动检查暂停。仍可手动联网检查。'
  }

  private async check(automatic: boolean) {
    if (this.request || this.installing || this.modal.querySelector('#update-preview')) return
    if (this.info && (!this.info.supported || (automatic && !this.enabled))) return
    const request = (this.request = { automatic })
    // Another check also invalidates the native pending installer.
    this.available = null
    this.status = ''
    this.paint()
    try {
      if (!this.info) {
        this.info = await invoke<Info>('update_info')
        if (!this.info.supported || (automatic && !this.enabled)) return
        this.paint()
      }
      const release = await invoke<Release | null>('check_update')
      if (this.request !== request) return
      this.available = release
      this.status = release ? '' : '已是最新版本'
    } catch (error) {
      if (this.request !== request) return
      this.status = '检查失败。' + String(error)
    } finally {
      if (this.request === request) {
        this.request = undefined
        this.paint()
      }
    }
  }

  act(button: HTMLButtonElement) {
    if (this.installing || !button.isConnected || !this.modal.open) return
    switch (button.dataset.action) {
      case 'update-auto':
        localStorage.setItem('autoCheckUpdates', String(!this.automatic))
        this.automatic = !this.automatic
        this.preferencesChanged()
        break
      case 'update-check': {
        if (this.request) return
        const release = this.available
        if (!release) return this.check(false)
        this.show(`<section id="update-preview">${heading('发现新版本', 'settings')}
          <div class="update-version"><img src="/mark.png" alt="" width="42" height="42">
            <div><strong>赛博仓鼠 v${esc(release.version)}</strong><p>当前版本 v${esc(this.info!.version)}</p></div></div>
          <p class="description update-notes">${esc(release.notes.trim() || '此版本未提供更新说明。')}</p>
          <p class="work-hint">确认后将下载并校验更新包，安装完成后自动重启。请先保存未完成的编辑。</p>
          <div class="dialog-actions"><button class="secondary" data-action="close" autofocus>稍后</button>
            <button class="primary" data-action="update-install" data-version="${esc(release.version)}">${icon('Download', 16)}更新并重启</button></div></section>`)
        break
      }
      case 'update-install':
        if (this.available && button.dataset.version === this.available.version) return this.install(this.available)
    }
  }

  private async install(release: Release) {
    if (document.querySelector<HTMLInputElement>('.welcome #url')?.value.trim())
      throw '还有未收藏的链接，请先收藏或清空输入框。'
    if (this.jobsRunning()) throw '批量任务仍在运行，请等任务结束或停止后再更新。'
    this.show(`<section id="update-progress">
      <div class="dialog-title"><h2>正在更新至 v${esc(release.version)}</h2></div>
      <p role="status">准备下载…</p><progress aria-label="更新进度"></progress>
      <p class="work-hint">安装完成后会自动重启，请勿退出赛博仓鼠。</p></section>`)
    this.installing = true
    try {
      await invoke('install_update', { version: release.version })
      const status = this.modal.querySelector('#update-progress [role="status"]')
      if (status) status.textContent = '安装完成，正在重启…'
    } catch (error) {
      this.installing = false
      this.available = null
      this.paint()
      this.show(`<section>${heading('更新未完成')}
        <p class="description" role="alert">${esc(String(error))}</p>
        <div class="dialog-actions"><button class="secondary" data-action="close" autofocus>稍后</button>
          <button class="primary" data-action="settings">返回设置</button></div></section>`)
    }
  }

  progress({ downloaded, total, installing }: UpdateProgress) {
    const panel = this.modal.querySelector('#update-progress')
    if (!panel || !this.installing) return
    const bar = panel.querySelector('progress')!
    let label = '正在下载 · ' + size(downloaded)
    if (total && !installing) {
      bar.max = total
      bar.value = downloaded
      label += ' / ' + size(total) + ' · ' + Math.floor(bar.position * 100) + '%'
    } else {
      bar.removeAttribute('value')
      if (installing) label = '正在校验并安装…'
    }
    panel.querySelector('[role="status"]')!.textContent = label
  }
}
