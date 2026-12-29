import { importReadings, exportText } from './import.js'
import { mountBookmark } from './bookmark-panel.js'
import { isChrome } from './chrome-connection.js'

const $ = (selector) => document.querySelector(selector)
const selected = new Set()
let state
let rows = []
let busy = false
let revision = 0
let timer

function duration(ms) {
  const seconds = Math.max(1, Math.floor(ms / 1000))
  const minutes = Math.floor(seconds / 60)
  if (minutes >= 60) return Math.floor(minutes / 60) + '小时' + (minutes % 60 ? minutes % 60 + '分' : '')
  return (minutes ? minutes + '分' : '') + (seconds % 60 ? seconds % 60 + '秒' : '')
}

function timestamp(at) {
  const date = new Date(at)
  const now = new Date()
  if (now - at < 60000) return '刚刚'
  const time = date.toTimeString().slice(0, 5)
  if (date.toDateString() === now.toDateString()) return '今天 ' + time
  now.setDate(now.getDate() - 1)
  if (date.toDateString() === now.toDateString()) return '昨天 ' + time
  return date.getMonth() + 1 + '月' + date.getDate() + '日 ' + time
}

function notice(message = '', error = false, copy = false) {
  $('#notice').hidden = !message
  $('#notice').classList.toggle('error', error)
  $('#notice span').textContent = message
  $('#copy').hidden = !copy
}

function selection() {
  $('#all').checked = selected.size > 0 && selected.size === rows.length
  $('#all').indeterminate = selected.size > 0 && selected.size < rows.length
  $('footer span').textContent = '全选 ' + rows.length + ' 条'
  $('#import').disabled = busy || !selected.size
  $('#import').textContent = busy ? '正在导入…' : '导入仓鼠' + (selected.size ? '（' + selected.size + '）' : '')
}

function describe(row, entry, longest) {
  row.classList.toggle('current', entry.url === state.activeUrl)
  row.querySelector('.duration span').textContent = duration(entry.ms)
  const meter = row.querySelector('progress')
  meter.max = longest
  meter.value = entry.ms
  const time = row.querySelector('time')
  time.textContent = timestamp(entry.lastAt)
  time.dateTime = new Date(entry.lastAt).toISOString()
  time.title = '最近阅读 ' + new Date(entry.lastAt).toLocaleString() + ' · 共 ' + entry.visits + ' 次'
}

