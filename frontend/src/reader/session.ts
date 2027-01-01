import { CatalogIndex } from './catalog-index'
import type { Cth, CthNode, FragmentKey, FragmentRef, Page } from './types'

export const DEFAULT_TREE_WIDTH = 300
export const MAX_TREE_WIDTH = 620
export const MIN_ZOOM = 0.7
export const MAX_ZOOM = 2

export type Mode = 'both' | 'text' | 'signs'
export interface Position {
  page: number
  line: number
  zoom: number
}
export interface Place extends Position {
  key: FragmentKey
  label: string
  fingerprint: string
  caption: string
  mode: Mode
}
export interface TreeState {
  open: Cth[]
  folded?: Cth[]
  query: string
  scrollTop: number
}
export interface Session {
  last?: Place
  bookmarks: Place[]
  tree?: TreeState
  width: number
  collapsed: boolean
  numbers: boolean
}

export function clampZoom(value: number) {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, value))
}

// Сохраненную ширину ограничивает только формат сеанса. В открытом окне
// верхняя граница может быть ниже, чтобы оставить место для рукописи.
export function clampTreeWidth(value: number, maximum = MAX_TREE_WIDTH) {
  return Math.max(DEFAULT_TREE_WIDTH, Math.min(maximum, value))
}

// Сначала ограничиваем номер страницы, затем номер строки именно на этой странице.
// При обычном переходе сохраняем масштаб панели, при возврате берем его из истории.
export function initialPosition(pages: Page[], saved?: Position, currentZoom = 1): Position {
  const page = Math.max(0, Math.min(saved?.page ?? 0, pages.length - 1))
  const lines = pages[page]?.lines.length ?? 0
  const line = Math.max(0, Math.min(saved?.line ?? 0, lines - 1))
  return { page, line, zoom: clampZoom(saved?.zoom ?? currentZoom) }
}

// Даже точный ключ сверяем с сиглой и SHA-256 XML из пакета. Если ключ
// изменился, принимаем только одно совпадение внутри той же группы CTH.
export function resolvePlace(
  tree: CthNode[] | CatalogIndex,
  place: Place,
  candidates?: (group: CthNode, label: string) => FragmentRef[],
): FragmentKey | undefined {
  if (!place.fingerprint) return
  const index = Array.isArray(tree) ? new CatalogIndex(tree) : tree
  const { cth, id } = place.key
  const exact = index.find(place.key)
  if (exact?.label === place.label && exact.fingerprint === place.fingerprint) return { cth, id }

  const group = index.group(cth)
  if (!group) return
  let candidate: FragmentKey | undefined
  for (const ref of candidates?.(group, place.label) ?? group.fragments) {
    if (ref.label !== place.label || ref.fingerprint !== place.fingerprint) continue
    if (candidate) return
    candidate = { cth, id: ref.id }
  }
  return candidate
}

// После перестановки записей прежний ключ может указывать на ту же рукопись.
// Сравниваем только кандидатов на эту строку. Неоднозначные места сохраняем.
export function addBookmark(index: CatalogIndex, bookmarks: Place[], place: Place): Place[] {
  const sameLine = (mark: Place) =>
    mark.key.cth === place.key.cth &&
    mark.page === place.page &&
    mark.line === place.line &&
    mark.label === place.label &&
    mark.fingerprint === place.fingerprint &&
    resolvePlace(index, mark)?.id === place.key.id
  return [place, ...bookmarks.filter((mark) => !sameLine(mark))]
}
