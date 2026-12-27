/**
 * What the inventory's controls do, driven against a document in the shape the
 * Rust renderer writes.
 *
 * The script had no tests of its own while it was a hand-written file inside
 * the crate: what little held it were assertions in `cli/src/html.rs` that the
 * text `EDITOR_ALIASES` appeared somewhere in the page. Every bug named in the
 * comments of `filter.ts` — the ordinal being searched, the tally running into
 * the label, `ds` matching `CHDS` — was found by reading the corpus, and each
 * one has a test here now.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import documentHtml from '../../../cli/src/generated/document.html?raw'
import inventoryBodyHtml from '../../../cli/src/generated/inventory_body.html?raw'
import groupTableHtml from '../../../cli/src/generated/group_table.html?raw'
import groupHeadingHtml from '../../../cli/src/generated/group_heading.html?raw'
import manuscriptLinkHtml from '../../../cli/src/generated/manuscript_link.html?raw'
import manuscriptRowHtml from '../../../cli/src/generated/manuscript_row.html?raw'
import printCss from '../../../cli/src/generated/print.css?raw'
import { attachInventoryFilter } from './filter'

interface Row {
  siglum: string
  lang?: string
  corpus?: string
  editor?: string
  year?: string
}

/**
 * The document is built from the very artifacts the crate compiles in.
 *
 * This file used to write the markup out by hand, which made it a second
 * description of a table that already had one — the thing this project keeps
 * paying for. Since the markup moved to `Document.svelte` and its fragments,
 * the artifacts in `cli/src/generated/` are the shape the renderer writes, and
 * a test that says it drives "a document in the shape the renderer writes" can
 * simply use them. A fragment renamed, a cell reordered or a class dropped now
 * shows up here as a failing test rather than as a fixture quietly describing a
 * page that no longer exists.
 */
const artifact = (text: string) => text.replace(/\n+$/, '')

/**
 * `cli/src/html.rs`'s substitution, in the ten characters of it this needs.
 *
 * A callback rather than a replacement string: `$&` and its relatives mean
 * something to `String.replace`, and a siglum is allowed to contain them.
 */
const fill = (template: string, values: Record<string, string>) =>
  template.replace(/@@(\w+)@@/g, (hole: string, name: string) => values[name] ?? hole)

/** The document the renderer writes, with the rows a test asks for. */
function inventory(
  groups: { label: string; rows: Row[]; cthStatus?: string; cthTitle?: string }[],
): void {
  let n = 0
  const body = groups
    .map((group) => {
      const head = fill(artifact(groupHeadingHtml), {
        SPAN: '6',
        LABEL: group.label,
        // The catalogue title as `html.rs` writes it: already escaped, the
        // superscript the only markup.
        CTHSTATUS: group.cthStatus ?? 'exact',
        CTHTITLE: group.cthTitle ?? 'A title from the catalogue',
        COUNT: String(group.rows.length),
      })
      const rows = group.rows.map((row) => {
        n += 1
        return fill(artifact(manuscriptRowHtml), {
          NUMBER: String(n),
          TITLE: row.siglum,
          LANG: row.lang ?? 'Hit',
          CORPUS: row.corpus ?? 'HFR',
          EDITOR: row.editor ?? '—',
          YEAR: row.year ?? '2020',
        })
      })
      return fill(artifact(groupTableHtml), {
        LABEL: group.label,
        COLGROUP: '',
        THEAD: '',
        BODIES: fill(artifact(inventoryBodyHtml), {
          ROWS: [head, ...rows].join('\n'),
          HEADINGS: '',
        }),
      })
    })
    .join('\n')

  // The whole page, then the part of it a script sees. The stylesheet and the
  // script are left out — one is not read by anything here and the other is the
  // module under test, reached directly.
  const page = fill(artifact(documentHtml), {
    STYLE: '',
    SCRIPT: '',
    SOURCE: 'test',
    AUTHORS: '—',
    GENERATED: '',
    MANUSCRIPTS: String(n),
    GROUPS: String(groups.length),
    LEGEND: '',
    TABLES: body,
  })
  const main = page.slice(page.indexOf('<main>'), page.indexOf('</main>') + '</main>'.length)

  document.body.innerHTML = main
  document.body.className = ''
}

