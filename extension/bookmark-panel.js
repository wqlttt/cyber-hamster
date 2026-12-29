import { bookmarkRequest, linkTarget } from './bookmarks.js'
import { articleOffer, sendArticle } from './chrome-article.js'
import { pageFor } from './tracker.js'

const $ = (id) => document.getElementById('bookmark-' + id)

// The desktop owns the bookmark. Read one URL when the user opens this
// panel, and never put the user's notes or an undo token in page storage.
export function mountBookmark(context, initialCheck) {
  const panel = document.getElementById('bookmark')
  const form = $('form')
  const tags = $('tags')
  const note = $('note')
  let current = context?.page
  let tabId = current?.tabId
  let target = linkTarget(context?.target)
  let link, item, latest, token, expiry, article
  let busy = false
  let discard = false
  let stale = false

  const changed = () => item && (tags.value !== item.tags.join('，') || note.value !== item.note)

  function status(text = '', error = false) {
    $('status').textContent = text
    $('status').hidden = !text
    $('status').classList.toggle('error', error)
  }

  function undoToken(value) {
    token = value
    clearTimeout(expiry)
    if (token) expiry = setTimeout(() => undoToken(null), 120000)
    $('undo').hidden = !token || !form.hidden
  }

  function render() {
    $('title').textContent = item?.title || link.title
    $('site').textContent = new URL(link.url).host
    $('site').title = $('title').title = link.url
    $('state').hidden = !item
    $('save').hidden = !!item || !form.hidden
    $('save').querySelector('span').textContent = target ? '收藏此链接' : '收藏当前页'
    $('edit').hidden = !item || !form.hidden
    $('article').hidden = !article || !form.hidden || article.url !== current?.url
    $('undo').hidden = !token || !form.hidden
    $('compare').hidden = !latest
    $('count').textContent = Array.from(note.value).length + ' / 5000'
    $('cancel').textContent = discard ? '放弃修改' : '返回'
    for (const control of panel.querySelectorAll('button,input,textarea')) control.disabled = busy
    $('submit').disabled = busy || !changed() || stale || !!latest
  }

  function edit(bookmark) {
    item = bookmark
    stale = false
    latest = null
    discard = false
    tags.value = item.tags.join('，')
    note.value = item.note
    form.hidden = false
    render()
  }

  function close() {
    form.hidden = true
    latest = null
    discard = false
    form.reset()
    $('remote').textContent = ''
    render()
    if (target || stale || current?.url !== link.url) {
      target = null
      if (!busy) showPage()
    }
  }

  // Don't replace a draft if the desktop was edited independently.
  function compare(bookmark) {
    latest = bookmark
    $('remote').textContent = [bookmark.tags.join('，'), bookmark.note].filter(Boolean).join('\n') || '暂无标签和笔记'
    status('桌面端已有更新，请核对后选择要保留的内容。', true)
  }

  function received(bookmark) {
    if (item?.revision !== bookmark?.revision) undoToken(null)
    stale = false
    latest = null
    if (form.hidden) {
      item = bookmark
      if (target && item) edit(item)
    } else if (!bookmark) {
      stale = true
      status('这条收藏已移除，复制草稿后可返回重新收藏。', true)
    } else if (!changed()) {
      edit(bookmark)
      status('已读取桌面端的最新内容。')
    } else if (bookmark.revision !== item.revision) compare(bookmark)
    else status('桌面端没有新修改，草稿已保留。')
  }

  async function run(type, data = {}, quiet = false) {
    if (busy || !link) return
    busy = true
    article = null
    discard = false
    if (!quiet) status()
    render()
    try {
      // Let the first handshake finish before launching another native host.
      // Older desktop versions can still handle lookups without supporting ping.
      if (quiet && initialCheck) {
        await initialCheck
        if (!target && link.url !== current?.url) return
      }
      const result = await bookmarkRequest({ type, url: link.url, ...data })
      const bookmark = result.bookmark
      if (type === 'lookup') {
        if (link.url === current?.url) article = articleOffer(result, current, target)
        return received(bookmark)
      }
      item = bookmark
      undoToken(result.created && result.token)
      if (type === 'save') {
        status(result.created ? '已收藏到仓鼠。' : '已在收藏库中。')
      } else {
        status(type === 'undo' ? '已撤销，收藏已移入回收站。' : '已同步到仓鼠。')
        close()
      }
    } catch (error) {
      if (error.conflict) undoToken(null)
      if (error.conflict && type === 'edit') {
        stale = true
        status('桌面端已修改。请点击「重新读取」核对，草稿会保留。', true)
      } else if (!quiet || target) status(error.message, true)
    } finally {
      busy = false
      render()
      if (form.hidden && !target && link.url !== current?.url) {
        showPage()
        if (type === 'edit') status('已同步链接的标签和笔记。')
      }
    }
  }

  function showPage() {
    if (busy || !form.hidden) return
    link = target || current
    panel.hidden = !link
    item = null
    stale = false
    undoToken(null)
    status()
    if (link) void run('lookup', {}, true)
  }

  function refresh() {
    if (link && form.hidden) void run('lookup', {}, true)
  }

  $('send').onclick = async event => {
    if (!event.isTrusted || busy || !article || $('article').hidden) return
    busy = true
    render()
    status('正在提取可见正文…')
    try {
      await sendArticle(article)
      article = null
      status('正文已发送到本机，请回到仓鼠预览并确认。')
    } catch (error) {
      status(error.message, true)
    } finally {
      busy = false
      if (link.url !== current?.url) showPage()
      else render()
    }
  }
  $('save').onclick = () => run('save', { title: link.title })
  $('undo').onclick = () => run('undo', { token })
  $('edit').onclick = () => {
    edit(item)
    void run('lookup')
  }
  $('reload').onclick = () => run('lookup')
  $('use-remote').onclick = () => {
    edit(latest)
    status('已采用桌面版本。')
  }
  $('keep').onclick = () => {
    item = latest
    latest = null
    status('已保留草稿，保存后会替换桌面端的标签和笔记。')
    render()
  }
  $('cancel').onclick = () => {
    if (busy) return
    if (changed() && !discard) {
      discard = true
      status('有未保存的修改，再点一次即可放弃。', true)
      render()
      return
    }
    status()
    close()
  }
  form.oninput = () => {
    discard = false
    if (!latest && !stale) status()
    render()
  }
  form.onsubmit = (event) => {
    event.preventDefault()
    if ($('submit').disabled) return
    const labels = tags.value === item.tags.join('，') ? item.tags
      : tags.value.split(/[,，、\n]/u).map(t => t.trim().replace(/^#+/, '').trim()).filter(Boolean)
    const unique = [...new Set(labels)]
    if (unique.length > 24 || unique.some(t => Array.from(t).length > 64))
      return status('最多 24 个标签，每个标签最多 64 字。', true)
    if (Array.from(note.value).length > 5000) return status('笔记最多 5000 字。', true)
    void run('edit', { tags: unique, note: note.value, revision: item.revision })
  }
  document.addEventListener('keydown', event => {
    if (!form.hidden && event.key === 'Escape' && !event.isComposing) {
      event.preventDefault()
      $('cancel').click()
    }
  }, true)
  document.getElementById('collapse').addEventListener('click', event => {
    if (!form.hidden && (busy || (changed() && !discard))) {
      event.stopImmediatePropagation()
      $('cancel').click()
    }
  }, true)

  if (context) showPage()
  else chrome.tabs?.query({ active: true, currentWindow: true }).then(([tab]) => {
    tabId = tab?.id
    current = pageFor(tab)
    showPage()
  }).catch(() => {})
  chrome.tabs?.onUpdated?.addListener((id, changes, tab) => {
    if (id !== tabId || !tab.active || !('url' in changes || 'title' in changes)) return
    const previous = current?.url
    current = pageFor(tab)
    if (target || !form.hidden) return
    if (previous !== current?.url) showPage()
    else if (current) {
      link = current
      render()
    }
  })
  return { refresh }
}
