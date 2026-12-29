const $ = (id) => document.getElementById(id)

function setMessage(text, kind = '') {
  const el = $('message')
  el.textContent = text
  el.className = `message ${kind}`
}

async function send(type, extra = {}) {
  return chrome.runtime.sendMessage({ type, ...extra })
}

function renderStatus(status) {
  const dot = $('dot')
  dot?.classList.toggle('on', Boolean(status.configured && status.reachable))
  $('state')?.classList.toggle('connected', Boolean(status.configured && status.reachable))
  if (!status.configured) {
    $('state-title').textContent = '尚未配对'
    $('state-detail').textContent = '在桌面端「设置 → 浏览器扩展」点击「一键连接浏览器」，或在此粘贴连接码'
  } else if (!status.reachable) {
    $('state-title').textContent = '桌面端未运行'
    $('state-detail').textContent = '请启动赛博仓鼠桌面应用'
  } else {
    $('state-title').textContent = '已连接桌面端'
    $('state-detail').textContent = `本地端口 ${status.port} · 已缓存 ${status.count} 条${status.pending ? ` · 待同步 ${status.pending} 条` : ''}`
  }
  const last = status.lastSync ? new Date(status.lastSync).toLocaleString('zh-CN') : '尚未同步'
  $('sync').title = `上次同步：${last}${status.error ? ` · 上次错误：${status.error}` : ''}`
}

async function refresh() {
  const config = await chrome.storage.local.get('ch_config')
  const saved = config.ch_config || {}
  if (document.activeElement !== $('token')) $('token').value = saved.token || ''
  $('port').value = saved.port || 47821
  $('enabled').checked = saved.enabled !== false
  const status = await send('ch:status')
  renderStatus(status)
}

$('save').addEventListener('click', async () => {
  const token = $('token').value.trim()
  const port = Number($('port').value) || 47821
  if (!token) {
    setMessage('请先填写连接码', 'error')
    $('token').focus()
    return
  }
  await send('ch:config', { patch: { token, port } })
  setMessage('正在测试连接…')
  const result = await send('ch:test')
  if (result.ok) {
    setMessage('连接成功', 'ok')
    await send('ch:sync')
  } else {
    setMessage(result.error || '连接失败', 'error')
  }
  await refresh()
})

$('sync').addEventListener('click', async () => {
  $('sync').disabled = true
  setMessage('同步中…')
  const result = await send('ch:sync')
  $('sync').disabled = false
  if (result.ok) setMessage(`已同步，收到 ${result.received || 0} 条更新`, 'ok')
  else setMessage(result.error || '同步失败', 'error')
  await refresh()
})

$('enabled').addEventListener('change', async () => {
  await send('ch:config', { patch: { enabled: $('enabled').checked } })
})

void refresh()
setInterval(() => void refresh(), 10_000)
