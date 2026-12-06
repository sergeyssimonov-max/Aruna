import type { CthNode, FragmentKey } from './types'

export const DEFAULT_TREE_WIDTH = 300
export const MAX_TREE_WIDTH = 620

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
  open: number[]
  folded?: number[]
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

// Номер записи в группе действителен только внутри одной сборки.
// После пересборки допускаем только однозначное совпадение по содержимому.
export function resolvePlace(tree: CthNode[], place: Place): FragmentKey | undefined {
  const group = tree.find((g) => g.cth === place.key.cth)
  if (!group || !place.fingerprint) return
  const matches = group.fragments.filter(
    (f) => f.label === place.label && f.fingerprint === place.fingerprint,
  )
  const found =
    matches.find((f) => f.id === place.key.id) ?? (matches.length === 1 ? matches[0] : undefined)
  if (found) return { cth: group.cth, id: found.id }
}

function validPlace(p: Place) {
  return (
    p &&
    Number.isInteger(p.key?.cth) &&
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
    p.zoom >= 0.7 &&
    p.zoom <= 2
  )
}

export function sessionKey(pkg: string) {
  return 'aruna.reader.v1:' + pkg.slice(0, pkg.lastIndexOf('/'))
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
        t.open.every(Number.isInteger) &&
        (!t.folded || (Array.isArray(t.folded) && t.folded.every(Number.isInteger))) &&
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
