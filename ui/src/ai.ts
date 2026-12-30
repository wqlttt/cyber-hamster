import { invoke } from '@tauri-apps/api/core'
import { defaultProvider, disclosure, endpoint, readMode, splitEndpoint } from './model'
import type { AISettings, Profile, Provider } from './model'
import { esc, icon, iconButton } from './view'
import './ai.css'

const vault = navigator.platform.startsWith('Win') ? 'Windows 凭据管理器' : 'macOS 钥匙串'
const close = () => iconButton('close', 'X', '关闭')
function header(title: string, back = false) {
  return `<div class="dialog-title"><div class="ai-heading">${back ? iconButton('ai-list', 'ArrowLeft', '返回服务列表') : icon('Sparkles', 20)}<h2>${title}</h2></div>${close()}</div>`
}

function list(settings: AISettings, online: boolean) {
  const active = settings.profiles.find((p) => p.id === settings.active)
  const rows = settings.profiles
    .map((p) => {
      const current = p.id === settings.active
      return `<div class="provider ${current ? 'current' : ''}" data-profile="${esc(p.id)}">
      <span class="provider-icon">${icon('Server', 18)}</span>
      <div class="provider-desc">
        <div><strong class="ellipsis">${esc(p.name)}</strong>${current ? `<span class="current-chip">${icon('Check', 13)}使用中</span>` : ''}</div>
        <div><span class="ellipsis" title="${esc(p.model)}">${esc(p.model)}</span><span>·</span>${readMode[p.mode]} · ${p.stream ? '流式' : '非流式'}</div>
        <p class="ellipsis" title="${esc(endpoint(p))}">${esc(endpoint(p))}</p>
        ${p.needs_key ? '<small class="key-needed">需要填写 API Key</small>' : p.use_keychain ? `<small class="key-storage">${icon('LockKeyhole', 12)}${vault}</small>` : ''}
      </div>
      <button class="${current ? 'stop-service' : 'secondary'}" data-action="ai-activate">${current ? '停用' : '启用'}</button>
      ${iconButton('ai-probe', 'Activity', '测试连接')}${iconButton('ai-edit', 'Pencil', '编辑服务')}${iconButton('ai-delete', 'Trash2', '删除服务', 'danger')}
    </div>`
    })
    .join('')
  const autoText = !active
    ? '启用一项服务后，即可在收藏详情中生成总结。'
    : active.needs_key
      ? '请先编辑当前服务，重新填写 API Key。'
      : !online
        ? '联网解析已关闭，暂停生成总结。'
        : `确认收藏后使用「${esc(active.name)}」。${disclosure(active)}${settings.automatic && !settings.auto_video ? '视频暂不自动总结，重新开启可包含视频文案。' : '视频只发送作品文案。'}调用可能产生费用。`
  return `<section class="ai-pane">
     ${header('AI 配置')}
     <div class="ai-list-head"><strong>模型服务</strong>
     <button class="primary" data-action="ai-new">${icon('Plus', 16)}添加服务</button></div>
     <div class="provider-list">${rows}</div>
     <div class="option auto-option"><div><strong>收藏后自动总结</strong><p>${autoText}</p></div>
       <button class="switch" type="button" data-action="ai-auto" aria-label="收藏后自动总结" role="switch" aria-checked="${settings.automatic}" ${active && ((online && !active.needs_key) || settings.automatic) ? '' : 'disabled'}><span></span></button>
     </div>
     <div class="option auto-option"><div><strong>收藏后自动整理</strong><p>${settings.organize_needs_consent ? '升级后已暂停，如需继续请重新开启。' : ''}发送分类名称（最多 128 项，自定义分类优先）和网页标题、来源与简介。视频改用文案。保留手动编辑，每条多一次请求，可能计费。</p></div>
       <button class="switch" type="button" data-action="ai-organize-auto" aria-label="收藏后自动整理" role="switch" aria-checked="${!!settings.organize}" ${active && ((online && !active.needs_key) || settings.organize) ? '' : 'disabled'}><span></span></button>
     </div>
     <div class="ai-feedback" role="status"></div>
    <p class="privacy">${icon('LockKeyhole', 15)}默认只在本次运行中保留 Key。可为每项服务单独选择存入${vault}。批量导入不会自动调用 AI。</p>
  </section>`
}

