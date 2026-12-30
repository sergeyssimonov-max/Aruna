import type { CorpusLocation, CthNode, FragmentDoc, Page } from '../src/bindings'

// Берем эталоны у Rust отдельно от читалки. Дерево остается внутри WebKit.
async function referencePages() {
  return (await browser.tauri.execute(async ({ core }) => {
    const { package: pkg } = (await core.invoke('corpus_location')) as CorpusLocation
    const tree = (await core.invoke('corpus_tree', { pkg })) as CthNode[]
    const cases = [
      { cth: 1, label: 'KBo 3.22', index: 0 },
      { cth: 4, label: 'KUB 23.41+', index: 2 },
    ]
    const pages = []
    for (const { cth, label, index } of cases) {
      const row = tree.find((node) => node.cth === cth)?.fragments.find((f) => f.label === label)
      if (!row) throw new Error('В дереве нет ' + label)
      const doc = (await core.invoke('corpus_fragment', { pkg, cth, id: row.id })) as FragmentDoc
      pages.push({ label, index, page: doc.pages[index] })
    }
    return pages
  })) as { label: string; index: number; page: Page }[]
}

// Запись перехватываем только на время нажатия. Системный буфер не трогаем.
function copyAndRead() {
  return browser.execute(() => {
    const button = document.querySelector<HTMLButtonElement>('.page-copy')
    if (!button || button.disabled) throw new Error('Копирование недоступно')
    const written: string[] = []
    const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: async (text: string) => written.push(text) },
    })
    try {
      button.click()
    } finally {
      if (original) Object.defineProperty(navigator, 'clipboard', original)
      else Reflect.deleteProperty(navigator, 'clipboard')
    }
    const rendered = Array.from(document.querySelectorAll('.sheet .ink'), (el) => {
      const copy = el.cloneNode(true) as Element
      copy.querySelectorAll('button').forEach((b) => b.remove())
      return copy.textContent?.trim()
    })
    return { written, rendered: rendered.filter(Boolean).join('\n') }
  })
}

export async function checkReaderCopy() {
  for (const { label, index, page } of await referencePages()) {
    await $('input[type="search"]').setValue(label)
    await $(`.frag[title="${label}"]`).click()
    await expect($('.reader .title > span')).toHaveText(label)
    for (let i = 0; i < index; i++) await $('[aria-label="Следующая страница"]').click()
    if (label === 'KUB 23.41+') {
      await browser.execute(() => {
        const field = document.querySelector<HTMLElement>('.reading-field')!
        field.style.width = '400px'
        const zoom = document.querySelector<HTMLButtonElement>('[aria-label="Увеличить"]')!
        for (let i = 0; i < 10; i++) zoom.click()
      })
      await expect($('.reader .z')).toHaveText('200%')
      expect(page.lines.some((line) => line.cuneiform?.includes('▒▒𒉡𒌷𒄩𒀜𒌅𒅆'))).toBe(true)
    }
    for (const mode of ['Клинопись и транслитерация', 'Клинопись', 'Транслитерация']) {
      await $(`.modes [aria-label="${mode}"]`).click()
      const rows: string[] = []
      for (const line of page.lines) {
        // На эталонных сторонах нет сносок к знакам. Используем плоскую
        // клинопись Rust независимо от разбиения знаков при выводе.
        if (mode !== 'Транслитерация' && line.cuneiform) rows.push(line.cuneiform.trim())
        if (mode !== 'Клинопись') {
          const words = line.words.map((word) =>
            word
              .filter((part) => part.k !== 'note')
              .map((part) => part.t)
              .join(''),
          )
          rows.push(words.join(' ').trim())
        }
      }
      const expected = rows.filter(Boolean).join('\n')
      const { written, rendered } = await copyAndRead()
      expect(rendered).toBe(expected)
      expect(written).toEqual([expected])
      if (label === 'KUB 23.41+' && mode === 'Клинопись') {
        const wrapped = await browser.execute(() =>
          Array.from(document.querySelectorAll('.cu .ink')).some(
            (el) => el.textContent?.includes('▒▒𒉡') && el.getClientRects().length > 1,
          ),
        )
        expect(wrapped).toBe(true)
      }
      console.info(label, index + 1, mode, '– модель Rust, лист и копия совпали')
    }
  }
}