const search = () => document.getElementById('q') as HTMLInputElement
const hint = () => document.getElementById('hint') as HTMLElement
const foldAll = () => document.getElementById('fold-all') as HTMLButtonElement
const headings = () => Array.from(document.querySelectorAll<HTMLElement>('tr.group'))
const items = () =>
  Array.from(
    document.querySelectorAll<HTMLTableRowElement>('#inv tbody tr:not(.group):not(.print-columns)'),
  )
const shown = () => items().filter((tr) => !tr.closest('[hidden]'))

function type(query: string): void {
  search().value = query
  search().dispatchEvent(new Event('input'))
}

beforeEach(() => {
  document.body.innerHTML = ''
  document.body.className = ''
})

describe('the controls only appear once the script has run', () => {
  it('marks the document as filtered', () => {
    inventory([{ label: 'CTH 5', rows: [{ siglum: 'KBo 1.1' }] }])
    expect(document.body.classList.contains('filter-on')).toBe(false)
    attachInventoryFilter(document)
    expect(document.body.classList.contains('filter-on')).toBe(true)
  })

  it('does nothing to a document that has no table', () => {
    document.body.innerHTML = '<p>nothing here</p>'
    expect(() => attachInventoryFilter(document)).not.toThrow()
    expect(document.body.classList.contains('filter-on')).toBe(false)
  })
})

function inventoryWithTwoPrintSections() {
  inventory([{ label: 'CTH 547', rows: [{ siglum: '72_r' }, { siglum: '247_q' }] }])
  const table = document.querySelector('table')!
  const first = table.querySelector<HTMLTableRowElement>('.print-columns')!
  first.innerHTML = '<th scope="col">Editor</th>'
  const second = first.cloneNode(true) as HTMLTableRowElement
  table.createTBody().append(items()[1], second)
  attachInventoryFilter(document)
  return { table, first, second }
}

it('searches and folds documents across print sections without counting their headers', () => {
  inventoryWithTwoPrintSections()
  type('247_q')
  expect(hint().textContent).toBe('Match: 1')
  expect(shown().map((row) => row.cells[1].textContent)).toEqual(['247_q'])
  type('Editor')
  expect(hint().textContent).toBe('No matches')
  type('cth 547')
  expect(hint().textContent).toBe('Match: 2')
  foldAll().click()
  expect(shown()).toHaveLength(0)
  foldAll().click()
  expect(shown().map((row) => row.cells[1].textContent)).toEqual(['72_r', '247_q'])
})

it.each([false, true])(
  'prints headings beside visible manuscripts (WebKit sections: %s)',
  (webkit) => {
    const { table, first, second } = inventoryWithTwoPrintSections()

    // jsdom has no print medium. Exercise the actual print rules in both browser modes.
    const sheet = new CSSStyleSheet()
    sheet.replaceSync(printCss)
    const print = Array.from(sheet.cssRules).find(
      (rule): rule is CSSMediaRule =>
        rule instanceof CSSMediaRule && rule.conditionText === 'print',
    )!
    const rules = Array.from(print.cssRules).flatMap((rule) => {
      if (rule instanceof CSSSupportsRule) return webkit ? Array.from(rule.cssRules) : []
      return [rule]
    })
    const style = document.createElement('style')
    style.textContent = rules.map((rule) => rule.cssText).join('\n')
    document.head.append(style)
    try {
      const visible = () =>
        Object.entries({ table: table.tHead!, first, second })
          .filter(([, header]) => getComputedStyle(header).display !== 'none')
          .map(([name]) => name)
      expect(visible()).toEqual(webkit ? ['first', 'second'] : ['table'])
      type('247_q')
      expect(visible()).toEqual(webkit ? ['second'] : ['table'])
      foldAll().click()
      expect(visible()).toEqual([])
      foldAll().click()
      expect(visible()).toEqual(webkit ? ['second'] : ['table'])
    } finally {
      style.remove()
    }
  },
)