function editor(profile: Profile | undefined, hasProfiles: boolean) {
  const p = profile ?? defaultProvider
  return `<section class="ai-pane">
    ${header(profile ? '编辑服务' : hasProfiles ? '添加服务' : 'AI 配置', hasProfiles)}
    <form id="provider-form" autocomplete="off" data-profile="${profile ? esc(profile.id) : ''}">
      <div class="ai-fields">
        <label>服务名称<input name="name" maxlength="60" value="${esc(p.name)}" placeholder="留空使用域名"></label>
        <label>模型 ID<input required name="model" maxlength="150" value="${esc(p.model)}" spellcheck="false" placeholder="输入完整模型名称"></label>
      </div>
      <div class="ai-fields asymmetric">
        <label>Base URL<input type="url" name="base_url" autofocus value="${esc(p.base_url)}" required placeholder="https://api.example.com" autocomplete="off" maxlength="500" spellcheck="false"></label>
        <label>请求路径<input required name="path" pattern="/.+" title="请填写以 / 开头的路径" value="${esc(p.path)}" maxlength="160" spellcheck="false" placeholder="/v1/messages"></label>
      </div>
      <p class="endpoint-line">${icon('Link2', 14)}<span id="endpoint"></span></p>
      <div class="ai-fields asymmetric">
        <label>API Key<div class="secret-box"><input type="password" name="key" maxlength="4096" autocomplete="off" spellcheck="false" ${profile && !profile.needs_key ? '' : 'required'} placeholder="${profile && !profile.needs_key ? '留空沿用本次运行中的 Key' : '填写 API Key'}">
        ${iconButton('ai-reveal', 'Eye', '显示新输入的密钥')}</div></label>
        <label>认证方式<select name="auth">
          <option value="api_key" ${p.auth === 'api_key' ? 'selected' : ''}>x-api-key</option>
          <option value="bearer" ${p.auth === 'bearer' ? 'selected' : ''}>Bearer Token</option>
        </select></label>
      </div>
      <label class="vault-option">
        <input type="checkbox" name="useKeychain" ${profile?.use_keychain ? 'checked' : ''}>
        <span>将 API Key 保存到${vault}</span>
      </label><small class="vault-hint"></small>
      <fieldset><legend>网页读取方式</legend>
        <div class="ai-fields modes">
        ${(['smart', 'web_fetch', 'text'] as const)
          .map(
            (mode) => `<label>
            <input type="radio" name="mode" value="${mode}" ${p.mode === mode ? 'checked' : ''}>
            <span><strong>${readMode[mode]}</strong></span>
          </label>`,
          )
          .join('')}
        </div>
        <p class="mode-help" id="read-help"></p>
        <label class="fallback-option" ${p.mode !== 'web_fetch' ? 'hidden' : ''}>
          <input type="checkbox" name="fallback" ${p.fallback ? 'checked' : ''}>
          允许应用代读及发送正文重试，可能再次计费
        </label>
      </fieldset>
      <div class="transport">
        <label for="transport">响应方式</label>
        <select id="transport" name="transport">
          <option value="json" ${!p.stream ? 'selected' : ''}>非流式 · JSON</option>
          <option value="sse" ${p.stream ? 'selected' : ''}>流式 · SSE</option>
        </select>
        <span>完整接收后保存总结</span>
      </div>
      <details class="capabilities"><summary>${icon('ChevronRight', 14)}检测接口能力</summary>
        <div class="diagnose-head">
          <p>用 example.com 和随机验证码对比两种响应方式。最多 8 次请求，可能计费。不会发送你的收藏。</p>
          <button type="button" class="secondary" data-action="ai-diagnose">开始检测</button>
        </div>
        <div class="diagnose-results" aria-live="polite"></div>
      </details>
      <details ${p.prompt ? 'open' : ''}><summary>${icon('ChevronRight', 14)}自定义总结偏好</summary>
        <textarea aria-label="总结偏好" name="prompt" maxlength="1500" placeholder="例如，优先概括解决了什么问题，保留关键数据。">${esc(p.prompt)}</textarea>
      </details>
      <p class="privacy">${icon('LockKeyhole', 15)}收藏备份不会包含 API Key。视频只发送作品文案。</p>
      <div class="ai-feedback" role="status"></div>
      <div class="dialog-actions">
        <button type="button" class="secondary" data-action="ai-probe">${icon('Activity', 16)}测试连接</button>
        <button type="button" class="secondary" data-action="${hasProfiles ? 'ai-list' : 'close'}">取消</button>
        <button type="submit" class="primary">${hasProfiles ? '保存配置' : '保存并启用'}</button>
      </div>
    </form>
  </section>`
}

