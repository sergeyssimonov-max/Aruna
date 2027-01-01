import type { CatalogIndex } from './catalog-index'
import { resolvePlace, type Place, type Session } from './session'
import type { StoredSession } from './session-storage'
import type { CthNode, FragmentRef } from './types'

// Только после загрузки дерева можно проверить старые ключи. Отсутствие
// однозначного совпадения отличается от временного отказа при чтении XML.
export function planRestore(source: StoredSession, lookup: CatalogIndex) {
  const migrated = source.legacy && legacyPlaces(source.legacy, lookup)
  const { last, bookmarks } = migrated ?? source.session
  const key = last && resolvePlace(lookup, last)
  const forgotten = Boolean(last && !key)
  return {
    bookmarks,
    target: last && key ? { place: last, key } : undefined,
    forgotten,
    persist: Boolean(migrated) || forgotten,
  }
}

// В v1 соседние издания делили ключ хранилища. Переносим только проверенные
// места чтения. Настройки окна и состояние дерева принадлежат конкретному изданию.
export function legacyPlaces(old: Session, index: CatalogIndex) {
  const candidates = legacyCandidates()

  function migrate(place: Place): Place | undefined {
    const key = resolvePlace(index, place, candidates)
    if (!key) return
    // В обеих Beta встречается одинаковый XML. Даже у старого ключа без
    // отпечатка записи должны совпасть сборка, группа и позиция в ней.
    if (key.id !== place.key.id && key.id.replace(/@[a-f0-9]{64}$/, '') !== place.key.id) return
    return { ...place, key }
  }

  const last = old.last && migrate(old.last)
  const bookmarks = old.bookmarks.map(migrate).filter((mark) => mark !== undefined)
  if (last || bookmarks.length) return { last, bookmarks }
}

const INDEX_ON_VISIT = 16

// Индекс по сигле живет только во время переноса. Для редких обращений
// к группе дешевле отдать resolvePlace весь список без построения индекса.
function legacyCandidates() {
  const scans = new Map<CthNode, number>()
  const byLabel = new Map<CthNode, Map<string, FragmentRef[]>>()
  return (group: CthNode, label: string) => {
    const labels = byLabel.get(group)
    if (labels) return labels.get(label) ?? []

    const visits = (scans.get(group) ?? 0) + 1
    scans.set(group, visits)
    if (visits < INDEX_ON_VISIT) return group.fragments

    const index = new Map<string, FragmentRef[]>()
    for (const ref of group.fragments) {
      const bucket = index.get(ref.label)
      if (bucket) bucket.push(ref)
      else index.set(ref.label, [ref])
    }
    byLabel.set(group, index)
    return index.get(label) ?? []
  }
}
