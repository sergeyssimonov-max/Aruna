import type { CatalogIndex } from './catalog-index'
import {
  DEFAULT_TREE_WIDTH,
  MAX_TREE_WIDTH,
  MIN_ZOOM,
  MAX_ZOOM,
  resolvePlace,
  type Place,
  type Session,
  type TreeState,
} from './session'
import type { Cth } from './types'

export function sessionKey(pkg: string) {
  return 'aruna.reader.v2:' + pkg
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function nonnegativeInteger(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0
}

function validCth(value: unknown): value is Cth {
  if (typeof value !== 'string') return nonnegativeInteger(value) && value <= 0xffffffff
  return value !== '' && value.trim() === value && !/^\d+$/.test(value) && !/\p{Cc}/u.test(value)
}

function validPlace(p: unknown): p is Place {
  return (
    record(p) &&
    record(p.key) &&
    validCth(p.key.cth) &&
    typeof p.key.id === 'string' &&
    typeof p.label === 'string' &&
    typeof p.caption === 'string' &&
    typeof p.fingerprint === 'string' &&
    (p.mode === 'both' || p.mode === 'signs' || p.mode === 'text') &&
    nonnegativeInteger(p.page) &&
    nonnegativeInteger(p.line) &&
    typeof p.zoom === 'number' &&
    p.zoom >= MIN_ZOOM &&
    p.zoom <= MAX_ZOOM
  )
}

function validTree(t: unknown): t is TreeState {
  return (
    record(t) &&
    Array.isArray(t.open) &&
    t.open.every(validCth) &&
    (t.folded === undefined || (Array.isArray(t.folded) && t.folded.every(validCth))) &&
    typeof t.query === 'string' &&
    typeof t.scrollTop === 'number' &&
    Number.isFinite(t.scrollTop)
  )
}

// Разбираем поля независимо. Повреждение состояния дерева не должно стоить закладок.
function decode(raw: string): Session | undefined {
  const saved: unknown = JSON.parse(raw)
  if (!record(saved) || !Array.isArray(saved.bookmarks)) return
  const width = saved.width
  return {
    bookmarks: saved.bookmarks.filter(validPlace),
    last: validPlace(saved.last) ? saved.last : undefined,
    tree: validTree(saved.tree) ? saved.tree : undefined,
    // В прежней версии 315 было начальной и минимальной шириной.
    width:
      typeof width === 'number' && Number.isFinite(width) && width !== 315
        ? Math.max(DEFAULT_TREE_WIDTH, Math.min(MAX_TREE_WIDTH, width))
        : DEFAULT_TREE_WIDTH,
    collapsed: saved.collapsed === true,
    numbers: saved.numbers === true,
  }
}

export function readSession(pkg: string): Session {
  const empty = { bookmarks: [], width: DEFAULT_TREE_WIDTH, collapsed: false, numbers: false }
  try {
    const raw = localStorage.getItem(sessionKey(pkg))
    return raw ? (decode(raw) ?? empty) : empty
  } catch {
    return empty
  }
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
    const old = decode(raw)
    if (!old) return
    function migrate(place: Place): Place | undefined {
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

// Снимок берем один раз после серии прокруток. После ошибки тот же
// снимок можно записать повторно.
export function sessionWriter(pkg: string, snapshot: () => Session, onFailure: () => void) {
  const key = sessionKey(pkg)
  let timer: ReturnType<typeof setTimeout> | undefined
  let lastWritten: string | undefined

  function save() {
    try {
      const json = JSON.stringify(snapshot())
      if (json !== lastWritten) {
        localStorage.setItem(key, json)
        lastWritten = json
      }
      return true
    } catch {
      onFailure()
      return false
    } finally {
      // flushPosition в snapshot может сам поставить запись в очередь.
      clearTimeout(timer)
    }
  }

  function schedule() {
    clearTimeout(timer)
    timer = setTimeout(save, 180)
  }

  return { save, schedule }
}