function serviceName(base: string) {
  try {
    return new URL(base).hostname.slice(0, 60)
  } catch {
    return ''
  }
}

function payload(form: HTMLFormElement) {
  const data = new FormData(form)
  const val = (name: string) => String(data.get(name) ?? '').trim()
  const provider: Provider = {
    name: val('name') || serviceName(val('base_url')),
    model: val('model'),
    ...splitEndpoint(val('base_url'), val('path')),
    auth: val('auth') as Provider['auth'],
    mode: val('mode') as Provider['mode'],
    stream: val('transport') === 'sse',
    fallback: val('mode') === 'web_fetch' && data.has('fallback'),
    prompt: val('prompt'),
  }
  return {
    provider,
    id: form.dataset.profile || null,
    key: val('key') || null,
    useKeychain: data.has('useKeychain'),
  }
}

function preview(form: HTMLFormElement, existing?: Profile) {
  const field = (name: string) => (form.elements.namedItem(name) as HTMLInputElement).value
  const url = endpoint({ base_url: field('base_url'), path: field('path') })
  const changed = !!existing && url !== endpoint(existing)
  const hint = form.querySelector<HTMLElement>('#endpoint')!
  hint.textContent = url ? `POST ${url}` : '支持粘贴完整的 Messages 地址，也可单独填写路径。'
  hint.title = url
  const key = form.elements.namedItem('key') as HTMLInputElement
  key.required = !existing || !!existing.needs_key || changed
  if (existing)
    key.placeholder = changed
      ? '请求地址已变更，请重新填写密钥'
      : existing.needs_key
        ? '本次运行需要重新填写 API Key'
        : existing.use_keychain
          ? '留空沿用系统中保存的 Key'
          : '留空沿用本次运行中的 Key'
  const persist = (form.elements.namedItem('useKeychain') as HTMLInputElement).checked
  form.querySelector<HTMLElement>('.vault-hint')!.textContent = persist
    ? '下次打开可继续使用，系统可能要求授权。'
    : existing?.use_keychain
      ? '保存后会移除系统中的 Key，退出应用后需重新填写。'
      : '仅在本次运行中保留，退出应用后需重新填写。'
  const mode = field('mode') as Provider['mode']
  const fallback = form.querySelector<HTMLInputElement>('[name="fallback"]')!.checked
  form.querySelector<HTMLElement>('.fallback-option')!.hidden = mode !== 'web_fetch'
  form.querySelector<HTMLElement>('#read-help')!.textContent =
    disclosure({ mode, fallback }) + (mode === 'smart' ? '最多一次模型请求。' : '')
}

