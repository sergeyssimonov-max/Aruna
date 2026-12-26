import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Reader from './Reader.svelte'
import { wordRuns, visibleText } from './reading-text'
import type { FragmentDoc, Line } from './types'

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
  it('оставляет для центрирования только видимый текст без номеров и заглушек', async () => {
    const { container } = render(Reader, props)
    const layers = container.getElementsByClassName('ink')
    const text = () => Array.from(layers, (layer) => layer.textContent?.trim())
    expect(text()).toEqual(['𒀀𒉌', 'ḫa2a LUGAL⁎', 'nu'])
    await click('Клинопись')
    expect(text()).toEqual(['𒀀𒉌'])
    await click('Транслитерация')
    expect(text()).toEqual(['ḫa2a LUGAL⁎', 'nu'])
    await click('Следующая страница')
    expect(text()).toEqual(['ḫa-aš'])
  })

  it('разделяет клинопись и знаки утрат для переноса без изменения текста KUB 23.41+', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    const cuneiform = '▒▒𒉡𒌷𒄩𒀜𒌅𒅆'
    const lines = [{ n: 1, words: [], cuneiform }]
    const { container } = render(Reader, {
      ...props,
      doc: { ...doc, pages: [{ side: 'rev.', lines }] },
    })
    const runs = container.querySelectorAll('.cu .ink > span')
    expect(Array.from(runs, (run) => run.textContent)).toEqual(['▒▒', '𒉡𒌷𒄩𒀜𒌅𒅆'])
    await click('Копировать текст страницы')
    expect(writeText).toHaveBeenCalledWith(cuneiform)
  })

  it('одинаково определяет доступность копирования строки и страницы по разметке слоя', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    const lines: Line[] = [{ n: 1, words: [], cuneiform: null, cuParts: [{ k: 'syl', t: '𒀀▒𒉡' }] }]
    render(Reader, { ...props, doc: { ...doc, pages: [{ side: null, lines }] } })
    const page = 'Копировать текст страницы'
    const citation = 'Копировать цитату KUB 19.6+ · TLH, 1'
    for (const mode of ['Клинопись и транслитерация', 'Клинопись']) {
      await click(mode)
      expect(button(page)).toBeEnabled()
      expect(button(citation)).toBeEnabled()
      await click(page)
      expect(writeText).toHaveBeenLastCalledWith('𒀀▒𒉡')
      await click(citation)
      expect(writeText).toHaveBeenLastCalledWith('𒀀▒𒉡\nKUB 19.6+ · TLH, 1')
    }
    await click('Транслитерация')
    expect(button(page)).toBeDisabled()
    expect(button(citation)).toBeDisabled()
  })

  it('копирует только видимые слои текущей стороны и раскрытую сноску', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText } })
    const { container } = render(Reader, props)
    expect(screen.getByRole('heading')).toHaveTextContent('KUB 19.6+ · TLH')
    expect(container.querySelector('[data-k="sub"]')).toHaveTextContent('2')
    expect(container.querySelector('[data-k="sup"]')).toHaveTextContent('a')
    expect(screen.getByText('3′')).toBeVisible()
    const copy = 'Копировать текст страницы'
    expect(button(copy).parentElement).toHaveClass('page-actions')
    expect(button(copy).parentElement?.parentElement).toHaveClass('reading-field')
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

  it('не показывает поиск внутри рукописи и сохраняет перелистывание', async () => {
    render(Reader, props)
    expect(screen.queryByRole('button', { name: 'Поиск в рукописи' })).toBeNull()
    await fireEvent.keyDown(window, { key: 'f', metaKey: true })
    expect(screen.queryByRole('searchbox')).toBeNull()
    await click('Следующая страница')
    expect(screen.getByText('rev. · 2 / 2')).toBeVisible()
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

it('объединяет только соседний обычный текст, не изменяя модель рукописи', () => {
  const words: FragmentDoc['pages'][number]['lines'][number]['words'] = [
    [{ k: 'syl', t: 'nu' }],
    [
      { k: 'syl', t: 'ḫa-' },
      { k: 'syl', t: 'an' },
      { k: 'sub', t: '2' },
    ],
    [
      { k: 'det', t: 'D' },
      { k: 'sum', t: 'UTU' },
    ],
  ]
  const original = structuredClone(words)
  expect(wordRuns(words)).toEqual([
    { k: 'syl', t: 'nu ḫa-an' },
    { k: 'sub', t: '2' },
    { k: 'syl', t: ' ' },
    { k: 'det', t: 'D' },
    { k: 'sum', t: 'UTU' },
  ])
  expect(words).toEqual(original)
})

it('копирует всю длинную сторону без кнопок, сохраняя текст раскрытой сноски', () => {
  const scope = document.createElement('article')
  scope.style.height = '1px'
  scope.style.overflow = 'auto'
  scope.innerHTML =
    '<div class="preamble"><button>Примечание</button>(заголовок)</div>' +
    '<span class="cu">𒀀</span><span class="t">nu<button><span>⁎</span></button><span>(a<sup>b</sup>)</span> ḫa</span>'.repeat(
      250,
    )
  expect(visibleText(scope)).toBe('(заголовок)' + '\n𒀀\nnu(ab) ḫa'.repeat(250))
})
