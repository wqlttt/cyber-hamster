import type { Bookmark, Collection, Filter } from './model'
import { esc, icon, iconButton } from './view'

export type TreeRow = Collection & { level: number; path: string; hasChildren: boolean }
export function tree(folders: Collection[], closed = new Set<number>()) {
  const children = new Map<number | null, Collection[]>()
  for (const f of folders) {
    const row = children.get(f.parent)
    if (row) row.push(f)
    else children.set(f.parent, [f])
  }
  const out: TreeRow[] = []
  function visit(parent: number | null, level: number, prefix: string) {
    for (const c of children.get(parent) ?? []) {
      const path = prefix + c.name
      out.push({ ...c, level, path, hasChildren: children.has(c.id) })
      if (!closed.has(c.id)) visit(c.id, level + 1, path + ' / ')
    }
  }
  visit(null, 0, '')
  return out
}
export function subtree(folders: Collection[], root: number) {
  const ids = new Set([root])
  for (const c of tree(folders)) if (c.parent != null && ids.has(c.parent)) ids.add(c.id)
  return ids
}
export function options(folders: Collection[], current?: number | null, editing?: number) {
  const blocked = editing ? subtree(folders, editing) : new Set<number>()
  return (
    `<option value="">${editing === undefined ? '未分组' : '顶层'}</option>` +
    tree(folders)
      .filter((c) => !blocked.has(c.id))
      .map((c) => `<option value="${c.id}" ${c.id === current ? 'selected' : ''}>${esc(c.path)}</option>`)
      .join('')
  )
}
export function folderPicker(folders: Collection[], current?: number | null) {
  return folders.length
    ? `<label class="mini-field">收藏集<select name="folder" aria-label="收藏集">${options(folders, current)}</select></label>`
    : ''
}
export function collectionNav(folders: Collection[], items: Bookmark[], filter: Filter, closed: Set<number>) {
  const counts = new Map<number, number>()
  const add = (id: number, n: number) => counts.set(id, (counts.get(id) || 0) + n)
  for (const item of items) add(item.collection_id ?? 0, 1)
  for (const c of tree(folders).reverse()) if (c.parent) add(c.parent, counts.get(c.id) ?? 0)
  const row = (c: TreeRow) => {
    const selected = filter.type === 'collection' && filter.id === c.id
    const toggle = c.hasChildren
      ? `<button class="disclose" data-action="lib-expand" aria-label="展开或收起${esc(c.name)}" aria-expanded="${!closed.has(c.id)}">${icon(closed.has(c.id) ? 'ChevronRight' : 'ChevronDown', 14)}</button>`
      : ''
    return `<div class="collection-row" data-folder="${c.id}" style="--indent:${c.level * 11}px">
    <button class="nav-row ${selected ? 'active' : ''}" ${c.id ? 'draggable="true"' : ''} data-action="lib-folder" title="${esc(c.path)}" ${selected ? 'aria-current="page"' : ''}>
      ${toggle ? '<span class="branch-gap"></span>' : icon(c.id ? 'FolderOpen' : 'Inbox', 16)}
      <span class="ellipsis">${esc(c.name)}</span><small>${counts.get(c.id) || ''}</small>
    </button>${toggle}${c.id ? iconButton('lib-rename', 'Pencil', '编辑收藏集', 'edit-folder') : ''}</div>`
  }
  const root = { id: 0, parent: null, name: '未分组', path: '未分组', level: 0, hasChildren: false }
  return (
    `<h3 class="folder-heading" data-folder="0">收藏集${folders.length ? iconButton('lib-new', 'Plus', '新建收藏集') : ''}</h3>` +
    (folders.length
      ? tree(folders, closed).map(row).join('') + row(root)
      : `<button class="new-folder" data-action="lib-new">${icon('FolderPlus', 16)}新建收藏集</button>`)
  )
}
export function folderForm(folders: Collection[], current: Collection | undefined, parent?: number) {
  return `<form id="lib-folder-form" class="work-form" data-folder="${current?.id ?? 0}">
    <div class="dialog-title"><h2>${current ? '编辑' : '新建'}收藏集</h2>${iconButton('close', 'X', '关闭')}</div>
    <label class="field">名称<input name="name" value="${esc(current?.name ?? '')}" required autofocus maxlength="40" placeholder="例如，下一期视频"></label>
    <label class="field">上级收藏集<select name="parent">${options(folders, current ? current.parent : parent, current?.id ?? 0)}</select></label>
    <div class="dialog-actions">${current ? iconButton('lib-drop', 'Trash2', '删除收藏集', 'danger') : ''}
      <button class="secondary" type="button" data-action="close">取消</button>
      <button class="primary">${current ? '保存修改' : '创建收藏集'}</button>
    </div>
  </form>`
}
