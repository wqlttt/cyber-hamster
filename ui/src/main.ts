import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { resultsView } from './results'
import { changedEdits, duplicateGroups, linkInput, samples, scopes, visibleItems } from './model'
import type { Added, Bookmark, Filter, Metadata, Preferences } from './model'
import * as v from './view'
import './style.css'
import { AIConfig } from './ai'
import { Workspace } from './workspace'
import { Updates, type UpdateProgress } from './updates'
import { parseLinks } from './batch'
import { ArticleReader, type Preview } from './article'
import { ChromeSetup, type Verification } from './chrome'

document.documentElement.classList.toggle('windows', navigator.platform.startsWith('Win'))
const app = document.querySelector<HTMLElement>('#app')!
const $ = <T extends HTMLElement = HTMLElement>(selector: string) => document.querySelector<T>(selector)!
const target = (label: string) => ({ target: { kind: 'WebviewWindow' as const, label } })
const clip = new URLSearchParams(location.search).has('clip')

function displayURL(raw: string) {
  const url = new URL(raw)
  // Do not display query parameters, including access tokens, in the global popup.
  return url.hostname + (url.pathname === '/' ? '' : url.pathname)
}

async function popup() {
  document.body.className = 'popup'
  let url = '',
    revision = 0
  async function render() {
    const version = ++revision
    const link = await invoke<Metadata | null>('candidate')
    if (version !== revision) return
    url = link?.url || ''
    if (!link) {
      app.replaceChildren()
      return
    }
    app.innerHTML = `<main class="clip-card" aria-labelledby="clip-title">
      <img width="38" src="/mark.png" alt="">
      <div class="clip-content"><h1 class="ellipsis" id="clip-title">收藏来自「${v.esc(link.site)}」的链接？</h1>
        <div class="ellipsis clip-url">${v.esc(link.video?.caption || displayURL(link.url))}</div></div>
      <div class="clip-actions"><span class="ellipsis">${v.icon('Folder', 14)}${v.esc(link.category)}</span>
        <button data-action="dismiss">忽略</button><button data-action="save_link" class="primary">${v.icon('Plus', 14)}收藏</button></div>
    </main>`
  }
  app.addEventListener('click', async (e) => {
    const btn = (e.target as Element).closest('button')
    if (!btn || !url) return
    btn.disabled = true
    try {
      await invoke(btn.dataset.action!, { url })
    } catch (err) {
      if (!btn.isConnected) return
      $('.clip-url').textContent = String(err)
      btn.disabled = false
    }
  })
  await listen('clip-change', render, target('clip'))
  await render()
}

const home: Filter = { type: 'scope', name: scopes[0] }
let filter = home
let items: Bookmark[] = [],
  prefs: Preferences
let mode = localStorage.getItem('mode') === 'list' ? 'list' : 'grid'
let toastTimer = 0,
  detailId: number | undefined