describe('search', () => {
  beforeEach(() => {
    inventory([
      {
        label: 'CTH 1',
        // The editor cell as the crate renders it: the name the document
        // wrote, and after it — hidden — the corpus's other spelling of the
        // same person. Which spellings those are is
        // `presentation::EDITOR_ALIASES`, and it is checked in Rust; what is
        // checked here is that a spelling written into the row is a spelling
        // the search reaches.
        rows: [
          { siglum: 'KBo 1.1', editor: 'DS<span hidden> Daniel Schwemer</span>', year: '2019' },
        ],
      },
      {
        label: 'CTH 16',
        rows: [
          { siglum: 'KUB 2.1', editor: 'Daniel Schwemer<span hidden> DS</span>', year: '2021' },
          { siglum: 'KUB 2.2', editor: 'FF<span hidden> Francesco Fuscagni</span>', year: '2021' },
        ],
      },
    ])
    attachInventoryFilter(document)
  })

  it('shows everything until something is typed', () => {
    expect(shown()).toHaveLength(3)
    expect(hint().textContent).toBe('')
  })

  it('keeps the rows a query reaches and hides the rest', () => {
    type('kub 2.1')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KUB 2.1'])
    expect(hint().textContent).toBe('Match: 1')
  })

  it('says so when nothing matches', () => {
    type('nothing at all')
    expect(shown()).toHaveLength(0)
    expect(hint().textContent).toBe('No matches')
  })

  it('hides a missed group once and refreshes its rows when a different query finds it', () => {
    const table = headings()[1].closest('table')!
    type('kub 2.1')
    const changes = new MutationObserver(() => {})
    changes.observe(table, { subtree: true, attributes: true, attributeFilter: ['hidden'] })
    try {
      type('kbo')
      type('kbo 1')
      expect(changes.takeRecords().map((entry) => entry.target)).toEqual([table])
      expect(table.hidden).toBe(true)
      type('kub 2.2')
      expect(shown().map((row) => row.cells[1].textContent)).toEqual(['KUB 2.2'])
      type('')
      expect(shown()).toHaveLength(3)
    } finally {
      changes.disconnect()
    }
  })

  it('applies fold changes made while a group was outside the results', () => {
    type('kub 2.1')
    type('kbo')
    foldAll().click()
    type('cth 16')
    expect(shown()).toHaveLength(0)
    expect(hint().textContent).toBe('Match: 2 · 0 shown')
    type('kbo')
    foldAll().click()
    type('')
    expect(shown()).toHaveLength(3)
    expect(headings()[1].querySelector('button')!.getAttribute('aria-expanded')).toBe('true')
  })

  it('a group whose label matches stands for all of its manuscripts', () => {
    type('cth 16')
    expect(shown()).toHaveLength(2)
    // And the group it is not, whose label only differs by the tally beside
    // it, stays shut: `CTH 1` with one manuscript reads `CTH 11` in its own
    // `textContent`.
    expect(headings().filter((tr) => !tr.closest('[hidden]'))).toHaveLength(1)
  })

  it('does not search the ordinal, which is typography', () => {
    type('3')
    // The third row is numbered 3 and says nothing else about the number.
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual([])
  })

  it('does not let a query run from one column into the next', () => {
    // `DS` ends the editor cell of row one and `2019` opens the year cell.
    type('ds2019')
    expect(shown()).toHaveLength(0)
  })

  it('reads a spelling the crate hid in the row, and finds the editor by it', () => {
    type('schwemer')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KBo 1.1', 'KUB 2.1'])
    type('ds')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KBo 1.1', 'KUB 2.1'])
  })

  it('invents no spelling of its own', () => {
    inventory([{ label: 'CTH 5', rows: [{ siglum: 'CHDS 1.1', editor: 'AB' }] }])
    attachInventoryFilter(document)
    type('daniel schwemer')
    // The siglum contains `ds`, and this row credits somebody else. The script
    // knows nothing about editors: it searches what the row says, and the row
    // says nothing about that person. Until 2026-09-06 it carried the list
    // itself and had to match it against the editor cell in full to keep `ds`
    // from catching all 1 059 `CHDS` sigla in the corpus.
    expect(shown()).toHaveLength(0)
  })
})

