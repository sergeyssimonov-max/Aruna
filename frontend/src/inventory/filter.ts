// В автономной описи уже есть все строки. Индекс читаем один раз из HTML,
// затем управляем видимостью таблиц, сохраняя исходный порядок и ссылки.
import { fold, searchHeading, searchQuery } from '../search-text'

interface Group {
  table: HTMLTableElement
  heading: HTMLTableRowElement
  title: string
  rows: HTMLTableRowElement[]
  texts: string[]
  folded: boolean
  matches: number
}

function rowText(row: HTMLTableRowElement): string {
  const fields: string[] = []
  for (const cell of row.cells) {
    // Порядковый номер меняется между изданиями и может совпасть с годом.
    // textContent включает скрытые варианты имени редактора из Rust.
    if (!cell.matches('.num')) fields.push(cell.textContent ?? '')
  }
  return fold(fields.join('\n'))
}

function indexGroups(inventory: HTMLElement): Group[] {
  const groups: Group[] = []
  for (const table of inventory.querySelectorAll('table')) {
    // У одной группы может быть несколько печатных секций tbody.
    const rows = Array.from(
      table.querySelectorAll<HTMLTableRowElement>('tbody > tr:not(.print-columns)'),
    )
    const heading = rows.shift()
    if (!heading) continue

    // Счетчик в заголовке нельзя склеивать с номером CTH.
    const label = heading.querySelector('.group-label')
    const title = heading.querySelector('.group-title')?.textContent ?? ''
    groups.push({
      table,
      heading,
      title: label
        ? searchHeading(label.textContent ?? '', title)
        : fold(heading.textContent ?? ''),
      rows,
      texts: rows.map(rowText),
      folded: false,
      matches: rows.length,
    })
  }
  return groups
}

function filterGroup(group: Group, query: string): void {
  // При совпадении заголовка подходят все рукописи. Для группы без
  // совпадений достаточно скрыть таблицу, не меняя тысячи отдельных строк.
  const wholeGroup = !query || group.title.includes(query)
  const hits = wholeGroup ? null : group.texts.map((text) => text.includes(query))
  if (hits && !hits.includes(true)) {
    group.matches = 0
    if (!group.table.hidden) group.table.hidden = true
    return
  }

  // К моменту возврата группы могли измениться и запрос, и состояние кнопки.
  // Сначала синхронизируем строки, только затем показываем таблицу.
  let matches = 0
  for (let i = 0; i < group.rows.length; i++) {
    const row = group.rows[i]
    const hit = !hits || hits[i]
    const hidden = group.folded || !hit
    if (row.hidden !== hidden) row.hidden = hidden
    if (hit) matches++
  }
  group.matches = matches
  if (group.table.hidden) group.table.hidden = false
}

function setFolded(group: Group, folded: boolean, query: string): void {
  if (group.folded === folded) return
  group.folded = folded
  if (group.table.tHead) group.table.tHead.hidden = folded
  group.heading.classList.toggle('folded', folded)
  group.heading.querySelector('.group-toggle')?.setAttribute('aria-expanded', String(!folded))
  if (group.matches) filterGroup(group, query)
}

function searchHint(query: string, matches: number, shown: number): string {
  if (!query) return ''
  if (!matches) return 'No matches'
  const total = 'Match: ' + matches.toLocaleString('en-US')
  return shown === matches ? total : total + ' · ' + shown.toLocaleString('en-US') + ' shown'
}

export function attachInventoryFilter(doc: Document): void {
  const input = doc.querySelector<HTMLInputElement>('#q')
  const inventory = doc.getElementById('inv')
  if (!input || !inventory) return

  const groups = indexGroups(inventory)
  const hint = doc.getElementById('hint')
  const foldAll = doc.getElementById('fold-all')
  let query = ''
  let columnTable: HTMLTableElement | undefined

  const anyOpen = () => groups.some((group) => !group.folded)

  function syncControls() {
    let matches = 0
    let shown = 0
    let first: HTMLTableElement | undefined
    for (const group of groups) {
      if (!group.matches) continue
      first ??= group.table
      matches += group.matches
      if (!group.folded) shown += group.matches
    }

    // Первая группа может быть свернута, даже когда дальше видны рукописи.
    const columns = shown ? first : undefined
    if (columns !== columnTable) {
      columnTable?.removeAttribute('data-screen-columns')
      columns?.setAttribute('data-screen-columns', '')
      columnTable = columns
    }
    if (hint) hint.textContent = searchHint(query, matches, shown)
    if (foldAll) {
      const open = anyOpen()
      foldAll.textContent = open ? 'Collapse fragments' : 'Expand fragments'
      foldAll.setAttribute('aria-expanded', String(open))
    }
  }

  function search(value: string) {
    const next = searchQuery(value)
    if (next !== query) {
      query = next
      for (const group of groups) filterGroup(group, query)
    }
    syncControls()
  }

  input.addEventListener('input', () => search(input.value))

  foldAll?.addEventListener('click', () => {
    const collapse = anyOpen()
    for (const group of groups) setFolded(group, collapse, query)
    syncControls()
  })

  inventory.addEventListener('click', (event) => {
    if (!(event.target instanceof Element)) return
    const heading = event.target.closest('.group-toggle')?.closest('tr')
    if (!heading) return
    const group = groups.find((candidate) => candidate.heading === heading)
    if (!group) return
    setFolded(group, !group.folded, query)
    syncControls()
  })

  // Без скрипта остается полностью раскрытая опись без панели управления.
  search(input.value)
  doc.body.classList.add('filter-on')
}