let modal: HTMLDialogElement, search: HTMLInputElement, order: HTMLSelectElement
let ai: AIConfig
let workspace: Workspace
let appUpdates: Updates
let chromeSetup: ChromeSetup
let articles: ArticleReader
let setRows: ReturnType<typeof resultsView>
let navItems: Bookmark[] | undefined, navFilter: Filter | undefined, navCategories: string[] | undefined
const covers = new Map<string, string>()
const observer = new IntersectionObserver(
  (entries) => {
    for (const { target, isIntersecting } of entries)
      if (isIntersecting) {
        observer.unobserve(target)
        const img = target as HTMLImageElement,
          id = Number(img.dataset.cover),
          key = `${id}:${img.dataset.version}`
        const show = (uri: string | null) => {
          if (!uri || !img.isConnected) return
          covers.delete(key)
          if (covers.size >= 80) covers.delete(covers.keys().next().value!)
          covers.set(key, uri)
          img.src = uri
          const backdrop = img.parentElement?.querySelector<HTMLImageElement>('.poster-background')
          if (backdrop) backdrop.src = uri
        }
        if (covers.has(key)) show(covers.get(key)!)
        else
          invoke<string | null>('cover', { id })
            .then(show)
            .catch(() => img.remove())
      }
  },
  { rootMargin: '200px' },
)
function loadImages(node: Element) {
  if (workspace && (workspace.selecting || filter.type === 'duplicates')) workspace.card(node)
  node.querySelectorAll('img[data-cover]').forEach((img) => observer.observe(img))
}
function unloadImages(node: Element) {
  node.querySelectorAll('img[data-cover]').forEach((img) => observer.unobserve(img))
}
function toast(message: string, error = false, undo?: number[]) {
  let box = $('#toast')
  if (modal.open) {
    if (!modal.querySelector('.warning'))
      modal.insertAdjacentHTML('beforeend', '<p class="warning" role="status"></p>')
    box = $('.warning')
  }
  box.innerHTML = `${v.icon(error ? 'CircleAlert' : 'Check', 16)}${v.esc(message)}`
  if (undo?.length) box.insertAdjacentHTML('beforeend', '<button data-action="lib-undo">撤销</button>')
  box.classList.add('show')
  clearTimeout(toastTimer)
  toastTimer = window.setTimeout(
    () => {
      box.classList.remove('show')
      box.replaceChildren()
    },
    undo?.length ? 7500 : 2800,
  )
}
function fail(err: unknown) {
  toast(String(err), true)
}
function render(changed?: Set<number>) {
  if (filter.type === 'tag' && !items.some((i) => i.tags.includes(filter.name))) filter = home
  if (filter.type === 'duplicates' && navItems !== items) {
    filter.ids = new Set(
      duplicateGroups(items)
        .flat()
        .map((i) => i.id),
    )
  }
  const visible = visibleItems(items, filter, search.value, order.value)
  if (navItems !== items || navFilter !== filter || navCategories !== workspace.categories.names) {
    navCategories = workspace.categories.names
    $('#nav').innerHTML = v.navigation(items, filter, navCategories)
    navItems = items
    navFilter = filter
  }
  $('#title').textContent = (filter.type === 'tag' ? '# ' : '') + filter.name
  $('#total').textContent = `${visible.length} 个链接`
  $('#sort-label').textContent = order.selectedOptions[0].text
  $('.views')
    .querySelectorAll('button')
    .forEach((b) => b.setAttribute('aria-pressed', String(mode === b.dataset.action)))
  const results = $('#results')
  const welcome = !items.length && filter.type === 'scope' && filter.name === scopes[0] && !search.value
  const oldInput = results.querySelector<HTMLInputElement>('#url')
  setRows(visible, mode)
  workspace.render(visible)
  if (welcome) {
    if (!oldInput) results.innerHTML = v.addForm(true, prefs, workspace.picker())
    else
      $('.welcome p').textContent = prefs.monitor
        ? '在任意应用复制网址，仓鼠会提醒你收藏。'
        : '粘贴一个网址，仓鼠会识别来源、分类和标签。'
  } else {
    if (!visible.length) results.innerHTML = v.empty(filter, search.value)
    if (oldInput?.value && !modal.open && !oldInput.form?.querySelector('button:disabled'))
      add(oldInput.value)
  }
  if (modal.open && detailId !== undefined && (!changed || changed.has(detailId))) {
    const item = items.find((b) => b.id === detailId)
    if (item) openModal(v.detail(item, prefs, ai.current, workspace.folderName(item.collection_id)), item.id)
    else modal.close()
  }
}
// Listen before taking the snapshot. Changes arriving during startup or an
// in-flight query are drained in order so stale replies cannot win.
const pending = new Set<number>()
let initialized = false
let refreshing: Promise<void> | undefined
async function reload() {
  initialized = false
  try {
    await refreshing
    await workspace.load()
    items = await invoke<Bookmark[]>('library')
    covers.clear()
    workspace.jobs.reset()
    navItems = undefined
  } finally {
    initialized = true
    render()
    await flushChanges()
  }
}
function refreshAll(ids: number[]) {
  for (const id of ids) pending.add(id)
  return flushChanges()
}
function refresh(id: number) {
  pending.add(id)
  return flushChanges()
}
function flushChanges() {
  if (!initialized || !pending.size) return Promise.resolve()
  return (refreshing ??= drainChanges())
}
async function drainChanges() {
  let retried = false
  try {
    while (pending.size) {
      await new Promise((resolve) => setTimeout(resolve, 20))
      const ids = Array.from(pending)
      pending.clear()
      let updates: Bookmark[]
      try {
        updates = await invoke<Bookmark[]>('changes', { ids })
        // A single edit or bulk move can also create a new category.
        if (updates.some((i) => !workspace.categories.names.includes(i.category))) {
          await workspace.categories.load()
        }
        retried = false
      } catch (error) {
        // Keep missed IDs for the next notification, even after one bounded retry.
        for (const id of ids) pending.add(id)
        if (retried) throw error
        retried = true
        await new Promise((resolve) => setTimeout(resolve, 120))
        continue
      }
      const affected = new Set(ids)
      items = items
        .filter((item) => !affected.has(item.id))
        .concat(updates)
        .sort((a, b) => b.id - a.id)
      render(affected)
    }
  } finally {
    refreshing = undefined
  }
}
function openModal(body: string, selected?: number) {
  if (appUpdates?.installing) return
  articles?.cancel()
  const active =
    modal.open && selected !== undefined && selected === detailId
      ? document.activeElement?.closest<HTMLElement>('[data-action]')?.dataset.action
      : undefined
  detailId = selected
  const scroll = modal.open && selected !== undefined ? modal.scrollTop : 0
  $('#toast').classList.remove('show')
  unloadImages(modal)
  modal.innerHTML = body
  modal.querySelector('.dialog-title h2')!.id = 'modal-title'
  if (!modal.open) modal.showModal()
  else {
    // Replacing an open dialog's contents doesn't rerun native autofocus.
    const previous = active && modal.querySelector<HTMLElement>(`[data-action="${active}"]:not(:disabled)`)
    const focus = previous || modal.querySelector<HTMLElement>('[autofocus]') || modal.querySelector('button')
    focus?.focus({ preventScroll: true })
  }
  loadImages(modal)
  modal.scrollTop = scroll
}
function openSettings() {
  openModal(v.settings(prefs, ai.current))
  appUpdates.paint()
}
function navigate(next: Filter = home) {
  if (workspace.selecting) workspace.endSelection()
  modal.close()
  filter = next
  search.value = ''
  render()
  $('#results').scrollTop = 0
}
async function inspect(input: HTMLInputElement) {
  const info = input.form!.querySelector<HTMLElement>('.under-input')!
  const value = input.value
  info.replaceChildren()
  if (!value.trim()) return
  try {
    const inputLink = linkInput(value)
    if (inputLink.error) {
      info.innerHTML = `${v.esc(inputLink.error)} <button type="button" class="text" data-action="lib-import">批量导入</button>`
      return
    }
    const item = await invoke<Metadata>('inspect_link', inputLink)
    if (value === input.value)
      info.innerHTML = v.identified(
        item,
        items.some((i) => i.url === item.url),
      )
  } catch {
    /* Show validation errors on submission, not mid-keystroke. */
  }
}
function add(initial = '') {
  if (!$('.welcome')) openModal(v.addForm(false, prefs, workspace.picker()))
  const input = $<HTMLInputElement>('#url')
  if (initial) {
    input.value = initial
    void inspect(input)
  }
  input.focus()
  input.select()
}
async function submit(form: HTMLFormElement) {
  if (form.id.startsWith('lib-')) return workspace.submit(form)
  if (form.id === 'add-form') {
    const input = form.querySelector<HTMLInputElement>('#url')!
    const args = linkInput(input.value)
    const submit = form.querySelector('button')!
    if (submit.disabled) return
    submit.disabled = true
    try {
      if (args.error) {
        await inspect(input)
        return
      }
      const folder = Number(new FormData(form).get('folder')) || null
      const result = await invoke<Added>('save_link', folder ? { ...args, folder } : args)
      input.value = ''
      modal.close()
      search.value = ''
      if (filter.type !== 'collection' || (filter.id || null) !== folder) filter = home
      await refresh(result.item.id)
      $('#results').scrollTop = 0
      if (result.created) toast(`已收藏 · ${result.item.site}`)
      else {
        const found = items.find((i) => i.id === result.item.id) || result.item
        openModal(v.detail(found, prefs, ai.current, workspace.folderName(found.collection_id)), found.id)
        toast(
          args.share && found.video?.from_share
            ? '已在收藏夹中，可查看分享文案'
            : '已在收藏夹中，无需重复添加',
        )
      }
    } catch (error) {
      const info = form.querySelector<HTMLElement>('.under-input')!
      info.innerHTML = `<span class="error">${v.esc(String(error))}</span>`
      input.focus()
    } finally {
      submit.disabled = false
    }
  } else if (form.id === 'provider-form') {
    await ai.act('ai-save')
  } else if (form.id === 'edit-form') {
    const id = Number(form.dataset.id)
    const field = (name: string) =>
      form.elements.namedItem(name) as HTMLInputElement | HTMLTextAreaElement | null
    const values = (key: 'value' | 'defaultValue') => ({
      title: field('title')![key],
      category: field('category')![key],
      note: field('note')![key],
      tags: field('tags')![key],
      caption: field('caption')?.[key],
    })
    const value = changedEdits(values('defaultValue'), values('value'))
    if (Object.keys(value).length) await invoke('update', { id, value })
    detailId = id
    await refresh(id)
  }
}
async function attachCover(file: File, id: number) {
  if (!['image/jpeg', 'image/png', 'image/webp'].includes(file.type) || file.size > 8 * 1024 * 1024)
    throw '请选择不超过 8 MB 的 JPG、PNG 或 WebP 图片'
  const image = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.onerror = () => reject('读取图片失败')
    reader.readAsDataURL(file)
  })
  await invoke('attach_cover', { id, image })

  await refresh(id)
}
// The native command writes both settings together. Base rapid toggles on the
// last successful write and update existing controls without replacing a dialog.
let preferencesWrite = Promise.resolve()
function togglePreference(key: keyof Preferences) {
  preferencesWrite = preferencesWrite
    .then(async () => {
      const value = { ...prefs, [key]: !prefs[key] }
      await invoke('configure', { value })
      prefs = value
      if (key === 'online') appUpdates.preferencesChanged()
      if (!prefs.online) workspace.jobs.stop()
      document.querySelectorAll(`[data-action="toggle"][data-key="${key}"]`).forEach((control) => {
        control.setAttribute('aria-checked', String(value[key]))
      })
      if ($('.welcome') || (modal.open && detailId !== undefined)) render()
    })
    .catch(fail)
  return preferencesWrite
}
async function act(button: HTMLButtonElement) {
  const { action, name, type, key, index } = button.dataset
  const id = Number(button.closest<HTMLElement>('[data-id]')?.dataset.id)
  const item = items.find((i) => i.id === id)
  if (action?.startsWith('article-')) return articles.act(button, item, ai.current)
  if (action?.startsWith('lib-')) return workspace.act(button, item)
  if (action?.startsWith('ai-')) return ai.act(action, button)
  if (action === 'browsers' || action?.startsWith('chrome-')) return chromeSetup.act(button)
  if (action?.startsWith('update-')) return appUpdates.act(button)
  switch (action) {
    case 'configure-ai':
      ai.open()
      break
    case 'summarize-fresh':
    case 'summarize':
      if (ai.current && item) {
        button.disabled = true
        try {
          const input = action === 'summarize-fresh' ? { type: 'refresh' } : undefined
          await invoke('summarize_link', { id, profileId: ai.current.id, input })
          await refresh(id)
        } finally {
          button.disabled = false
        }
      }
      break
    case 'summarize-local':
      if (ai.current && item) {
        button.disabled = true
        try {
          await invoke('summarize_link', { id, profileId: ai.current.id, textOnce: true })
          await refresh(id)
        } finally {
          button.disabled = false
        }
      }
      break
    case 'toggle':
      return togglePreference(key as keyof Preferences)
    case 'settings':
      openSettings()
      break
    case 'sidebar':
      app.classList.toggle('collapsed')
      localStorage.setItem('collapsed', String(app.classList.contains('collapsed')))
      break
    case 'navigate':
      navigate({ name: name!, type: type as Filter['type'] })
      break
    case 'all':
      navigate(home)
      break
    case 'list':
    case 'grid':
      mode = action
      localStorage.setItem('mode', mode)
      render()
      break
    case 'sample':
      add(samples[Number(index)][1])
      break
    case 'add':
      add()
      break
    case 'close':
      modal.close()
      break
    case 'detail':
      if (item && workspace.selecting && !modal.open) return workspace.toggle(id)
      if (item) openModal(v.detail(item, prefs, ai.current, workspace.folderName(item.collection_id)), id)
      break
    case 'edit':
      if (item) openModal(v.edit(item, workspace.categories.names))
      break
    case 'choose-cover': {
      if (!item?.video) break
      const picker = document.createElement('input')
      picker.type = 'file'
      picker.accept = 'image/jpeg,image/png,image/webp'
      picker.onchange = () => {
        const file = picker.files?.[0]
        if (file) void attachCover(file, id).catch(fail)
      }
      picker.click()
      break
    }
    case 'delete':
      if (item) openModal(v.confirmRemove(item))
      break
    case 'remove':
      await invoke('remove', { id })
      for (const key of covers.keys()) if (key.startsWith(`${id}:`)) covers.delete(key)
      modal.close()

      await refresh(id)
      workspace.deleted([id])
      break
    case 'star':
      if (item) {
        await invoke('star', { id, value: !item.starred })
        await refresh(id)
      }
      break
    case 'copy':
      await invoke('copy_link', { id })
      toast('已复制链接')
      break
    case 'open':
      await invoke('open_link', { id })
      break
    case 'retry':
      await invoke('retry', { id })

      await refresh(id)
      break
  }
}
async function start() {
  app.innerHTML = v.shell()
  app.classList.toggle('collapsed', localStorage.getItem('collapsed') === 'true')
  search = $('#search')
  order = $('#order')
  modal = $('#modal')
  setRows = resultsView($('#results'), loadImages, unloadImages)
  order.value = localStorage.getItem('order') || 'new'
  prefs = await invoke<Preferences>('preferences')
  $('#switch').innerHTML = v.switcher('monitor', prefs.monitor, '剪贴板提醒')
  ai = new AIConfig(modal, openModal, () => prefs.online)
  workspace = new Workspace({
    modal,
    show: openModal,
    toast,
    fail,
    items: () => items,
    filter: () => filter,
    profile: () => ai.current,
    online: () => prefs.online,
    navigate,
    retargetCategory: (from, to) => {
      // A rename follows the active results without closing any newer dialog
      // or clearing search text typed while the write was in progress.
      if (filter.type === 'category' && filter.name === from) filter = { type: 'category', name: to }
    },
    refresh: refreshAll,
    reload,
    render,
  })
  await Promise.all([ai.load(), workspace.load()])
  articles = new ArticleReader(modal, openModal, async (id) => {
    detailId = id
    await refresh(id)
  })
  chromeSetup = new ChromeSetup(modal, openModal)
  appUpdates = new Updates(modal, openModal, () => prefs.online, () => workspace.jobs.running)
  modal.addEventListener('cancel', (event) => {
    if (appUpdates.installing) event.preventDefault()
  })
  modal.addEventListener('close', () => {
    if (!modal.open) {
      articles.cancel()
      workspace.closedModal()
      unloadImages(modal)
      modal.replaceChildren()
    }
  })
  await listen<number>(
    'library-changed',
    ({ payload }) => {
      void refresh(payload).catch(fail)
    },
    target('main'),
  )
  await listen<Preview>('chrome-article', ({ payload }) => articles.preview(payload), target('main'))
  await listen<Verification>('chrome-verified', ({ payload }) => chromeSetup.verified(payload), target('main'))
  await listen<number[]>('reading-imported', ({ payload }) => {
    void refreshAll(payload).catch(fail)
  }, target('main'))
  items = await invoke<Bookmark[]>('library')
  initialized = true
  render()
  await flushChanges()
  void listen<UpdateProgress>('update-progress', ({ payload }) => appUpdates.progress(payload), target('main'))
    .catch(() => { /* The native command can still finish without a progress bar. */ })
  appUpdates.start()
  if (!items.length) void chromeSetup.offer()
  order.onchange = () => {
    localStorage.setItem('order', order.value)
    render()
  }
  search.oninput = () => {
    render()
    $('#results').scrollTop = 0
  }
  modal.onclick = (e) => {
    if (e.target !== modal || appUpdates.installing) return
    const rect = modal.getBoundingClientRect()
    if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom)
      modal.close()
  }
  document.addEventListener('click', (e) => {
    const button = (e.target as Element).closest<HTMLButtonElement>('button[data-action]')
    if (button && !modal.open && button.dataset.action === 'detail' && (e.ctrlKey || e.metaKey)) {
      workspace.toggle(Number(button.closest<HTMLElement>('[data-id]')?.dataset.id))
      return
    }
    if (button) void act(button).catch(fail)
  })
  document.addEventListener('submit', (e) => {
    e.preventDefault()
    void submit(e.target as HTMLFormElement).catch(fail)
  })
  document.addEventListener('input', (e) => {
    const input = e.target as HTMLInputElement
    if (input.id === 'url') void inspect(input)
  })
  document.addEventListener('paste', (e) => {
    if (modal.open && detailId !== undefined && modal.querySelector('.video-info')) {
      const file = e.clipboardData?.files[0]
      if (file?.type.startsWith('image/') && !items.find((i) => i.id === detailId)?.has_cover) {
        e.preventDefault()
        void attachCover(file, detailId).catch(fail)
        return
      }
    }
    const target = e.target as Element
    if (target.id !== 'url' && (modal.open || target.closest('textarea,input'))) return
    const text = e.clipboardData?.getData('text/plain') || ''
    if (text.length <= 8 * 1024 * 1024 && /https?:\/\//i.test(text)) {
      const drafts = parseLinks(text)
      if (drafts.length > 1 || drafts[0]?.note || /\]\(https?:\/\/|\|.*https?:\/\//i.test(text)) {
        e.preventDefault()
        workspace.imports.open(text)
        void workspace.imports.preview(text).catch(fail)
        return
      }
    }
    const normalized = text.replace(/[\r\n]+/g, ' ')
    if (target instanceof HTMLInputElement && target.id === 'url' && text !== normalized) {
      e.preventDefault()
      target.setRangeText(normalized, target.selectionStart ?? 0, target.selectionEnd ?? 0, 'end')
      void inspect(target)
      return
    }
    if (target.id === 'url') return
    if (text) {
      e.preventDefault()
      add(normalized)
    }
  })
  document.addEventListener('keydown', (e) => {
    if (modal.open) return
    if (e.key === 'Escape' && workspace.selecting) {
      workspace.endSelection()
      return
    }
    if (
      (e.metaKey || e.ctrlKey) &&
      e.key.toLowerCase() === 'a' &&
      workspace.selecting &&
      !(e.target as Element).closest('textarea,input')
    ) {
      e.preventDefault()
      workspace.all(true)
      return
    }
    if (e.key === 'Escape' && search.value) {
      search.value = ''
      render()
      search.blur()
    }
    if (!e.metaKey && !e.ctrlKey) return
    switch (e.key.toLowerCase()) {
      case 'k':
      case 'f':
        e.preventDefault()
        search.focus()
        search.select()
        break
      case 'n':
        e.preventDefault()
        add()
        break
      case ',':
        e.preventDefault()
        openSettings()
        break
    }
  })
}
void (clip ? popup() : start()).catch((err) => {
  app.innerHTML = `<div class="empty"><h2>暂时无法打开收藏库</h2><p>${v.esc(String(err))}</p><button class="secondary">重新载入</button></div>`
  $('button').onclick = () => location.reload()
})
