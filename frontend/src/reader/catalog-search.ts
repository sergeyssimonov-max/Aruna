import { fold, searchHeading } from '../search-text'
import type { CthNode, FragmentRef } from './types'

export interface CatalogGroup {
  node: CthNode
  fragments: FragmentRef[]
}

const FIELD_CACHE_LIMIT = 256

// Кеш повторяющихся значений живет один запрос. Сиглы почти всегда
// уникальны, а варианты имени редактора составляют одно поле.
function fragmentMatcher(query: string) {
  const matches = new Map<string, boolean>()
  function field(value: string | null | undefined) {
    if (!value) return false
    const known = matches.get(value)
    if (known !== undefined) return known
    const hit = fold(value).includes(query)
    if (matches.size < FIELD_CACHE_LIMIT) matches.set(value, hit)
    return hit
  }

  return (ref: FragmentRef) =>
    fold(ref.label).includes(query) ||
    field(ref.detail) ||
    field(ref.lang) ||
    field(ref.corpus) ||
    field(ref.editorAliases.length ? [ref.editor, ...ref.editorAliases].join(' ') : ref.editor) ||
    field(ref.year)
}

function hasHattic(ref: FragmentRef) {
  return ref.lang?.toLowerCase().split(', ').includes('hat') ?? false
}

// Заголовки индексируются один раз на дерево. Для уточнения достаточно
// прежней выдачи: если совпал заголовок, раньше он тоже совпадал целиком.
export function catalogSearch(tree: CthNode[]) {
  const headings = new Map<CthNode, string>()
  const all = tree.map((node) => {
    headings.set(node, searchHeading(`CTH ${node.cth}`, node.name))
    return { node, fragments: node.fragments }
  })

  let previous: { query: string; groups: CatalogGroup[] } | undefined
  let hattic: CatalogGroup[] | undefined

  function select(
    groups: CatalogGroup[],
    matches: (ref: FragmentRef) => boolean,
    titleQuery?: string,
  ): CatalogGroup[] {
    const result: CatalogGroup[] = []
    for (const { node, fragments } of groups) {
      const wholeGroup = titleQuery && headings.get(node)?.includes(titleQuery)
      const found = wholeGroup ? fragments : fragments.filter(matches)
      if (found.length) result.push({ node, fragments: found })
    }
    return result
  }

  return (query: string): CatalogGroup[] => {
    if (!query) {
      previous = undefined
      return all
    }
    // Hat – код языка. Его выдача не ограничивает продолжение ввода до Hattu.
    if (query === 'hat') {
      hattic ??= select(all, hasHattic)
      return hattic
    }
    if (previous?.query === query) return previous.groups
    const pool = previous && query.includes(previous.query) ? previous.groups : all
    const groups = select(pool, fragmentMatcher(query), query)
    previous = { query, groups }
    return groups
  }
}
