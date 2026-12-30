import { esc, icon, iconButton } from './view'
import type { Bookmark, Collection, Filter, Profile } from './model'

export interface Desktop {
  modal: HTMLDialogElement
  show: (html: string) => void
  toast: (message: string, error?: boolean, undo?: number[]) => void
  fail: (error: unknown) => void
  items: () => Bookmark[]
  profile: () => Profile | undefined
  online: () => boolean
  filter: () => Filter
  navigate: (next?: Filter) => void
  retargetCategory: (from: string, to: string) => void
  refresh: (ids: number[]) => Promise<void>
  reload: () => Promise<void>
  render: () => void
}
export function heading(name: string, back?: string) {
  return `<div class="dialog-title"><div class="work-title">${back ? iconButton(back, 'ArrowLeft', '返回') : ''}<h2>${esc(name)}</h2></div>${iconButton('close', 'X', '关闭')}</div>`
}

export function actions(label: string, cancel = 'close', danger = false) {
  return `<div class="dialog-actions"><button type="button" class="secondary" data-action="${cancel}">取消</button>
    <button type="submit" class="primary ${danger ? 'destructive' : ''}">${esc(label)}</button></div>`
}

export function tool(
  action: string,
  glyph: Parameters<typeof icon>[0],
  name: string,
  hint: string,
  count?: number,
) {
  const command = action === 'configure-ai' || action === 'settings' ? action : 'lib-' + action
  return `<button class="tool-link" data-action="${command}">
    <span>${icon(glyph, 18)}</span><div><strong>${esc(name)}</strong><small>${esc(hint)}</small></div>
    ${count != null ? `<b>${count}</b>` : ''}${icon('ChevronRight', 15)}</button>`
}
export function formNumber(data: FormData, name: string) {
  return Number(data.get(name)) || null
}
export const stamp = (time: number) =>
  new Date(time * 1000).toLocaleString('zh-CN', {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
export type Folders = () => Collection[]