export class AIConfig {
  settings: AISettings = { active: null, automatic: false, profiles: [] }
  private error = ''
  constructor(
    private dialog: HTMLDialogElement,
    private show: (body: string) => void,
    private online: () => boolean,
  ) {}
  get current() {
    const current = this.settings.profiles.find((p) => p.id === this.settings.active)
    return current && !current.needs_key ? current : undefined
  }
  async load() {
    try {
      this.settings = await invoke<AISettings>('ai_settings')
      this.error = ''
    } catch (err) {
      this.error = String(err)
    }
    this.indicator()
  }
  private indicator() {
    const label = document.querySelector<HTMLElement>('#ai-indicator')!
    label.textContent = this.error
      ? '不可用'
      : this.settings.profiles.some((p) => p.id === this.settings.active && p.needs_key)
        ? '需填写 Key'
        : (this.current?.name ?? (this.settings.profiles.length ? '已停用' : '未配置'))
    label.title = label.textContent
    label.classList.toggle('active-name', !!this.current)
  }
  private profile(id?: string) {
    return this.settings.profiles.find((p) => p.id === id)
  }
  open() {
    if (this.error) throw new Error(this.error)
    if (!this.settings.profiles.length) {
      this.edit()
      return
    }
    this.show(list(this.settings, this.online()))
  }
  private edit(profile?: Profile) {
    this.show(editor(profile, !!this.settings.profiles.length))
    const form = this.dialog.querySelector<HTMLFormElement>('#provider-form')!
    const base = form.elements.namedItem('base_url') as HTMLInputElement
    const path = form.elements.namedItem('path') as HTMLInputElement
    base.addEventListener('change', () => {
      const split = splitEndpoint(base.value, path.value)
      base.value = split.base_url
      path.value = split.path
      preview(form, profile)
    })
    form.addEventListener('input', (event) => {
      if (
        event.target instanceof HTMLElement &&
        !['mode', 'fallback', 'transport', 'prompt', 'name'].includes(event.target.getAttribute('name') ?? '')
      )
        form.querySelector('.diagnose-results')!.replaceChildren()
      preview(form, profile)
      const feedback = form.querySelector<HTMLElement>('.ai-feedback')!
      feedback.replaceChildren()
    })
    preview(form, profile)
  }
  private report(message: string, kind = 'ok') {
    const feedback = this.dialog.querySelector<HTMLElement>('.ai-feedback')
    if (feedback) {
      feedback.className = 'ai-feedback ' + kind
      feedback.textContent = message
      feedback.scrollIntoView({ block: 'nearest' })
    }
  }
  private async diagnose(form: HTMLFormElement, data: ReturnType<typeof payload>) {
    const results = form.querySelector<HTMLElement>('.diagnose-results')!
    const checks = ['basic', 'web', 'client'] as const
    const live = () => form.isConnected && this.dialog.open
    results.innerHTML = `<table aria-label="接口检测结果">
      <thead><tr><th>响应方式</th><th>普通消息</th><th>网页读取</th><th>客户端工具</th></tr></thead>
      <tbody>${[false, true].map((stream) => `<tr><th scope="row">${stream ? '流式' : '非流式'}</th>${checks.map((probe) => `<td data-test="${stream}-${probe}">待检测</td>`).join('')}</tr>`).join('')}</tbody>
    </table>`
    results.scrollIntoView({ block: 'nearest' })
    for (const stream of [false, true]) {
      let connected = true
      for (const probe of checks) {
        if (!live()) return
        const cell = results.querySelector<HTMLElement>(`[data-test="${stream}-${probe}"]`)!
        if (!connected) {
          cell.textContent = '已跳过'
          continue
        }
        cell.textContent = '检测中…'
        cell.className = 'working'
        try {
          const result = await invoke<{ passed: boolean; detail: string }>('ai_test', {
            ...data,
            provider: { ...data.provider, stream, prompt: '' },
            probe,
          })
          if (!live()) return
          cell.textContent = result.detail
          cell.className = result.passed ? 'passed' : 'failed'
          if (probe === 'basic') connected = result.passed
        } catch (error) {
          results.querySelectorAll('td').forEach((td) => {
            if (td.textContent === '待检测' || td === cell) {
              td.textContent = '已停止'
              td.className = ''
            }
          })
          throw error
        }
      }
    }
  }
  async act(action: string, button?: HTMLButtonElement) {
    const panel = this.dialog.querySelector<HTMLElement>('.ai-pane')
    const form = this.dialog.querySelector<HTMLFormElement>('#provider-form')
    const id = button?.closest<HTMLElement>('[data-profile]')?.dataset.profile
    const profile = this.profile(id)
    if (!panel || panel.getAttribute('aria-busy') === 'true') return
    switch (action) {
      case 'ai-list':
        this.open()
        return
      case 'ai-edit':
        this.edit(profile)
        return
      case 'ai-new':
        this.edit()
        return
      case 'ai-reveal': {
        const input = form!.elements.namedItem('key') as HTMLInputElement
        const reveal = input.type === 'password'
        input.type = reveal ? 'text' : 'password'
        button!.innerHTML = icon(reveal ? 'EyeOff' : 'Eye')
        button!.title = reveal ? '隐藏密钥' : '显示新输入的密钥'
        button!.setAttribute('aria-label', button!.title)
        return
      }
      case 'ai-delete':
        if (profile) {
          this.show(`<section class="ai-pane" data-profile="${esc(profile.id)}">${header('删除这项服务？')}
          <p class="description">删除「${esc(profile.name)}」${profile.use_keychain ? '及其保存在' + vault + '中的 Key' : '和当前运行中的 Key'}。已保存的总结会保留。</p>
          ${profile.has_keychain && !profile.use_keychain ? `<label class="vault-option"><input type="checkbox" name="deleteLegacy">同时移除旧版本保存在${vault}中的凭据</label>` : ''}
          <div class="ai-feedback" role="status"></div><div class="dialog-actions"><button class="secondary" data-action="ai-list" autofocus>取消</button><button class="primary destructive" data-action="ai-remove">删除服务</button></div></section>`)
        }
        return
    }
    if (form && !form.reportValidity()) return
    const input = form ? payload(form) : null
    if (input && action !== 'ai-save') input.useKeychain = !!this.profile(input.id ?? undefined)?.use_keychain
    const controls = panel.querySelectorAll<
      HTMLInputElement | HTMLButtonElement | HTMLSelectElement | HTMLTextAreaElement
    >('input:enabled,select:enabled,textarea:enabled,button:enabled:not([data-action=close])')
    const testing = action === 'ai-probe'
    panel.setAttribute('aria-busy', 'true')
    controls.forEach((c) => (c.disabled = true))
    const previous = this.settings
    try {
      if (action === 'ai-diagnose' && form && input) {
        panel.querySelector('.ai-feedback')?.replaceChildren()
        await this.diagnose(form, input)
        return
      }
      if (testing) {
        const data =
          input ??
          (profile ? { id, provider: profile, key: null, useKeychain: !!profile.use_keychain } : null)
        if (!data) return
        this.report('正在测试 Messages 接口…', 'waiting')
        const start = performance.now()
        await invoke('ai_test', data)
        if (panel.isConnected)
          this.report(
            `${data.provider.name} 连接成功 · ${Math.round(performance.now() - start)} ms。仅验证基础消息，未测试网页读取。`,
          )
        return
      }
      let call: string, args: Record<string, unknown>
      switch (action) {
        case 'ai-save':
          if (!input) return
          call = 'ai_save'
          args = input
          break
        case 'ai-activate':
          call = 'ai_activate'
          args = { id: previous.active === id ? null : id }
          break
        case 'ai-remove':
          call = 'ai_delete'
          args = {
            id,
            removeKeychain:
              !!profile?.use_keychain ||
              !!panel.querySelector<HTMLInputElement>('[name="deleteLegacy"]')?.checked,
          }
          break
        case 'ai-organize-auto':
          call = 'ai_organize_auto'
          args = { value: !previous.organize }
          break
        case 'ai-auto':
          call = 'ai_automatic'
          args = { value: !previous.automatic }
          break
        default:
          return
      }
      this.settings = await invoke<AISettings>(call, args)
      this.indicator()
      if (!panel.isConnected || !this.dialog.open) return
      this.open()
      if (
        (previous.automatic && !this.settings.automatic && action !== 'ai-auto') ||
        (previous.organize && !this.settings.organize && action !== 'ai-organize-auto')
      ) {
        this.report('已暂停自动处理新收藏。如有需要，请重新开启。')
      } else if (action === 'ai-save') {
        this.report(previous.profiles.length ? '已保存配置。' : '已启用服务，可在收藏详情中生成总结。')
      }
    } catch (err) {
      if (panel.isConnected) this.report(String(err), 'failed')
    } finally {
      controls.forEach((c) => (c.disabled = false))
      panel.removeAttribute('aria-busy')
    }
  }
}
