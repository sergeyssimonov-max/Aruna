import { fold } from './fold'
import type { CthNode, FragmentKey, FragmentRef } from './types'

// Дерево неизменно в пределах открытого пакета. Индексируем только посещенные группы.
export class CatalogIndex {
  private readonly groups = new Map<number, CthNode>()
  private readonly entries = new Map<number, Map<string, FragmentRef>>()

  constructor(tree: CthNode[]) {
    for (const node of tree) {
      if (!this.groups.has(node.cth)) this.groups.set(node.cth, node)
    }
  }

  group(cth: number) {
    return this.groups.get(cth)
  }

  find({ cth, id }: FragmentKey) {
    const group = this.group(cth)
    if (!group) return
    let index = this.entries.get(cth)
    if (!index) {
      index = new Map()
      for (const ref of group.fragments) {
        if (!index.has(ref.id)) index.set(ref.id, ref)
      }
      this.entries.set(cth, index)
    }
    return index.get(id)
  }
}

interface Group {
  node: CthNode
  fragments: FragmentRef[]
}

interface SearchGroup extends Group {
  header: string
}

// Для ASCII достаточно сменить регистр. Сиглы почти всегда уникальны,
// поэтому не сохраняем их вторую копию на весь срок жизни дерева.
function normalized(value: string) {
  return /[\u0080-\uffff]/.test(value) ? fold(value) : value.toLowerCase()
}

// Ввод однострочный. Каждое поле проверяем отдельно, варианты имени
// редактора образуют одну ячейку, как в HTML-описи.
function fragmentMatcher(query: string) {
  // Повторяются языки, редакторы, корпуса и годы. Кеш живет один запрос.
  const matches = new Map<string, boolean>()
  function field(value: string | null | undefined) {
    if (!value) return false
    const known = matches.get(value)
    if (known !== undefined) return known
    const hit = normalized(value).includes(query)
    if (matches.size < 256) matches.set(value, hit)
    return hit
  }
  return (ref: FragmentRef) =>
    normalized(ref.label).includes(query) ||
    field(ref.detail) ||
    field(ref.lang) ||
    field(ref.corpus) ||
    field(ref.editorAliases.length ? [ref.editor, ...ref.editorAliases].join(' ') : ref.editor) ||
    field(ref.year)
}

// Ищем код языка, исключая совпадения с названиями вроде Ḫattušili.
function hatticGroups(tree: CthNode[]): Group[] {
  const result: Group[] = []
  for (const node of tree) {
    const fragments = node.fragments.filter((ref) =>
      ref.lang?.toLowerCase().split(', ').includes('hat'),
    )
    if (fragments.length) result.push({ node, fragments })
  }
  return result
}

export function catalogSearch(tree: CthNode[]) {
  const all = tree.map((node) => ({ node, fragments: node.fragments }))
  const index: SearchGroup[] = tree.map((node) => {
    const { cth, name } = node
    const ascii = name.replace(/[ᵃ₀-₉]/g, (c) => c.normalize('NFKD'))
    return { node, fragments: node.fragments, header: fold(`CTH ${cth}\n${name}\n${ascii}`) }
  })
  let previous = ''
  let candidates = index
  let hattic: Group[] | undefined
  return (query: string): Group[] => {
    if (!query) {
      previous = ''
      candidates = index
      return all
    }
    // У Hat отдельный кеш. Продолжение ввода до Hattu снова ищет по всем полям.
    if (query === 'hat') {
      hattic ??= hatticGroups(tree)
      return hattic
    }

    const matches = fragmentMatcher(query)
    // Если новый заголовок совпал, он совпадал и с подстрокой.
    // Поэтому при уточнении достаточно прежних результатов даже внутри группы.
    const pool = previous && query.includes(previous) ? candidates : index
    const matched: SearchGroup[] = []
    const result: Group[] = []
    for (const group of pool) {
      const fragments = group.header.includes(query)
        ? group.fragments
        : group.fragments.filter(matches)
      if (fragments.length) {
        result.push({ node: group.node, fragments })
        matched.push({ node: group.node, header: group.header, fragments })
      }
    }
    previous = query
    candidates = matched
    return result
  }
}

export type Row =
  | { kind: 'cth'; node: CthNode; open: boolean; shown: number }
  | { kind: 'frag'; node: CthNode; frag: FragmentRef; parent: number }

// Храним смещения заголовков. Строки рукописей создаем только для видимой части.
export function catalogRows(groups: Group[], expanded: (cth: number) => boolean) {
  let length = 0
  const sections = groups.map(({ node, fragments }) => {
    const start = length
    const open = expanded(node.cth)
    length += 1 + (open ? fragments.length : 0)
    return { start, node, fragments, open }
  })
  function at(i: number): Row | undefined {
    if (i < 0 || i >= length) return
    let lo = 0,
      hi = sections.length
    while (lo + 1 < hi) {
      const mid = Math.floor((lo + hi) / 2)
      if (sections[mid].start <= i) lo = mid
      else hi = mid
    }
    const { start, node, fragments, open } = sections[lo]
    return start === i
      ? { kind: 'cth', node, open, shown: fragments.length }
      : { kind: 'frag', node, frag: fragments[i - start - 1], parent: start }
  }
  function position(key: FragmentKey | null) {
    if (!key) return -1
    const section = sections.find((s) => s.node.cth === key.cth && s.open)
    if (!section) return -1
    const i = section.fragments.findIndex((f) => f.id === key.id)
    return i < 0 ? -1 : section.start + 1 + i
  }
  function visible(first: number, last: number, pinned: number) {
    const out: { row: Row; index: number }[] = []
    function add(index: number) {
      const row = at(index)
      if (row) out.push({ row, index })
    }
    if (pinned >= 0 && pinned < first) add(pinned)
    for (let i = first; i < last; i++) add(i)
    return out
  }
  return { length, at, position, visible, hasOpen: sections.some((s) => s.open) }
}