describe('folding', () => {
  beforeEach(() => {
    inventory([
      { label: 'CTH 1', rows: [{ siglum: 'KBo 1.1' }] },
      { label: 'CTH 2', rows: [{ siglum: 'KUB 2.1' }, { siglum: 'KUB 2.2' }] },
    ])
    attachInventoryFilter(document)
  })

  it('folds one group from its heading and opens it again', () => {
    const toggle = headings()[1].querySelector('.group-toggle') as HTMLButtonElement
    toggle.click()
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KBo 1.1'])
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(headings()[1].classList.contains('folded')).toBe(true)
    // The heading itself stays: a folded group still says how much is inside.
    expect(headings()[1].closest('[hidden]')).toBeNull()

    toggle.click()
    expect(shown()).toHaveLength(3)
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
  })

  it('folds everything from the toolbar, then opens everything', () => {
    expect(foldAll().textContent).toBe('Collapse fragments')
    foldAll().click()
    expect(shown()).toHaveLength(0)
    expect(foldAll().textContent).toBe('Expand fragments')
    expect(foldAll().getAttribute('aria-expanded')).toBe('false')

    foldAll().click()
    expect(shown()).toHaveLength(3)
    expect(foldAll().textContent).toBe('Collapse fragments')
  })

  it('shows column headings only for open groups visible in the search results', () => {
    const [first, second] = document.querySelectorAll('thead')
    const secondToggle = headings()[1].querySelector('button')!

    secondToggle.click()
    expect(first).toBeVisible()
    expect(second).not.toBeVisible()
    expect(secondToggle).toBeVisible()

    foldAll().click()
    expect(first).not.toBeVisible()
    expect(second).not.toBeVisible()
    type('kub')
    expect(second).not.toBeVisible()
    expect(secondToggle).toBeVisible()

    foldAll().click()
    expect(first).not.toBeVisible()
    expect(second).toBeVisible()
    type('')
    expect(first).toBeVisible()
    expect(second).toBeVisible()
  })

  it('places one screen heading above the list whenever any matching manuscript is open', () => {
    const tables = [...document.querySelectorAll('#inv > table')]
    const marked = () => [...document.querySelectorAll('#inv > table[data-screen-columns]')]
    expect(marked()).toEqual([tables[0]])
    headings()[0].querySelector('button')!.click()
    expect(marked()).toEqual([tables[0]])
    type('kub')
    expect(marked()).toEqual([tables[1]])
    foldAll().click()
    expect(marked()).toEqual([])
    foldAll().click()
    expect(marked()).toEqual([tables[1]])
    type('absent manuscript')
    expect(marked()).toEqual([])
    type('')
    expect(marked()).toEqual([tables[0]])
  })

  it('one press makes a mixture uniform', () => {
    ;(headings()[0].querySelector('.group-toggle') as HTMLButtonElement).click()
    expect(foldAll().textContent).toBe('Collapse fragments')
    foldAll().click()
    expect(shown()).toHaveLength(0)
  })

  it('counts what the query found and what is on screen when they differ', () => {
    foldAll().click()
    type('kub')
    expect(hint().textContent).toBe('Match: 2 · 0 shown')
    foldAll().click()
    expect(hint().textContent).toBe('Match: 2')
  })
})

