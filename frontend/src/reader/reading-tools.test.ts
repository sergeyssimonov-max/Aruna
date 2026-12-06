import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Reader from './Reader.svelte'
import { matches } from './reading-text'
import type { FragmentDoc } from './types'

const doc: FragmentDoc = {
  key: { cth: 76, id: 'run:76:0' },
  cth: 76,
  cthName: 'Test',
  label: 'KUB 19.6+',
  detail: 'TLH',
  pdf: false,
  meta: { editor: null, year: null, lang: 'Hit', corpus: 'TLH' },
  pages: [
    {
      side: 'obv.',
      lines: [
        {
          n: 2,
          cuneiform: '𒀀𒉌',
          words: [
            [
              { k: 'syl', t: 'ḫa' },
              { k: 'sub', t: '2' },
              { k: 'sup', t: 'a' },
            ],
            [
              { k: 'sum', t: 'LUGAL' },
              {
                k: 'note',
                t: 'Первый\nВторой',
                note: [[{ k: 'syl', t: 'Первый' }], [{ k: 'sup', t: 'Второй' }]],
              },
            ],
          ],
        },
        { n: null, label: '3′', cuneiform: null, words: [[{ k: 'syl', t: 'nu' }]] },
      ],
    },
    { side: 'rev.', lines: [{ n: null, cuneiform: null, words: [[{ k: 'syl', t: 'ḫa-aš' }]] }] },
  ],
}
const props = { doc, treeShown: true, ontree: vi.fn(), onpdf: vi.fn() }
const button = (name: string) => screen.getByRole('button', { name })
const click = (name: string) => userEvent.click(button(name))
beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      disconnect() {}
    },
  )
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

describe('Инструменты читалки', () => {
  it('копирует только видимые слои текущей стороны и раскрытую сноску', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    const { container } = render(Reader, props)
    expect(screen.getByRole('heading')).toHaveTextContent('KUB 19.6+ · TLH')
    expect(container.querySelector('[data-k="sub"]')).toHaveTextContent('2')
    expect(container.querySelector('[data-k="sup"]')).toHaveTextContent('a')
    expect(screen.getByText('3′')).toBeVisible()
    const copy = 'Копировать текст страницы'
    expect(button(copy).parentElement).toHaveClass('reading-field')
    await click(copy)
    expect(writeText).toHaveBeenLastCalledWith('𒀀𒉌\nḫa2a LUGAL\nnu')
    await click('Клинопись')
    expect(container.querySelector('.t')).toBeNull()
    expect(screen.getByLabelText('Клинопись отсутствует')).toBeVisible()
    await click(copy)
    expect(writeText).toHaveBeenLastCalledWith('𒀀𒉌')
    await click('Транслитерация')
    expect(container.querySelector('.cu')).toBeNull()
    await click(copy)
    expect(writeText).toHaveBeenLastCalledWith('ḫa2a LUGAL\nnu')
    await click('Примечание')
    await click(copy)
    expect(writeText).toHaveBeenLastCalledWith('ḫa2a LUGAL(Первый\nВторой)\nnu')
    await click('Копировать цитату KUB 19.6+ · TLH, obv. 3′')
    expect(writeText).toHaveBeenLastCalledWith('nu\nKUB 19.6+ · TLH, obv. 3′')
    await click('Следующая страница')
    await click(copy)
    expect(writeText).toHaveBeenLastCalledWith('ḫa-aš')
    await click('Клинопись')
    expect(button(copy)).toBeDisabled()
  })

  it('отделяет примечания к рукописи и к знаку от основного текста', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    const annotated: FragmentDoc = {
      ...doc,
      notes: [{ k: 'note', t: 'О рукописи' }],
      pages: [
        {
          side: 'obv.',
          lines: [
            {
              n: 1,
              words: [],
              cuneiform: '𒀀О знаке',
              cuParts: [
                { k: 'syl', t: '𒀀' },
                { k: 'note', t: 'О знаке' },
              ],
            },
          ],
        },
        doc.pages[1],
      ],
    }
    render(Reader, { ...props, doc: annotated })
    await click('Копировать текст страницы')
    expect(writeText).toHaveBeenLastCalledWith('𒀀')
    await click('Примечание к рукописи')
    await click('Примечание')
    await click('Копировать текст страницы')
    expect(writeText).toHaveBeenLastCalledWith('(О рукописи)\n𒀀(О знаке)')
    await click('Следующая страница')
    expect(screen.queryByText('Примечание к рукописи')).not.toBeInTheDocument()
  })

  it('находит слово по частям, сохраняет Unicode и различает диакритику по запросу', async () => {
    expect(matches(doc.pages, 'both', '𒉌', true)).toEqual([
      { page: 0, line: 0, layer: 'signs', start: 2, end: 4 },
    ])
    expect(matches(doc.pages, 'text', 'ha2a lug', false)).toHaveLength(1)
    expect(matches(doc.pages, 'signs', 'ḫa', false)).toHaveLength(0)
    const { container } = render(Reader, props)
    await click('Поиск в рукописи')
    const input = screen.getByRole('searchbox')
    await userEvent.type(input, 'ha')
    expect(container.querySelector('mark')).toHaveTextContent('ḫa')
    await click('Следующее совпадение')
    expect(screen.getByText('rev. · 2 / 2')).toBeVisible()
    await click('Точное совпадение')
    expect(container.querySelector('mark')).toBeNull()
    await fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('searchbox')).toBeNull()
  })

  it('прокручивает длинную сторону до перехода и обрабатывает масштаб с ⌘', async () => {
    const { container } = render(Reader, { ...props, allNumbers: true })
    const stage = container.querySelector('.pages')!
    expect(container.querySelector('.t')?.previousElementSibling).toHaveTextContent('2')
    Object.defineProperties(stage, { clientHeight: { value: 100 }, scrollHeight: { value: 190 } })
    await fireEvent.keyDown(window, { key: 'PageDown' })
    expect(stage.scrollTop).toBe(90)
    expect(screen.getByText('obv. · 1 / 2')).toBeVisible()
    await fireEvent.keyDown(window, { key: 'PageDown' })
    expect(screen.getByText('rev. · 2 / 2')).toBeVisible()
    await fireEvent.keyDown(window, { key: '+', metaKey: true })
    expect(screen.getByText('110%')).toBeVisible()
  })
})
