import type { CatalogIndex } from './catalog-index'
import { resolvePlace } from './session'
import { legacyPlaces, loadSession } from './session-storage'

// Только после загрузки дерева можно проверить старые ключи. Отсутствие
// однозначного совпадения отличается от временного отказа при чтении XML.
export function planRestore(source: ReturnType<typeof loadSession>, lookup: CatalogIndex) {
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
