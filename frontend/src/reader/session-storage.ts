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
import type { Cth, CthNode, FragmentRef } from './types'

export function sessionKey(pkg: string) {
  return 'aruna.reader.v2:' + pkg
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function nonnegativeInteger(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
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
    p.key.id.length > 0 &&
    typeof p.label === 'string' &&
    typeof p.caption === 'string' &&
    typeof p.fingerprint === 'string' &&
    p.fingerprint.length > 0 &&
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
  let saved: unknown
  try {
    saved = JSON.parse(raw)
  } catch {
    return
  }
  if (!record(saved)) return
  const width = saved.width
  return {
    bookmarks: Array.isArray(saved.bookmarks) ? saved.bookmarks.filter(validPlace) : [],
    last: validPlace(saved.last) ? saved.last : undefined,
    tree: validTree(saved.tree) ? saved.tree : undefined,
    width:
      typeof width === 'number' && Number.isFinite(width)
        ? Math.max(DEFAULT_TREE_WIDTH, Math.min(MAX_TREE_WIDTH, width))
        : DEFAULT_TREE_WIDTH,
    collapsed: saved.collapsed === true,
    numbers: saved.numbers === true,
  }
}

interface StoredSession {
  status: 'saved' | 'missing' | 'damaged' | 'unavailable'
  session: Session
  legacy?: Session
}

// Только отсутствие v2 допускает перенос v1. Отказ чтения не означает,
// что в хранилище пусто и туда можно записать исходное состояние.
export function loadSession(pkg: string): StoredSession {
  const empty = { bookmarks: [], width: DEFAULT_TREE_WIDTH, collapsed: false, numbers: false }
  try {
    const raw = localStorage.getItem(sessionKey(pkg))
    if (raw !== null) {
      const session = decode(raw)
      return session ? { status: 'saved', session } : { status: 'damaged', session: empty }
    }
    const slash = pkg.lastIndexOf('/')
    const old = slash < 0 ? null : localStorage.getItem('aruna.reader.v1:' + pkg.slice(0, slash))
    return { status: 'missing', session: empty, legacy: old ? decode(old) : undefined }
  } catch {
    return { status: 'unavailable', session: empty }
  }
}

export function readSession(pkg: string): Session {
  return loadSession(pkg).session
}

// В v1 соседние издания делили один ключ. Одинаковый XML бывает в обеих Beta.
// Ширину и другие настройки общей записи не переносим.
export function legacyPlaces(old: Session, index: CatalogIndex) {
  // Индекс нужен только при массовом переносе старых ключей одной группы.
  // Одиночные переходы и сеансы v2 обходятся без него.
  const scans = new Map<CthNode, number>()
  const byLabel = new Map<CthNode, Map<string, FragmentRef[]>>()
  function candidates(group: CthNode, label: string) {
    let labels = byLabel.get(group)
    if (!labels) {
      const visits = (scans.get(group) ?? 0) + 1
      scans.set(group, visits)
      if (visits < 16) return group.fragments
      labels = new Map<string, FragmentRef[]>()
      for (const ref of group.fragments) {
        const bucket = labels.get(ref.label)
        if (bucket) bucket.push(ref)
        else labels.set(ref.label, [ref])
      }
      byLabel.set(group, labels)
    }
    return labels.get(label) ?? []
  }

  function migrate(place: Place): Place | undefined {
    const key = resolvePlace(index, place, candidates)
    if (!key) return
    // Только при переносе v1 сравниваем старый ключ без отпечатка записи.
    // Одного совпадения XML недостаточно: сборка и позиция тоже должны совпасть.
    if (key.id !== place.key.id && key.id.replace(/@[a-f0-9]{64}$/, '') !== place.key.id) return
    return { ...place, key }
  }
  const last = old.last && migrate(old.last)
  const bookmarks = old.bookmarks.map(migrate).filter((mark) => mark !== undefined)
  if (last || bookmarks.length) return { last, bookmarks }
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
