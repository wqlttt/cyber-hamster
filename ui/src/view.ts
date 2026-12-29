import {
  FolderPlus,
  Link2Off,
  Inbox,
  MoreHorizontal,
  CheckSquare,
  Tags,
  Download,
  Upload,
  Files,
  Undo2,
  Archive,
  ListChecks,
  Clapperboard,
  ImagePlus,
  Play,
  Sparkles,
  Server,
  Activity,
  Eye,
  EyeOff,
  ArrowLeft,
  PanelLeft,
  Search,
  Star,
  Clock3,
  Folder,
  Settings,
  Plus,
  ClipboardCheck,
  ArrowDownWideNarrow,
  LayoutGrid,
  List,
  ChevronDown,
  ChevronRight,
  Link2,
  Trash2,
  Pencil,
  Check,
  LibraryBig,
  ArrowUpRight,
  X,
  Copy,
  RefreshCw,
  Github,
  Globe2,
  Hash,
  BookOpen,
  Code2,
  Palette,
  Film,
  NotebookPen,
  Coffee,
  Wrench,
  FolderOpen,
  SearchX,
  CornerDownLeft,
  ShieldCheck,
  CircleAlert,
  CheckCheck,
  LockKeyhole,
  Puzzle,
  KeyRound,
} from 'lucide'
import { categories, dateLabel, disclosure, healthLabels, matches, samples, scopes } from './model'
import type { Bookmark as Entry, BridgeStatus, Filter, Metadata, Preferences, Profile } from './model'

const windows = navigator.platform.startsWith('Win')
const shortcut = (key: string) => (windows ? 'Ctrl+' + key : '⌘ ' + key)

const glyphs = {
  FolderPlus,
  Link2Off,
  Inbox,
  MoreHorizontal,
  CheckSquare,
  Tags,
  Download,
  Upload,
  Files,
  Undo2,
  Archive,
  ListChecks,

  Clapperboard,
  ImagePlus,
  Play,
  Sparkles,
  Server,
  Activity,
  Eye,
  EyeOff,
  ArrowLeft,
  PanelLeft,
  Search,
  Star,
  Clock3,
  Folder,
  Settings,
  Plus,
  ClipboardCheck,
  ArrowDownWideNarrow,
  LayoutGrid,
  List,
  ChevronDown,
  ChevronRight,
  Link2,
  Trash2,
  Pencil,
  Check,
  LibraryBig,
  ArrowUpRight,
  X,
  Copy,
  RefreshCw,
  Github,
  Globe2,
  Hash,
  BookOpen,
  Code2,
  Palette,
  Film,
  NotebookPen,
  Coffee,
  Wrench,
  FolderOpen,
  SearchX,
  CornerDownLeft,
  ShieldCheck,
  CircleAlert,
  CheckCheck,
  LockKeyhole,
  Puzzle,
  KeyRound,
}
type Icon = keyof typeof glyphs
export function icon(name: Icon, size = 17) {
  const children = glyphs[name]
    .map(
      ([tag, attrs]) =>
        `<${tag} ${Object.entries(attrs)
          .map(([key, value]) => `${key}="${value}"`)
          .join(' ')} />`,
    )
    .join('')
  return `<svg class="icon" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${children}</svg>`
}

