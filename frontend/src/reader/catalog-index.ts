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

// Как в HTML-описи, разделяем ячейки переводом строки и ищем по всему заголовку CTH.
// Свертка текста нужна только при первом запросе, а не при открытии читалки.
export function catalogSearch(tree: CthNode[]) {
  const all = tree.map((node) => ({ node, fragments: node.fragments }))
  const headers = tree.map(({ cth, name }) =>
    fold(`CTH ${cth}\n${name}\n${name.replace(/[ᵃ₀-₉]/g, (c) => c.normalize('NFKD'))}`),
  )
  const texts = new Map<CthNode, string[]>()
  const languages = new Map<CthNode, string[][]>()
  return (q: string): Group[] => {
    if (!q) return all
    // Hat без префикса исключает совпадения с названиями вроде Ḫattušili.
    const language = q === 'hat' ? q : q.startsWith('lang:') ? q.slice(5).trim() : ''
    const result: Group[] = []
    for (const [i, node] of tree.entries()) {
      let fragments = node.fragments
      if (language) {
        let codes = languages.get(node)
        if (!codes) {
          codes = fragments.map((f) => f.lang?.toLowerCase().split(', ') ?? [])
          languages.set(node, codes)
        }
        fragments = fragments.filter((_, j) => codes[j].includes(language))
      } else if (!headers[i].includes(q)) {
        let values = texts.get(node)
        if (!values) {
          values = fragments.map((f) =>
            fold(
              [
                f.label,
                f.detail,
                f.lang,
                f.corpus,
                [f.editor, ...f.editorAliases].join(' '),
                f.year,
              ].join('\n'),
            ),
          )
          texts.set(node, values)
        }
        fragments = fragments.filter((_, j) => values[j].includes(q))
      }
      if (fragments.length) result.push({ node, fragments })
    }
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
