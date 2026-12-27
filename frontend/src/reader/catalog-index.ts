import type { CatalogGroup } from './catalog-search'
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

export type Row =
  | { kind: 'cth'; node: CthNode; open: boolean; shown: number }
  | { kind: 'frag'; node: CthNode; frag: FragmentRef; parent: number }

// Храним смещения заголовков. Строки рукописей создаем только для видимой части.
export function catalogRows(groups: CatalogGroup[], expanded: (cth: number) => boolean) {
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