export function esc(text: string) {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}
export function iconButton(action: string, glyph: Icon, label: string, extra = '') {
  return `<button type="button" data-action="${action}" aria-label="${label}" title="${label}" class="icon-button ${extra}">${icon(glyph)}</button>`
}
export function switcher(key: keyof Preferences, value: boolean, label: string) {
  return `<button type="button" role="switch" aria-checked="${value}" aria-label="${label}" class="switch" data-action="toggle" data-key="${key}"><span></span></button>`
}
export function shell() {
  return `<aside id="sidebar">
    <div class="titlebar" data-tauri-drag-region>${iconButton('sidebar', 'PanelLeft', '收起侧边栏')}</div>
    <div class="brand" data-tauri-drag-region><img src="/mark.png" width="40" height="40" alt=""><div>赛博仓鼠<small>CyberHamster</small></div></div>
    <nav id="nav" aria-label="收藏导航"></nav>
    <footer><div class="monitor">${icon('ClipboardCheck')}剪贴板提醒<span id="switch"></span></div>
      <button class="nav-row" data-action="configure-ai">${icon('Server')}AI 配置<small id="ai-indicator" class="ellipsis"></small></button>
      <button class="nav-row" data-action="settings">${icon('Settings')}设置</button>
    </footer>
  </aside>
  <main>
    <div id="top" data-tauri-drag-region>
      ${iconButton('sidebar', 'PanelLeft', '展开侧边栏', 'expand')}
      <h1 id="title"></h1>
      <label class="search">${icon('Search', 16)}<input id="search" type="search" placeholder="搜索收藏或拼音" autocomplete="off" aria-label="搜索收藏"><kbd>${shortcut('K')}</kbd></label>
      <button class="primary new" data-action="add" title="添加链接  ${shortcut('N')}">${icon('Plus', 18)}添加链接</button>
    </div>
    <div class="toolbar"><span id="total"></span>
      <div id="selection" hidden></div>
      <div class="tools">
        <button type="button" class="multi-toggle" data-action="lib-select" title="多选收藏">${icon('CheckSquare', 16)}多选</button>
        <label class="sort">${icon('ArrowDownWideNarrow', 16)}<span id="sort-label"></span>${icon('ChevronDown', 13)}
        <select id="order" aria-label="排序方式"><option value="new">最新收藏</option><option value="old">最早收藏</option><option value="name">标题顺序</option></select></label>
        <div class="views">${iconButton('grid', 'LayoutGrid', '卡片视图')}${iconButton('list', 'List', '列表视图')}</div>
        ${iconButton('lib-tools', 'MoreHorizontal', '整理与数据管理')}
      </div>
    </div>
    <div id="queue" hidden role="status"></div>
    <div id="results"></div>
  </main>
  <dialog id="modal" aria-labelledby="modal-title"></dialog>
  <div id="toast" role="status"></div>`
}
export function navigation(items: Entry[], filter: Filter) {
  const nav = (f: Filter, glyph: Icon, color = '', count?: number) => {
    const active = filter.type === f.type && filter.name === f.name
    return `<button class="nav-row ${active ? 'active' : ''}" data-action="navigate" data-type="${f.type}" data-name="${esc(f.name)}" title="${esc(f.name)}" ${active ? 'aria-current="page"' : ''}>
    <span class="nav-icon ${color}">${icon(glyph, 18)}</span><span class="ellipsis">${esc(f.name)}</span>
    ${count ? `<small>${count}</small>` : ''}</button>`
  }
  const scopeIcons: Icon[] = ['LibraryBig', 'Star', 'Clock3']
  const list = scopes
    .map((name, index) => {
      const f: Filter = { type: 'scope', name }
      return nav(
        f,
        scopeIcons[index],
        index === 1 ? 'favorites' : '',
        items.filter((item) => matches(item, f)).length,
      )
    })
    .join('')
  const counts = new Map<string, number>(),
    tags = new Map<string, number>()
  items.forEach((item) => {
    counts.set(item.category, (counts.get(item.category) || 0) + 1)
    item.tags.forEach((t) => tags.set(t, (tags.get(t) || 0) + 1))
  })
  const folders = allCategories(items)
    .map((name, i) => nav({ type: 'category', name }, 'Folder', `folder tone${i % 8}`, counts.get(name)))
    .join('')
  const words = Array.from(tags)
    .sort((a, b) => b[1] - a[1])
    .map(([name, count]) => nav({ type: 'tag', name }, 'Hash', '', count))
    .join('')
  return `${list}<div id="collections"></div><h3>分类</h3>${folders}${words ? `<h3>标签</h3>${words}` : ''}`
}
export function allCategories(items: Entry[]) {
  return Array.from(new Set([...categories, ...items.map((i) => i.category)]))
}

