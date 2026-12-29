const $ = (id) => document.getElementById(id)
let activeTab = null

function setMessage(text, kind = '') {
  const el = $('message')
  el.textContent = text
  el.className = `message ${kind}`
}

async function send(type, extra = {}) {
  return chrome.runtime.sendMessage({ type, ...extra })
}

async function currentTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true })
  return tab || null
}

function renderTab(tab) {
  if (!tab?.url) {
    $('page-url').textContent = '当前页面不可用'
    $('page-title').textContent = ''
    $('save').disabled = true
    return
  }
  let host = tab.url
  try {
    host = new URL(tab.url).host
  } catch {}
  $('page-url').textContent = host
  $('page-title').textContent = tab.title || ''
  $('save').disabled = !/^https?:\/\//i.test(tab.url)
}

async function refresh() {
  const status = await send('ch:status')
  const connected = Boolean(status.configured && status.reachable)
  $('dot').classList.toggle('on', connected)
  if (!status.configured) $('state-text').textContent = '尚未连接桌面端 · 点击「连接设置」'
  else if (!status.reachable) $('state-text').textContent = '桌面端未运行 · 收藏会先暂存'
  else $('state-text').textContent = '已连接赛博仓鼠'
  $('count').textContent = status.configured
    ? `已同步 ${status.count || 0} 条${status.pending ? ` · 待同步 ${status.pending} 条` : ''}`
    : ''
  $('options').textContent = status.configured ? '连接设置' : '连接桌面端'
  activeTab = await currentTab()
  renderTab(activeTab)
}

$('save').addEventListener('click', async () => {
  if (!activeTab) return
  $('save').disabled = true
  setMessage('正在收藏…')
  const result = await send('ch:save', {
    payload: { url: activeTab.url, title: activeTab.title || '', updatedAt: Date.now() },
  })
  $('save').disabled = false
  if (result?.ok) {
    setMessage(result.created ? `已收藏 · ${result.item?.site || ''}` : '已更新收藏', 'ok')
    void send('ch:badge', { text: '✓', color: '#2f9e6f' })
    setTimeout(() => void send('ch:badge', { text: '' }), 2000)
  } else if (result?.queued) setMessage('已暂存，稍后自动同步', '')
  else setMessage(result?.error || '收藏失败', 'error')
  await refresh()
})

$('sync').addEventListener('click', async () => {
  $('sync').disabled = true
  setMessage('同步中…')
  const result = await send('ch:sync')
  $('sync').disabled = false
  if (result?.ok) setMessage(`已同步，收到 ${result.received || 0} 条更新`, 'ok')
  else setMessage(result?.error || '同步失败', 'error')
  await refresh()
})

$('options').addEventListener('click', () => {
  chrome.runtime.openOptionsPage()
  window.close()
})

void refresh()
setInterval(() => void refresh(), 5000)
