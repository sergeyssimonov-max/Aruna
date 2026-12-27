import type { CatalogIndex } from './catalog-index'
import type { Cth, CthNode, FragmentKey, Page } from './types'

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

// Сначала ограничиваем номер страницы, затем номер строки именно на этой странице.
// При обычном переходе сохраняем масштаб панели, при возврате берем его из истории.
export function initialPosition(pages: Page[], saved?: Position, currentZoom = 1): Position {
  const page = Math.max(0, Math.min(saved?.page ?? 0, pages.length - 1))
  const lines = pages[page]?.lines.length ?? 0
  const line = Math.max(0, Math.min(saved?.line ?? 0, lines - 1))
  return { page, line, zoom: clampZoom(saved?.zoom ?? currentZoom) }
}

// Номер записи в группе действителен только внутри одной сборки.
// После пересборки допускаем только однозначное совпадение по содержимому.
export function resolvePlace(
  tree: CthNode[] | CatalogIndex,
  place: Place,
): FragmentKey | undefined {
  if (!place.fingerprint) return
  const { cth, id } = place.key
  const group = Array.isArray(tree) ? tree.find((g) => g.cth === cth) : tree.group(cth)
  if (!group) return
  if (!Array.isArray(tree)) {
    const exact = tree.find(place.key)
    if (exact?.label === place.label && exact.fingerprint === place.fingerprint) return { cth, id }
  }
  let candidate: string | undefined
  let ambiguous = false
  for (const ref of group.fragments) {
    if (ref.label !== place.label || ref.fingerprint !== place.fingerprint) continue
    if (ref.id === id) return { cth, id }
    if (candidate !== undefined) ambiguous = true
    candidate = ref.id
  }
  if (!ambiguous && candidate !== undefined) return { cth, id: candidate }
}

function validCth(value: unknown): value is Cth {
  if (typeof value === 'string') return value.trim() !== '' && !/^\d+$/.test(value)
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 0xffffffff
}

function validPlace(p: Place) {
  return (
    p &&
    validCth(p.key?.cth) &&
    typeof p.key.id === 'string' &&
    typeof p.label === 'string' &&
    typeof p.caption === 'string' &&
    typeof p.fingerprint === 'string' &&
    ['both', 'signs', 'text'].includes(p.mode) &&
    Number.isInteger(p.page) &&
    p.page >= 0 &&
    Number.isInteger(p.line) &&
    p.line >= 0 &&
    Number.isFinite(p.zoom) &&
    p.zoom >= MIN_ZOOM &&
    p.zoom <= MAX_ZOOM
  )
}

export function sessionKey(pkg: string) {
  return 'aruna.reader.v2:' + pkg
}

// В v1 соседние издания делили один ключ. Только точный id из дерева
// связывает место с конкретной сборкой. Один и тот же XML бывает в обеих Beta.
export function legacyPlaces(pkg: string, index: CatalogIndex) {
  const slash = pkg.lastIndexOf('/')
  if (slash < 0) return
  try {
    if (localStorage.getItem(sessionKey(pkg)) !== null) return
    const raw = localStorage.getItem('aruna.reader.v1:' + pkg.slice(0, slash))
    if (!raw) return
    const old = JSON.parse(raw) as Session | null
    if (!Array.isArray(old?.bookmarks)) return
    function migrate(place: Place): Place | undefined {
      if (!validPlace(place)) return
      const key = resolvePlace(index, place)
      if (!key) return
      // Только при переносе v1 сравниваем старый ключ без отпечатка записи.
      // Одного совпадения XML недостаточно: сборка и позиция тоже должны совпасть.
      if (key.id !== place.key.id && key.id.replace(/@[a-f0-9]{64}$/, '') !== place.key.id) return
      return { ...place, key }
    }
    const last = old.last && migrate(old.last)
    const bookmarks = old.bookmarks.map(migrate).filter((mark) => mark !== undefined)
    if (last || bookmarks.length) return { last, bookmarks }
  } catch {
    return
  }
}

export function readSession(pkg: string): Session {
  const empty = { bookmarks: [], width: DEFAULT_TREE_WIDTH, collapsed: false, numbers: false }
  try {
    const s = JSON.parse(localStorage.getItem(sessionKey(pkg)) ?? 'null') as Session | null
    if (!s || !Array.isArray(s.bookmarks)) return empty
    const t = s.tree
    return {
      bookmarks: s.bookmarks.filter(validPlace),
      last: s.last && validPlace(s.last) ? s.last : undefined,
      tree:
        t &&
        Array.isArray(t.open) &&
        t.open.every(validCth) &&
        (!t.folded || (Array.isArray(t.folded) && t.folded.every(validCth))) &&
        typeof t.query === 'string' &&
        Number.isFinite(t.scrollTop)
          ? t
          : undefined,
      // В прежней версии 315 было начальной и минимальной шириной.
      width:
        Number.isFinite(s.width) && s.width !== 315
          ? Math.max(DEFAULT_TREE_WIDTH, Math.min(MAX_TREE_WIDTH, s.width))
          : DEFAULT_TREE_WIDTH,
      collapsed: s.collapsed === true,
      numbers: s.numbers === true,
    }
  } catch {
    return empty
  }
}