function logo(site: string, size = 18) {
  if (site === '维基百科') return `<i class="wiki" style="font-size:${size}px">W</i>`
  if (site === 'GitHub') return icon('Github', size)
  if (site === 'Figma')
    return `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24"><path d="M12 0H8a4 4 0 0 0 0 8h4" fill="#f24e1e"/><path d="M12 0h4a4 4 0 1 1 0 8h-4" fill="#ff7262"/><path d="M12 8H8a4 4 0 0 0 0 8h4" fill="#a259ff"/><circle cx="16" cy="12" r="4" fill="#1abcfe"/><path d="M12 16H8a4 4 0 1 0 4 4" fill="#0acf83"/></svg>`
  return icon('Globe2', size)
}
export function addForm(first: boolean, prefs: Preferences, picker = '') {
  const hint = prefs.monitor
    ? '在任意应用复制网址，仓鼠会提醒你收藏。'
    : '粘贴一个网址，仓鼠会识别来源、分类和标签。'
  return `<section class="add ${first ? 'welcome' : 'manual'}">
    ${
      first
        ? `<img alt="" src="/coast.webp" width="2098" height="749" class="hero-art">
      <h2>收藏你的第一个链接</h2><p>${hint}</p>`
        : `<div class="dialog-title"><h2>添加链接</h2>${close()}</div>`
    }
    <form id="add-form">
      <div class="url-field">${icon('Link2', 20)}
        <input aria-label="链接地址" placeholder="粘贴链接或分享文本" autocomplete="off" spellcheck="false" id="url" maxlength="16384">
        <button class="primary" type="submit">收藏${icon('CornerDownLeft', 15)}</button>
      </div>
      <div class="under-input" aria-live="polite"></div>
      ${picker}
    </form>
    <div class="import-actions"><button class="text" data-action="lib-import">${icon('Files', 15)}批量导入</button>
      ${first ? `<button class="text" data-action="lib-backups">${icon('Archive', 15)}从备份恢复</button>` : '<span>支持文本、Markdown 和浏览器书签</span>'}
    </div>
    ${
      first
        ? `<div class="examples"><span>试一试</span>${samples.map(([name], i) => `<button data-action="sample" data-index="${i}">${logo(name, 15)}${name}</button>`).join('')}</div>`
        : `<p class="privacy">${icon('ShieldCheck', 15)}${prefs.online ? '确认收藏后才会访问网页，补全标题、标签和封面。' : '已关闭联网解析，仅根据网址识别来源和分类。'}</p>`
    }
    </section>`
}
export function identified(item: Metadata, exists: boolean) {
  const destination = `<span class="destination" title="${esc(item.url)}">${esc(item.url)}</span>`
  if (item.video?.from_share) {
    return `<div class="identified shared-video">${icon('Clapperboard', 16)}<strong>抖音</strong>
      <span class="ellipsis">${esc(item.video.caption || item.title)}</span>
      ${item.video.author ? `<span class="small-tag ellipsis">@${esc(item.video.author)}</span>` : ''}
      ${exists ? '<span class="duplicate">已收藏</span>' : ''}</div>${destination}`
  }
  return `<div class="identified">${logo(item.site, 16)}<strong class="ellipsis">${esc(item.site)}</strong>
    ${icon('ChevronRight', 13)}<span class="ellipsis">${esc(item.category)}</span>
    ${
      exists
        ? '<span class="duplicate">已收藏</span>'
        : item.tags
            .slice(0, 2)
            .map((tag) => `<span class="small-tag ellipsis"># ${esc(tag)}</span>`)
            .join('')
    }</div>${destination}`
}
export function empty(filter: Filter, search: string) {
  const star = filter.type === 'scope' && filter.name === scopes[1]
  const guide =
    filter.type === 'collection'
      ? '从全部收藏拖入链接，或用多选菜单移动到这里。'
      : filter.type === 'duplicates'
        ? '没有待核对的链接。'
        : filter.type === 'health'
          ? '没有符合当前访问状态的链接。'
          : filter.type === 'failed'
            ? '当前没有失败的 AI 任务。'
            : '收藏链接后，你可以在详情中调整分类。'
  return `<div class="empty"><div>${icon(search ? 'SearchX' : star ? 'Star' : 'FolderOpen', 36)}</div>
    <h2>${search ? '没有找到匹配的收藏' : star ? '还没有星标收藏' : '这里还没有收藏'}</h2>
    <p>${search ? '换个关键词，或在全部收藏中查找。' : star ? '点击收藏上的星标，把常用链接放在这里。' : guide}</p>
    <button class="secondary" data-action="all">查看全部收藏</button></div>`
}
function tags(item: Entry) {
  return `<div class="tags">${item.tags
    .slice(0, 3)
    .map(
      (tag) =>
        `<button data-action="navigate" data-type="tag" class="tag ellipsis" data-name="${esc(tag)}" title="${esc(tag)}">${esc(tag)}</button>`,
    )
    .join('')}</div>`
}
function artwork(item: Entry) {
  if (item.video) {
    return `<div class="artwork video-art ${item.has_cover ? 'with-poster' : ''}">
      ${
        item.has_cover
          ? `<img class="poster-background" alt=""><img alt="${esc(item.title)}的封面" class="poster" data-cover="${item.id}" data-version="${item.cover_version}">
        <span class="video-label">${icon('Play', 11)}视频</span>`
          : `${icon('Clapperboard', 32)}<strong class="ellipsis">${esc(item.site)}</strong>`
      }
    </div>`
  }
  const i = categories.indexOf(item.category)
  const names: Icon[] = ['BookOpen', 'Code2', 'Palette', 'Film', 'NotebookPen', 'Coffee', 'Wrench', 'Globe2']
  const special = samples.some(([site]) => site === item.site)
  return `<div class="artwork tone${i < 0 ? 7 : i} ${item.site === 'GitHub' ? 'dark-cover' : ''}">
      ${special ? logo(item.site, 38) : icon(names[i] || 'Globe2', 33)}<strong class="ellipsis">${esc(item.site)}</strong>
      ${item.has_cover ? `<img alt="" data-cover="${item.id}" data-version="${item.cover_version}">` : ''}</div>`
}
export function entry(item: Entry) {
  const site = esc(item.site)
  const caption = item.video?.caption
  const preview = item.summarizing
    ? '正在总结…'
    : item.summary && item.summary_source === 'intro'
      ? '根据网站简介 · ' + item.summary
      : item.summary
  return `<article draggable="true" data-id="${item.id}"><span class="pick-mark" aria-hidden="true">${icon('Check', 14)}</span>
    <button class="hit" data-action="detail" title="查看详情" aria-label="查看 ${esc(item.title)}"></button>
    ${artwork(item)}
    <div class="info"><div class="source">${item.video ? icon('Clapperboard', 15) : logo(item.site, 15)}<span class="ellipsis">${site}${item.video?.author ? ' · @' + esc(item.video.author) : ''}</span><span class="dot">·</span>${dateLabel(item.saved)}
      ${item.status === 'pending' ? `<span class="pending">解析中</span>` : item.organizing ? '<span class="pending">整理中</span>' : item.health && item.health !== 'ok' ? `<span class="health-chip ${item.health}">${healthLabels[item.health]}</span>` : ''}
    </div>
    <h2>${esc(item.title)}</h2>
    ${
      preview
        ? `<p class="summary-preview">${icon('Sparkles', 14)}${esc(preview)}</p>`
        : caption && !caption.startsWith(item.title)
          ? `<p class="summary-preview">${esc(caption)}</p>`
          : ''
    }
    <div class="tag-line">${tags(item)}<small class="ellipsis">${esc(item.category)}</small></div></div>
    <div class="actions">${iconButton('star', 'Star', item.starred ? '取消星标' : '添加星标', item.starred ? 'starred' : '')}
    ${iconButton('open', 'ArrowUpRight', '在浏览器中打开')}</div>
  </article>`
}
const close = () => iconButton('close', 'X', '关闭')
function summary(item: Entry, prefs: Preferences, profile?: Profile) {
  if (item.status === 'pending' && (!item.summarizing || (item.video && !item.video.caption))) return ''
  if (item.video && !item.video.caption) {
    return `<div class="summary-block">
      <div class="summary-bar">${icon('Clapperboard', 16)}<strong>还没有视频文案</strong>
        <button class="text" data-action="edit">补充文案</button></div>
      <small>可手动填写${item.site === '抖音' ? '，或粘贴完整的抖音分享文本' : ''}。${prefs.online ? '也可以重新获取公开的作品信息。' : ''}</small>
      ${prefs.online ? '<button class="text summary-fallback" data-action="retry">重新获取作品信息</button>' : ''}</div>`
  }
  const source =
    item.summary_source &&
    {
      local: '本机正文',
      client: '应用代读',
      server: '模型读链接',
      intro: '根据网站简介',
      video: '视频文案',
    }[item.summary_source]
  const ready = profile && prefs.online
  const action = ready ? 'summarize' : profile ? 'settings' : 'configure-ai'
  const label = !profile
    ? '配置 AI'
    : !prefs.online
      ? '联网设置'
      : item.summary
        ? '重新生成'
        : item.summary_error
          ? '重试'
          : '生成总结'
  const hint = ready
    ? item.video
      ? `将视频文案发送至「${esc(profile.name)}」`
      : `使用「${esc(profile.name)}」。${disclosure(profile)}`
    : profile
      ? '联网解析已关闭'
      : '配置模型服务后可生成一句话总结。'
  if (item.video && item.site === '抖音') {
    return `<div class="video-ai-entry ${item.summarizing ? 'is-working' : ''}">
      <div class="video-ai-mark">${icon('Sparkles', 17)}</div>
      <div class="video-ai-copy"><strong>文案总结</strong><span>${item.summarizing ? '正在概括作品文案…' : hint}</span></div>
      ${item.summarizing ? '<span class="working">处理中…</span>' : `<button class="primary video-ai-action" data-action="${action}">${label}</button>`}
      ${item.summary ? `<p class="video-ai-result">${esc(item.summary)}</p>` : ''}
      ${item.summary_error ? `<p class="summary-error video-ai-error">${esc(item.summary_error)}</p>` : ''}
    </div>`
  }
  const offerText =
    item.summary_error &&
    item.summary_can_retry_text &&
    !item.summarizing &&
    !item.video &&
    ready &&
    profile.mode === 'web_fetch'
  return `<div class="summary-block">
    <div class="summary-bar">${icon('Sparkles', 16)}<strong>${item.video ? '文案总结' : '一句话总结'}</strong>
    ${source ? `<small class="summary-source">${esc(source)}</small>` : ''}
    ${item.summary_model ? `<small class="ellipsis">${esc(item.summary_model)}</small>` : ''}
    ${item.summarizing ? '<span class="working">正在总结…</span>' : `<button class="text" data-action="${action}">${label}</button>`}</div>
    ${item.summary ? `<p>${esc(item.summary)}</p>` : ''}
    ${item.summary_error ? `<p class="summary-error">${esc(item.summary_error)}</p>` : ''}
    ${
      offerText
        ? `<button class="text summary-fallback" data-action="summarize-local">${icon('BookOpen', 13)}改用本机提取正文</button>
      <small>仅这次将提取的正文发给「${esc(profile.name)}」，可能再次计费。</small>`
        : !item.summarizing
          ? `<small>${hint}</small>`
          : ''
    }
  </div>`
}
export function detail(item: Entry, prefs: Preferences, profile?: Profile, folder?: string) {
  const video = item.video
  const videoLike = !!video
  const captionSource = item.custom_caption ? '手动填写' : video?.from_share ? '分享文案' : '网页文案'
  const description = video ? (video.caption === item.title ? null : video.caption) : item.description
  const status = {
    pending: videoLike ? '正在查找视频简介和封面…' : '正在读取网页信息…',
    ready: videoLike ? '已读取视频页面' : '已解析网页',
    local: videoLike ? '已在本机保存' : '仅识别了网址',
    unavailable: videoLike ? '未能读取视频页面，已保留本地信息' : '未能读取网页，已保留链接和本地识别结果',
  }[item.status]
  return `<section data-id="${item.id}">
    <div class="dialog-title"><h2>${videoLike ? '视频收藏' : '收藏详情'}</h2>${close()}</div>
    <div class="detail-art">${artwork(item)}</div>
    ${
      videoLike
        ? `<div class="video-info"><span class="ellipsis">${esc(item.site)}${video?.author ? ' · @' + esc(video.author) : ''}${video?.caption ? ' · ' + captionSource : ''}</span>
      <button class="text" data-action="choose-cover" title="${item.has_cover ? '选择一张图片' : `选择图片，或按 ${shortcut('V')} 粘贴截图`}">${icon('ImagePlus', 14)}${item.has_cover ? '更换封面' : '添加封面'}</button></div>`
        : ''
    }
    <h2 class="detail-name">${esc(item.title)}</h2>
    <div class="address">${icon('Link2', 16)}<span class="ellipsis" title="${esc(item.url)}">${esc(item.url)}</span>${iconButton('copy', 'Copy', '复制链接')}</div>
    ${summary(item, prefs, profile)}
    ${description ? `<p class="description">${esc(description)}</p>` : ''}
    <div class="properties">
      <div><span>收藏集</span><button class="move-link" data-action="lib-move" title="移动到收藏集">${icon('FolderOpen', 16)}<span class="ellipsis">${esc(folder || '未分组')}</span>${icon('ChevronDown', 13)}</button></div>
      <div><span>分类</span><button data-action="navigate" data-type="category" data-name="${esc(item.category)}">${icon('Folder', 16)}${esc(item.category)}</button></div>
      <div><span>标签</span><div class="tags">${item.tags.map((tag) => `<button class="tag" data-action="navigate" data-type="tag" data-name="${esc(tag)}">${esc(tag)}</button>`).join('') || '暂无标签'}</div></div>
      ${item.note ? `<div><span>笔记</span><p>${esc(item.note)}</p></div>` : ''}
      <div><span>收藏时间</span>${new Date(item.saved * 1000).toLocaleString('zh-CN')}</div>
    </div>
    ${item.health ? `<div class="status">${icon(item.health === 'ok' ? 'Check' : 'CircleAlert', 15)}${healthLabels[item.health]} · ${dateLabel(item.checked_at ?? 0)}检查${prefs.online ? '<button class="text" data-action="lib-check">重新检查</button>' : ''}</div>` : ''}
    ${item.organize_error ? `<p class="summary-error">整理失败 · ${esc(item.organize_error)}</p>` : ''}
    ${item.sync_error ? `<p class="error" role="alert">${esc(item.sync_error)} 可重试。</p>` : ''}
    <div class="status">${icon(item.status === 'unavailable' ? 'CircleAlert' : item.status === 'ready' ? 'CheckCheck' : 'Globe2', 15)}
       ${status}${item.status !== 'pending' && prefs.online && (!video || video.caption) ? `<button class="text" data-action="retry">${icon('RefreshCw', 13)}重新解析</button>` : ''}</div>
    <div class="dialog-actions">${iconButton('delete', 'Trash2', '删除收藏', 'danger')}
    ${iconButton('star', 'Star', item.starred ? '取消星标' : '添加星标', item.starred ? 'starred' : '')}
    ${profile && prefs.online && (!video || video.caption) ? `<button class="secondary organize-one" data-action="lib-suggest" ${item.organizing || item.status === 'pending' ? 'disabled' : ''}>${icon('Sparkles', 15)}${item.organizing ? '整理中' : 'AI 整理'}</button>` : ''}
    <button class="secondary" data-action="edit">${icon('Pencil', 15)}编辑</button>
    <button class="primary" data-action="open">${videoLike ? '打开原视频' : '打开链接'}${icon('ArrowUpRight', 16)}</button></div>
  </section>`
}
export function edit(item: Entry, items: Entry[]) {
  return `<form id="edit-form" data-id="${item.id}">
    <div class="dialog-title"><h2>编辑收藏</h2>${close()}</div>
    <label>标题<input name="title" maxlength="500" autofocus required value="${esc(item.title)}"></label>
    ${
      item.video
        ? `<label>视频文案<textarea name="caption" maxlength="2000" placeholder="粘贴作者的简介，或写下视频讲了什么">${esc(item.video.caption || '')}</textarea></label>
      ${item.summary ? '<small class="caption-help">修改文案会清除旧总结，保存后可以重新生成。</small>' : ''}`
        : ''
    }
    <label>分类<input name="category" list="categories" required maxlength="32" value="${esc(item.category)}" placeholder="选择或输入分类名称"></label>
    <datalist id="categories">${allCategories(items)
      .map((name) => `<option value="${esc(name)}"></option>`)
      .join('')}</datalist>
    <label>标签<input name="tags" value="${esc(item.tags.join('，'))}" placeholder="多个标签用逗号隔开"></label>
    <label>笔记<textarea name="note" maxlength="5000" placeholder="为什么收藏这个链接？">${esc(item.note)}</textarea></label>
    <div class="dialog-actions"><button class="secondary" type="button" data-action="detail">取消</button>
    <button class="primary">保存修改</button></div></form>`
}
export function confirmRemove(item: Entry) {
  return `<section data-id="${item.id}"><div class="dialog-title"><h2>删除这条收藏？</h2>${close()}</div>
    <p class="description">「${esc(item.title)}」将移入回收站。笔记、封面和总结可以一并恢复。</p>
    <div class="dialog-actions"><button class="secondary" data-action="detail" autofocus>取消</button>
    <button class="primary destructive" data-action="remove">删除收藏</button></div></section>`
}
export function settings(prefs: Preferences, profile?: Profile) {
  return `<section><div class="dialog-title"><h2>设置</h2>${close()}</div>
   <div class="option"><div><strong>剪贴板提醒</strong><p>应用运行时检测新复制的网址。只有点击「收藏」才会保存，忽略后不会记录。</p></div>
     ${switcher('monitor', prefs.monitor, '剪贴板提醒')}</div>
   <div class="option"><div><strong>联网解析</strong><p>收藏后访问原网页和预览图，提取标题、描述与标签。关闭后只在本机按网址分类。</p></div>
     ${switcher('online', prefs.online, '联网解析')}</div>
   <div class="option"><div><strong>AI 配置</strong><p>${profile ? `当前服务为「${esc(profile.name)}」，使用 ${esc(profile.model)}。` : '添加 Messages 接口，为收藏生成一句话总结。'}</p></div>
   <button class="secondary" data-action="configure-ai">管理服务${icon('ChevronRight', 14)}</button></div>
   <div class="option"><div><strong>收藏数据</strong><p>导入链接、检查重复或失效、管理回收站和本地备份。</p></div>
    <button class="secondary" data-action="lib-tools">数据管理${icon('ChevronRight', 14)}</button></div>
   <div class="option"><div><strong>浏览器扩展</strong><p>在网页上悬停链接即可一键收藏，扩展与桌面端双向同步标签和笔记。</p></div>
    <button class="secondary" data-action="bridge">连接扩展${icon('ChevronRight', 14)}</button></div>
   <p class="privacy">${icon('LockKeyhole', 16)}收藏保存在本机。根据读取设置，AI 服务会收到正文、网址、网站简介或视频文案。</p>
   <p class="footnote">关闭窗口后仍在后台运行。${windows ? '单击系统托盘图标可重新打开，右键可完全退出。' : '按 ⌘ Q 完全退出。'}</p>
   </section>`
}
export function bridgePanel(status: BridgeStatus) {
  const seen = status.last_seen
    ? new Date(status.last_seen).toLocaleString('zh-CN', {
        month: 'short',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      })
    : ''
  return `<section class="work-form wide bridge-panel">
    <div class="dialog-title"><div class="work-title">${iconButton('settings', 'ArrowLeft', '返回')}<h2>浏览器扩展</h2></div>${close()}</div>
    <p class="work-hint"><img class="inline-hamster" src="/hamster-pocket.gif" alt="">安装配套扩展后，悬停网页链接即可一键收藏，标签和笔记与桌面端双向同步。</p>
    <div class="bridge-state">
      <span class="bridge-dot ${status.connected ? 'on' : ''}"></span>
      <div><strong>${status.connected ? '扩展已连接' : '等待扩展连接'}</strong>
      <small>${status.connected ? `最近活动 ${esc(seen)}${status.extension_version ? ` · 扩展 v${esc(status.extension_version)}` : ''}` : '扩展会定时检查本地连接，也可在扩展设置中手动同步。'}</small></div>
    </div>
    <div class="bridge-pair">
      <button type="button" class="primary" data-action="bridge-pair">${icon('Puzzle', 15)}一键连接浏览器</button>
      <span>在浏览器中打开配对页，扩展会自动读取并保存连接码。</span>
    </div>
    <div class="bridge-token">
      <div><span>手动连接码</span><code id="bridge-token">${esc(status.token)}</code></div>
      <button type="button" class="secondary" data-action="bridge-copy">${icon('Copy', 15)}复制连接码</button>
    </div>
    <p class="work-hint">也可以手动配对：在扩展的「连接设置」页粘贴上面的连接码。连接码只保存在本机，用于扩展与本机服务通信（127.0.0.1:${status.port}）。</p>
    <h3 class="section-name">安装扩展</h3>
    <p class="work-hint">在 Chrome、Edge 或 Firefox 中打开扩展管理页，启用「开发者模式」，选择「加载已解压的扩展程序」，指向仓库的 <code>extension/</code> 目录（或先运行 <code>npm run build:extension</code> 生成 <code>extension/dist/</code>）。</p>
    <div class="dialog-actions">
      <button type="button" class="text bridge-reset" data-action="bridge-reset">${icon('KeyRound', 14)}重置连接码</button>
      <button type="button" class="secondary" data-action="close">关闭</button>
    </div>
  </section>`
}