function record(entry, longest) {
  const row = $('#record').content.firstElementChild.cloneNode(true)
  const link = row.querySelector('.open')
  const title = entry.title || entry.url
  const url = new URL(entry.url)
  link.href = url.href
  link.title = title + '\n' + url.href
  row.querySelector('strong').textContent = title
  const page = url.hash.match(/^#page=(\d+)/)
  row.querySelector('.domain').textContent = url.hostname.replace(/^www\./, '') + (page ? ' 第 ' + page[1] + ' 页' : '')
  describe(row, entry, longest)
  const pick = row.querySelector('.pick')
  pick.setAttribute('aria-label', '选择 ' + title)
  pick.checked = selected.has(entry.url)
  pick.onchange = () => {
    if (pick.checked) selected.add(entry.url)
    else selected.delete(entry.url)
    notice()
    selection()
  }
  const remove = row.querySelector('.remove')
  remove.title = '删除此条阅读记录'
  remove.setAttribute('aria-label', '删除 ' + title)
  remove.onclick = () => request('remove', { url: entry.url })
  return row
}

function results() {
  const query = $('#search').value.trim().toLowerCase()
  rows = state.entries
    .filter(({ title, url }) => /^https?:\/\//i.test(url) && (title + ' ' + url).toLowerCase().includes(query))
    .sort((a, b) => ($('#sort').value === 'duration' && b.ms - a.ms) || b.lastAt - a.lastAt)
  const visible = new Set(rows.map((entry) => entry.url))
  for (const url of selected) if (!visible.has(url)) selected.delete(url)
  const longest = Math.max(1, ...rows.map((entry) => entry.ms))
  $('#entries').replaceChildren(...rows.map((entry) => record(entry, longest)))
  $('footer').hidden = !rows.length
  $('#empty').hidden = !!rows.length
  if (!rows.length) {
    $('#empty h2').textContent = query ? '没有匹配的记录' : '还没有阅读记录'
    $('#empty p').textContent = query ? '换个标题关键词或域名试试。'
      : state.paused ? '点击「继续」开始计时。' : '打开网页或在线 PDF，阅读一会儿再来看看。'
  }
  selection()
}

function status() {
  $('#status').textContent = state.paused ? '已暂停' : state.activeUrl ? '正在计时' : '等待前台网页'
  $('#status').classList.toggle('paused', state.paused)
  $('#status').classList.toggle('live', !!state.activeUrl && !state.paused)
}

function render() {
  const settings = !$('#preferences').hidden
  const welcome = state.paused && !state.started && !state.entries.length
  status()
  $('h1').textContent = settings ? '记录设置' : '阅读记录'
  $('#welcome').hidden = settings || !welcome
  $('main').hidden = settings || welcome
  $('#toggle').hidden = settings || welcome
  $('#toggle span').textContent = state.paused ? '继续' : '暂停'
  $('#toggle-icon').setAttribute('d', state.paused ? 'M6 4l13 8-13 8z' : 'M8 5v14m8-14v14')
  $('#settings').hidden = settings
  $('#back').hidden = !settings
  $('#idle').value = state.idleSeconds
  $('#threshold').textContent = '无操作 ' + state.idleSeconds / 60 + ' 分钟后自动暂停'
  $('#clear').disabled = !state.entries.length
  if (!$('main').hidden) results()
}

// Update the active timer in place. Re-sorting under the pointer could make
// a click select or delete the wrong row.
function tick(next) {
  const current = next.entries.find((entry) => entry.url === next.activeUrl)
  const index = rows.findIndex((entry) => entry.url === next.activeUrl)
  const changed = next.activeUrl !== state.activeUrl || next.entries.length !== state.entries.length
  state = next
  if (changed) return render()
  if (current && index >= 0) {
    rows[index] = current
    describe($('#entries').children[index], current, Math.max(...rows.map((entry) => entry.ms)))
  }
}

async function request(type, options = {}, refresh = false) {
  clearTimeout(timer)
  const current = ++revision
  if (!refresh) notice()
  try {
    const next = await chrome.runtime.sendMessage({ type, ...options })
    if (current !== revision) return
    if (next.error) throw new Error(next.error)
    if (refresh) return tick(next)
    state = next
    render()
    if (type === 'clear') notice('已清空阅读记录。')
  } catch (error) {
    if (current !== revision) return
    if (state) render()
    notice(error.message, true)
  } finally {
    if (current === revision && state?.activeUrl && !state.paused) timer = setTimeout(refreshTime, 5000)
  }
}

function refreshTime() {
  if (busy || $('main').hidden) timer = setTimeout(refreshTime, 5000)
  else request('snapshot', {}, true)
}

function confirmClear(open) {
  $('#confirm').hidden = !open
  $('#clear').hidden = open
  if (open) $('#cancel').focus()
}

async function pagePreferences() {
  const storage = chrome.storage?.local
  if (!storage) return
  let settings
  try {
    settings = await storage.get({ floating: true, hoverSave: true })
    $('#floating-setting').hidden = false
  } catch {
    notice('未能读取网页设置，请重新打开插件。', true)
    return
  }
  for (const [name, toggle] of [['floating', $('#floating')], ['hoverSave', $('#hover-save')]]) {
    toggle.checked = settings[name] !== false
    toggle.onchange = async () => {
      toggle.disabled = true
      try {
        await storage.set({ [name]: toggle.checked })
      } catch {
        toggle.checked = !toggle.checked
        notice('未能保存网页设置，请重试。', true)
      } finally {
        toggle.disabled = false
      }
    }
  }
}

function mountConnection() {
  if (!isChrome() || !chrome.runtime.getManifest) return
  $('#chrome-guide').hidden = $('#chrome-connection').hidden = false
  $('#connect-guide').hidden = true
  const button = $('#check-connection')
  const status = $('#connection-state')
  const help = $('#connection-help')
  async function check() {
    button.disabled = true
    status.classList.remove('ready')
    status.textContent = '正在检测桌面端…'
    help.textContent = '仅在本机检测，不发送网址或阅读记录。'
    let result
    try {
      result = await chrome.runtime.sendMessage({ type: 'check-chrome' })
    } catch {
      // The extension may have been reloaded while this panel was open.
    }
    if (result?.state === 'ready') {
      status.classList.add('ready')
      status.textContent = '已连接仓鼠 ' + result.version
      help.textContent = '可以收藏网页、编辑标签和笔记，或导入选中的阅读记录。'
    } else if (result?.state === 'incompatible') {
      status.textContent = '桌面端未通过验证'
      help.textContent = '旧版仓鼠不支持连接检测。请更新桌面端后重试。'
    } else if (result?.state === 'offline') {
      status.textContent = '未连接桌面端'
      help.textContent = '请打开仓鼠，在「设置 → 浏览器插件」中连接 Chrome，再点击「重新检测」。未连接时仍可记录阅读时长。'
    } else if (result?.state === 'unsupported') {
      status.textContent = '浏览器不支持连接检测'
      help.textContent = '请更新 Google Chrome 后重试。'
    } else {
      status.textContent = '暂时无法检测'
      help.textContent = '请刷新网页或从 Chrome 工具栏重新打开插件。'
    }
    button.disabled = false
  }
  button.onclick = check
  return check()
}

async function mount() {
  const embedded = window !== window.top
  let context
  if (embedded) {
    // A site can embed the public popup URL. Only the frame authorized by
    // our content script may request a snapshot or attach controls.
    try {
      context = await chrome.runtime.sendMessage({ type: 'claim-panel', nonce: location.hash.slice(1) })
      if (context?.ok !== true) return
    } catch {
      return
    }
    document.body.classList.add('panel')
    const collapse = () => chrome.runtime.sendMessage({ type: 'collapse-panel' })
    $('#collapse').hidden = false
    $('#collapse').onclick = collapse
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) {
        event.preventDefault()
        collapse()
      }
    })
  }
  document.body.hidden = false
  const bookmark = mountBookmark(context, mountConnection())
  $('#start').onclick = () => request('configure', { paused: false })
  $('#toggle').onclick = () => request('configure', { paused: !state.paused })
  $('#idle').onchange = () => request('configure', { idleSeconds: Number($('#idle').value) })
  $('#settings').onclick = $('#back').onclick = () => {
    notice()
    $('#preferences').hidden = !$('#preferences').hidden
    confirmClear(false)
    render()
  }
  $('#clear').onclick = () => confirmClear(true)
  $('#cancel').onclick = () => confirmClear(false)
  $('#confirm-clear').onclick = () => {
    confirmClear(false)
    selected.clear()
    $('#search').value = ''
    request('clear')
  }
  $('#search').oninput = $('#sort').onchange = () => {
    notice()
    results()
    $('#entries').scrollTop = 0
  }
  $('#all').onchange = () => {
    notice()
    selected.clear()
    if ($('#all').checked) for (const entry of rows) selected.add(entry.url)
    results()
  }
  const picked = () => rows.filter((entry) => selected.has(entry.url))
  $('#import').onclick = async () => {
    if (busy || !selected.size) return
    notice()
    busy = true
    $('main').inert = $('header').inert = $('#bookmark').inert = true
    selection()
    try {
      const { added, skipped } = await importReadings(picked())
      selected.clear()
      results()
      notice('已导入 ' + added + ' 条' + (skipped ? '，跳过 ' + skipped + ' 条。' : '。'))
      bookmark.refresh()
    } catch (error) {
      notice(error.message, true, true)
    } finally {
      busy = false
      $('main').inert = $('header').inert = $('#bookmark').inert = false
      selection()
    }
  }
  $('#copy').onclick = async () => {
    try {
      await navigator.clipboard.writeText(exportText(picked()))
      notice('已复制。请粘贴到仓鼠的「批量导入」中。')
    } catch {
      notice('复制失败，请检查剪贴板权限后重试。', true, true)
    }
  }

  await Promise.all([request('snapshot'), pagePreferences()])
  if (embedded) {
    new ResizeObserver(() => {
      const height = Math.ceil(document.body.getBoundingClientRect().height)
      chrome.runtime.sendMessage({ type: 'panel-size', height })
    }).observe(document.body)
  }
}

mount()
