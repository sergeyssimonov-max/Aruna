import { expect, it } from 'vitest'
import { CatalogIndex, catalogRows } from './catalog-index'
import { catalogSearch } from './catalog-search'
import { resolvePlace, type Place } from './session'
import type { CthNode } from './types'

const ref = {
  id: 'a',
  label: 'KBo 3.22',
  fingerprint: 'sha',
  lang: 'Hit, Hat',
  corpus: null,
  editor: 'Ḫattuša',
  editorAliases: ['Other'],
  year: '1997',
}
const tree: CthNode[] = [
  { cth: 1, name: 'Anitta', fragments: [ref, { ...ref, id: 'b', lang: null }] },
  { cth: 2, name: 'CTH₂', fragments: [{ ...ref, lang: 'Hit' }] },
]

it('восстанавливает точное место, не выбирая произвольный дубль после пересборки', () => {
  const index = new CatalogIndex(tree)
  const place: Place = {
    key: { cth: 1, id: 'b' },
    label: ref.label,
    fingerprint: 'sha',
    mode: 'both',
    caption: '',
    page: 0,
    line: 0,
    zoom: 1,
  }
  expect(index.find({ cth: 2, id: 'a' })).toBe(tree[1].fragments[0])
  expect(index.find({ cth: 3, id: 'a' })).toBeUndefined()
  for (const input of [tree, index]) {
    expect(resolvePlace(input, place)).toEqual(place.key)
    expect(resolvePlace(input, { ...place, key: { cth: 1, id: 'old' } })).toBeUndefined()
    expect(resolvePlace(input, { ...place, key: { cth: 2, id: 'old' } })).toEqual({
      cth: 2,
      id: 'a',
    })
    expect(resolvePlace(input, { ...place, fingerprint: 'other' })).toBeUndefined()
  }
})

it('сохраняет правила свертки, точного языка и совпадений заголовка', () => {
  const search = catalogSearch(tree)
  expect(search('hat')).toEqual([{ node: tree[0], fragments: [ref] }])
  expect(search('lang:hat')).toEqual([])
  expect(search('anitta')[0].fragments).toBe(tree[0].fragments)
  expect(search('cth2')[0].node.cth).toBe(2)
  for (const q of ['hattusa', 'other', '1997']) expect(search(q)).toEqual(search(''))
  expect(search('other1997')).toEqual([])
})

it('вычисляет видимые строки и закрепленный заголовок по границам групп', () => {
  const groups = catalogSearch(tree)('')
  const rows = catalogRows(groups, () => true)
  expect(rows.length).toBe(5)
  expect(rows.at(-1)).toBeUndefined()
  expect(rows.at(5)).toBeUndefined()
  expect(rows.position({ cth: 2, id: 'a' })).toBe(4)
  expect(rows.visible(2, 5, 0).map(({ index, row }) => [index, row.kind])).toEqual([
    [0, 'cth'],
    [2, 'frag'],
    [3, 'cth'],
    [4, 'frag'],
  ])
  const collapsed = catalogRows(groups, (cth) => cth === 2)
  expect(collapsed.position({ cth: 1, id: 'a' })).toBe(-1)
  expect(collapsed.at(2)).toMatchObject({ kind: 'frag', parent: 1 })
  expect(catalogRows([], () => true).visible(0, 0, -1)).toEqual([])
})

it('уточняет только обычные запросы и заново проверяет строки при смене заголовка', () => {
  const corpus = [
    ...tree,
    { cth: 12, name: 'Ḫattušili', fragments: [{ ...ref, lang: 'Hit', editor: null }] },
    { cth: 13, name: 'KBo', fragments: [ref, { ...ref, id: 'c', label: 'KUB 1.1' }] },
  ]
  const search = catalogSearch(corpus)
  for (const q of [
    'h',
    'ha',
    'hat',
    'hattu',
    'hat',
    'kbo',
    'kbo 3',
    'kbo 3.2',
    '3',
    '3.22',
    'zzz',
    'zzzz',
    '',
    'hat',
    'hattusili',
    'cth 12',
  ]) {
    expect(search(q)).toEqual(catalogSearch(corpus)(q))
  }
})

it('при уточнении пропускает исключенные рукописи, после очистки ищет заново', () => {
  let reads = 0
  const other = {
    ...ref,
    get label() {
      reads++
      return 'KUB 2.1'
    },
  }
  const lookup = catalogSearch([{ ...tree[0], fragments: [ref, other] }])
  expect(lookup('kbo')[0].fragments).toEqual([ref])
  expect(lookup('kbo 3')[0].fragments).toEqual([ref])
  expect(reads).toBe(1)
  lookup('')
  expect(lookup('kub')[0].fragments[0]).toBe(other)
})

it('сохраняет свертку и границы полей за пределами кеша повторяющихся значений', () => {
  const fragments = Array.from({ length: 300 }, (_, i) => ({ ...ref, detail: 'Вариант ' + i }))
  const last = {
    ...ref,
    label: 'Ḫaššu+',
    detail: 'Шар',
    editor: 'Šara',
    editorAliases: ['Ḫattuša'],
  }
  const lookup = catalogSearch([{ ...tree[0], fragments: [...fragments, last] }])
  for (const q of ['hassu+', 'шар', 'sara hattusa', 'вариант 299']) {
    expect(lookup(q)[0].fragments).toEqual([q === 'вариант 299' ? fragments[299] : last])
  }
  expect(lookup('hassu+шар')).toEqual([])
})

it('перечисляет подряд строки через границы раскрытых и свернутых групп', () => {
  const groups = catalogSearch([...tree, { ...tree[0], cth: '547.1' }])('')
  const rows = catalogRows(groups, (cth) => cth !== 2)
  for (let first = 0; first <= rows.length; first++) {
    for (let last = first; last <= rows.length; last++) {
      const expected = Array.from({ length: last - first }, (_, i) => first + i)
      if (first > 0) expected.unshift(0)
      expect(rows.visible(first, last, 0)).toEqual(
        expected.map((index) => ({ index, row: rows.at(index) })),
      )
    }
  }
})