describe('numbers in the hint', () => {
  /**
   * The inventory is English throughout, and its numbers are English too.
   *
   * `toLocaleString()` with no locale formats by the reader's machine, so the
   * same inventory said "Match: 1,234" on one and "Match: 1.234" or
   * "Match: 1 234" on the next. The stub stands in for a reader whose default is
   * German; a locale passed explicitly goes to the real implementation.
   */
  beforeEach(() => {
    vi.spyOn(Number.prototype, 'toLocaleString').mockImplementation(function (
      this: number,
      locales?: Intl.LocalesArgument,
      options?: Intl.NumberFormatOptions,
    ) {
      return new Intl.NumberFormat(locales ?? 'de-DE', options).format(this)
    })
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it("are grouped the English way whatever the reader's locale", () => {
    const rows = Array.from({ length: 1234 }, (_, i) => ({ siglum: `KBo ${i + 1}.1` }))
    inventory([{ label: 'CTH 1', rows }])
    attachInventoryFilter(document)

    type('kbo')

    expect(hint().textContent).toBe('Match: 1,234')
  })
})

describe('catalogue titles', () => {
  beforeEach(() => {
    inventory([
      {
        label: 'CTH 409',
        cthTitle: 'Rituals of Tunnawiya',
        rows: [{ siglum: 'KBo 21.1' }, { siglum: 'KUB 7.53' }],
      },
      {
        label: 'CTH 231',
        cthTitle: 'Lists of administrators (<sup>LÚ</sup>AGRIG) &amp; &lt;b&gt;',
        rows: [{ siglum: 'KUB 31.1' }],
      },
      {
        label: 'CTH 15',
        cthStatus: 'unassigned',
        cthTitle: 'unassigned in the CTH catalogue',
        rows: [{ siglum: 'KBo 3.1' }],
      },
    ])
    attachInventoryFilter(document)
  })

  const title = (i: number) => headings()[i].querySelector('.group-title') as HTMLElement

  it('sits in the heading between the number and the count', () => {
    const button = headings()[0].querySelector('.group-toggle') as HTMLElement
    expect(Array.from(button.children).map((el) => el.className)).toEqual([
      'chevron',
      'group-label',
      'group-title',
      'group-count',
    ])
    expect(title(0).textContent).toBe('Rituals of Tunnawiya')
    expect(title(0).dataset.cth).toBe('exact')
    expect(title(2).dataset.cth).toBe('unassigned')
  })

  it('keeps its superscript and nothing the catalogue could inject', () => {
    expect(title(1).querySelectorAll('sup')).toHaveLength(1)
    expect(title(1).querySelector('b')).toBeNull()
    expect(title(1).textContent).toBe('Lists of administrators (LÚAGRIG) & <b>')
  })

  it('leaves the search reading the number, as before', () => {
    type('cth 409')
    expect(shown()).toHaveLength(2)
    expect(headings().filter((tr) => !tr.closest('[hidden]'))).toHaveLength(1)
    // Since 2026-10-04 the title is searched as well (owner's decision): the
    // number still finds its group exactly as it did, and nothing else.
    type('cth 231')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KUB 31.1'])
    expect(headings().filter((tr) => !tr.closest('[hidden]'))).toHaveLength(1)
  })

  /** The labels of the headings left on screen. */
  const visibleGroups = () =>
    headings()
      .filter((tr) => !tr.closest('[hidden]'))
      .map((tr) => (tr.querySelector('.group-label') as HTMLElement).textContent)

  it('finds a group by a word of its title', () => {
    // Until 2026-10-04 this reached nothing: the heading was searched by its
    // number alone, and a reader looking for a text by name found no text.
    type('tunnawiya')
    expect(visibleGroups()).toEqual(['CTH 409'])
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KBo 21.1', 'KUB 7.53'])
  })

  it('finds a group by the whole of its title', () => {
    type('Rituals of Tunnawiya')
    expect(visibleGroups()).toEqual(['CTH 409'])
    expect(shown()).toHaveLength(2)
  })

  it('finds a group by a fragment of its title', () => {
    type('als of tunn')
    expect(visibleGroups()).toEqual(['CTH 409'])
  })

  it('finds a title in another case', () => {
    type('RITUALS')
    expect(visibleGroups()).toEqual(['CTH 409'])
  })

  it('reads a superscript in a title as its letters', () => {
    // `<sup>LÚ</sup>AGRIG` is text to the search, as it is to `textContent`:
    // the markup is not searched, what it holds is.
    for (const query of ['lú', 'agrig', 'lúagrig', 'administrators']) {
      type(query)
      expect(visibleGroups(), query).toEqual(['CTH 231'])
      expect(
        shown().map((tr) => tr.cells[1].textContent),
        query,
      ).toEqual(['KUB 31.1'])
    }
    type('sup')
    expect(visibleGroups()).toEqual([])
  })

  it('keeps the count out of what a heading is searched by', () => {
    // The tally sits right after the title, with nothing in between: were it
    // read with the title, `tunnawiya2` would find CTH 409 with its two
    // manuscripts.
    type('tunnawiya2')
    expect(visibleGroups()).toEqual([])
    // Nor does the number run into the title.
    type('409 rituals')
    expect(visibleGroups()).toEqual([])
  })

  it('leaves the heading a control that folds its group', () => {
    const toggle = headings()[0].querySelector('.group-toggle') as HTMLButtonElement
    toggle.click()
    expect(headings()[0].classList.contains('folded')).toBe(true)
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KUB 31.1', 'KBo 3.1'])
  })
})

it('finds catalogue indices in keyboard spelling and as printed', () => {
  inventory([
    { label: 'CTH 299', cthTitle: 'Sᵃ', rows: [{ siglum: 'HT 42' }] },
    {
      label: 'CTH 653',
      cthTitle: 'Fragments (<sup>LÚ.MEŠ</sup>UR.GI₇)',
      rows: [{ siglum: 'KBo 1.2' }],
    },
  ])
  attachInventoryFilter(document)
  for (const [query, siglum] of [
    ['Sa', 'HT 42'],
    ['Sᵃ', 'HT 42'],
    ['UR.GI7', 'KBo 1.2'],
    ['UR.GI₇', 'KBo 1.2'],
  ]) {
    type(query)
    expect(
      shown().map((tr) => tr.cells[1].textContent),
      query,
    ).toEqual([siglum])
  }
})

describe('diacritics', () => {
  // `Ḫattušili` written decomposed: H and U+032E, s and U+030C. A document can
  // carry either form, and so can what a reader types.
  const decomposed = 'Annals of Ḫattušili I'.normalize('NFD')

  beforeEach(() => {
    inventory([
      { label: 'CTH 4', cthTitle: 'Annals of Ḫattušili I', rows: [{ siglum: 'KBo 3.1' }] },
      { label: 'CTH 40', cthTitle: 'Deeds of Šuppiluliuma I', rows: [{ siglum: 'KBo 5.6' }] },
      { label: 'CTH 409', cthTitle: 'Rituals of Tunnawiya', rows: [{ siglum: 'KUB 7.53' }] },
      {
        label: 'CTH 231',
        cthTitle: 'Lists of administrators (<sup>LÚ</sup>AGRIG)',
        rows: [{ siglum: 'KUB 31.1' }],
      },
      { label: 'CTH 6', cthTitle: decomposed, rows: [{ siglum: 'KBo 3.6' }] },
      {
        // Every field of a row and of a heading carries a mark here, so that
        // each one is shown to be folded: the label, the note a status without
        // a title gets, the siglum, the language, the corpus, the editor and
        // the editor's other spelling, written out of sight.
        label: 'Ḫurri 1',
        cthStatus: 'unassigned',
        cthTitle: 'unāssigned in the CTH catalogue',
        rows: [
          {
            siglum: 'Çorum 12',
            lang: 'Lūw',
            corpus: 'Ğazi',
            editor: 'Ayşe<span hidden> Görke</span>',
            year: '2021',
          },
        ],
      },
    ])
    attachInventoryFilter(document)
  })

  const visibleGroups = () =>
    headings()
      .filter((tr) => !tr.closest('[hidden]'))
      .map((tr) => (tr.querySelector('.group-label') as HTMLElement).textContent)

  it('finds Ḫattušili written without its marks, in any case', () => {
    for (const query of ['hattusili', 'Hattusili', 'HATTUSILI']) {
      type(query)
      expect(visibleGroups(), query).toEqual(['CTH 4', 'CTH 6'])
    }
  })

  it('gives the marked and the bare spelling the same answer', () => {
    type('hattusili')
    const bare = visibleGroups()
    for (const query of ['Ḫattušili', 'ḫattušili']) {
      type(query)
      expect(visibleGroups(), query).toEqual(bare)
    }
  })

  it('takes a spelling that marks only some of its letters', () => {
    for (const query of ['ḫattusili', 'hattušili']) {
      type(query)
      expect(visibleGroups(), query).toEqual(['CTH 4', 'CTH 6'])
    }
  })

  it('reads a composed and a decomposed form alike, in the text and in the query', () => {
    // CTH 6 holds the decomposed text, CTH 4 the composed one.
    type('ḫattušili'.normalize('NFC'))
    expect(visibleGroups()).toEqual(['CTH 4', 'CTH 6'])
    type('ḫattušili'.normalize('NFD'))
    expect(visibleGroups()).toEqual(['CTH 4', 'CTH 6'])
  })

  it('finds a fragment inside a word and a word after a superscript', () => {
    type('ttusil')
    expect(visibleGroups()).toEqual(['CTH 4', 'CTH 6'])
    type('suppiluliuma')
    expect(visibleGroups()).toEqual(['CTH 40'])
    type('administrators (luagrig)')
    expect(visibleGroups()).toEqual(['CTH 231'])
    type('luagrig')
    expect(visibleGroups()).toEqual(['CTH 231'])
  })

  it('does not take another letter for a mark', () => {
    type('hatusili')
    expect(visibleGroups()).toEqual([])
  })

  it('leaves the number searched as it was', () => {
    type('cth 4')
    expect(visibleGroups()).toEqual(['CTH 4', 'CTH 40', 'CTH 409'])
  })

  it('keeps the count out of what a heading is searched by', () => {
    type('hattusili i1')
    expect(visibleGroups()).toEqual([])
  })

  it('folds every field of a heading', () => {
    type('hurri 1')
    expect(visibleGroups()).toEqual(['Ḫurri 1'])
    type('unassigned in')
    expect(visibleGroups()).toEqual(['Ḫurri 1'])
  })

  it('folds every field of a row', () => {
    for (const query of ['corum 12', 'luw', 'gazi', 'ayse', 'gorke']) {
      type(query)
      expect(
        shown().map((tr) => tr.cells[1].textContent),
        query,
      ).toEqual(['Çorum 12'])
    }
    // The year has nothing to fold, and is still found.
    type('2021')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['Çorum 12'])
  })
})

describe('the other spellings of an editor', () => {
  // `Ayşe Sev` written decomposed: s and U+0327.
  const decomposed = 'Ayşe Sev'.normalize('NFD')

  beforeEach(() => {
    inventory([
      {
        label: 'CTH 7',
        rows: [
          // The visible spelling carries no mark, the one written out of sight
          // does. No row of the corpus has this shape on 2026-10-04 – every
          // other spelling in `presentation::EDITOR_ALIASES` is ASCII – so the
          // names are made up; Oğuz Soysal is the corpus's own editor with a
          // mark, who has no other spelling there.
          { siglum: 'KBo 7.1', editor: 'O. S.<span hidden> Oğuz Soysal</span>' },
          // The shape of a real row of the corpus: Andrey and Andrei Shatskov.
          { siglum: 'KBo 7.2', editor: 'Andrey Shatskov<span hidden> Andrei Shatskov</span>' },
          { siglum: 'KBo 7.3', editor: 'Bob' },
          { siglum: 'KBo 7.4', editor: `A. S.<span hidden> ${decomposed}</span>` },
        ],
      },
    ])
    attachInventoryFilter(document)
  })

  const sigla = () => shown().map((tr) => tr.cells[1].textContent)

  it('finds a row by a hidden spelling typed without its marks', () => {
    type('oguz soysal')
    expect(sigla()).toEqual(['KBo 7.1'])
  })

  it('gives the hidden spelling with its marks the same answer', () => {
    type('oguz soysal')
    const bare = sigla()
    type('Oğuz Soysal')
    expect(sigla()).toEqual(bare)
  })

  it('still finds a row by its visible spelling', () => {
    type('o. s.')
    expect(sigla()).toEqual(['KBo 7.1'])
    type('andrei shatskov')
    expect(sigla()).toEqual(['KBo 7.2'])
  })

  it('does not take another letter for a mark in a hidden spelling', () => {
    type('oguz soysai')
    expect(sigla()).toEqual([])
  })

  it('reads a hidden spelling the same in NFC and NFD', () => {
    for (const query of ['ayşe sev'.normalize('NFC'), 'ayşe sev'.normalize('NFD'), 'ayse sev']) {
      type(query)
      expect(sigla(), query).toEqual(['KBo 7.4'])
    }
  })

  it('does not lend a row another row’s hidden spelling', () => {
    // KBo 7.3 has no other spelling: a query only KBo 7.1 hides leaves it out.
    type('soysal')
    expect(sigla()).toEqual(['KBo 7.1'])
  })
})

describe('marks in a siglum', () => {
  beforeEach(() => {
    inventory([
      {
        label: 'CTH 8',
        rows: [
          // As in the corpus: İ is U+0130, and München is written composed in
          // some rows and decomposed in others.
          { siglum: 'İzmir 1274' },
          { siglum: 'München 1'.normalize('NFD') },
          { siglum: 'München 3'.normalize('NFC') },
        ],
      },
    ])
    attachInventoryFilter(document)
  })

  const sigla = () => shown().map((tr) => tr.cells[1].textContent)

  it('reads İ as i', () => {
    for (const query of ['izmir', 'İzmir', 'İZMİR']) {
      type(query)
      expect(sigla(), query).toEqual(['İzmir 1274'])
    }
  })

  it('finds a siglum in either form by either form', () => {
    for (const query of ['münchen'.normalize('NFC'), 'münchen'.normalize('NFD'), 'munchen']) {
      type(query)
      expect(sigla(), query).toHaveLength(2)
    }
  })
})

/**
 * The one link a name carries in a package's inventory: at the manuscript's
 * PDF, or at its XML where no PDF was built (owner's decision of 2026-10-19).
 * The row's text is the name, so the search reads what it read before, and the
 * word `PDF` is no longer in any row: there is no second link named so.
 */
describe('a name linked at its PDF', () => {
  const link = (href: string, title: string) =>
    fill(artifact(manuscriptLinkHtml), { HREF: href, TITLE: title })

  beforeEach(() => {
    inventory([
      {
        label: 'CTH 5',
        rows: [
          { siglum: link('./CTH%205/KBo%201.1.pdf', 'KBo 1.1') },
          { siglum: link('./CTH%205/KBo%201.2.xml', 'KBo 1.2') },
        ],
      },
    ])
    attachInventoryFilter(document)
  })

  it('is not found by «pdf», which is in its address and not in its text', () => {
    type('pdf')
    expect(shown()).toHaveLength(0)
    expect(hint().textContent).toBe('No matches')
  })

  it('is found by its name, as before', () => {
    type('kbo 1.1')
    expect(shown().map((tr) => tr.cells[1].textContent)).toEqual(['KBo 1.1'])
    expect(shown()[0].querySelector('a')?.getAttribute('href')).toBe('./CTH%205/KBo%201.1.pdf')
  })
})
