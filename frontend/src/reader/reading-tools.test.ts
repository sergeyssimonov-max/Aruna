import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Reader from './Reader.svelte'
import { pageText, wordRuns } from './reading-text'
import type { FragmentDoc, Line, Part } from './types'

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

function captureClipboard() {
  const writeText = vi.fn().mockResolvedValue(undefined)
  vi.stubGlobal('navigator', { clipboard: { writeText } })
  return writeText
}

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
  it('копирует страницу и цитату из данных рукописи даже при измененной верстке', async () => {
    const writeText = captureClipboard()
    const { container } = render(Reader, props)
    await click('Примечание')
    container.querySelector('.cu .ink')!.append('лишняя подпись')
    container.querySelector('.t')!.classList.remove('t')
    container.querySelector('.annotation')!.append('лишняя подпись')
    const text = '𒀀𒉌\nḫa2a LUGAL(Первый\nВторой)'
    await click('Копировать текст страницы')
    expect(writeText).toHaveBeenLastCalledWith(text + '\nnu')
    await click('Копировать цитату KUB 19.6+ · TLH, obv. 2')
    expect(writeText).toHaveBeenLastCalledWith(text + '\nKUB 19.6+ · TLH, obv. 2')
  })

  it.each([true, false])(
    'без Clipboard API убирает поле и возвращает фокус при результате copy = %s',
    async (success) => {
      vi.stubGlobal('navigator', {})
      const onfail = vi.fn()
      render(Reader, { ...props, onfail })
      const copy = button('Копировать текст страницы')
      copy.focus()
      const commands: [string, string][] = []
      const original = Object.getOwnPropertyDescriptor(document, 'execCommand')
      Object.defineProperty(document, 'execCommand', {
        configurable: true,
        value(command: string) {
          const field = document.querySelector('textarea')!
          field.focus()
          commands.push([command, field.value.slice(field.selectionStart, field.selectionEnd)])
          return success
        },
      })
      try {
        await fireEvent.click(copy)
        expect(commands).toEqual([['copy', '𒀀𒉌\nḫa2a LUGAL\nnu']])
        expect(document.querySelector('textarea')).toBeNull()
        expect(copy).toHaveFocus()
        expect(onfail).toHaveBeenCalledWith(
          success ? 'Текст скопирован.' : 'Не удалось скопировать текст.',
        )
      } finally {
        if (original) Object.defineProperty(document, 'execCommand', original)
        else Reflect.deleteProperty(document, 'execCommand')
      }
    },
  )

  it('не копирует один адрес вместо закрытой сноски и сбрасывает ее при смене слоя', async () => {
    const writeText = captureClipboard()
    const lines: Line[] = [{ n: 1, words: [[{ k: 'note', t: 'Сноска' }]], cuneiform: null }]
    render(Reader, { ...props, doc: { ...doc, pages: [{ side: null, lines }] } })
    const page = 'Копировать текст страницы'
    const citation = 'Копировать цитату KUB 19.6+ · TLH, 1'
    expect(button(citation)).toBeDisabled()
    expect(button(page)).toBeDisabled()
    await click('Примечание')
    await click(citation)
    expect(writeText).toHaveBeenLastCalledWith('(Сноска)\nKUB 19.6+ · TLH, 1')
    await click(page)
    expect(writeText).toHaveBeenLastCalledWith('(Сноска)')
    await click('Клинопись')
    await click('Клинопись и транслитерация')
    expect(button('Примечание')).toHaveAttribute('aria-expanded', 'false')
    expect(button(citation)).toBeDisabled()
    expect(button(page)).toBeDisabled()
  })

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

  it('учитывает раскрытие одной и той же сноски только в своей панели', async () => {
    const writeText = captureClipboard()
    render(Reader, props)
    render(Reader, { ...props, secondary: true, mode: 'text' })
    const [left, right] = screen.getAllByLabelText('Копировать текст страницы')
    const [note] = screen.getAllByLabelText('Примечание')
    await fireEvent.click(note)
    await fireEvent.click(right)
    expect(writeText).toHaveBeenLastCalledWith('ḫa2a LUGAL\nnu')
    await fireEvent.click(left)
    expect(writeText).toHaveBeenLastCalledWith('𒀀𒉌\nḫa2a LUGAL(Первый\nВторой)\nnu')
    await fireEvent.click(note)
    await fireEvent.click(left)
    expect(writeText).toHaveBeenLastCalledWith('𒀀𒉌\nḫa2a LUGAL\nnu')
  })

  it('разделяет клинопись и знаки утрат для переноса без изменения текста KUB 23.41+', async () => {
    const writeText = captureClipboard()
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
    const writeText = captureClipboard()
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
    const writeText = captureClipboard()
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

  it('копирует открытое примечание к рукописи даже на листе без клинописи', async () => {
    const writeText = captureClipboard()
    const annotated = {
      ...doc,
      notes: [{ k: 'note' as const, t: 'Введение' }],
      pages: [doc.pages[1]],
    }
    render(Reader, { ...props, mode: 'signs', doc: annotated })
    const page = 'Копировать текст страницы'
    const note = 'Примечание к рукописи'
    expect(button(page)).toBeDisabled()
    await click(note)
    expect(button(page)).toBeEnabled()
    expect(button('Копировать цитату KUB 19.6+ · TLH, rev.')).toBeDisabled()
    await click(page)
    expect(writeText).toHaveBeenCalledExactlyOnceWith('(Введение)')
    await click(note)
    expect(button(page)).toBeDisabled()
  })

  it('отделяет примечания к рукописи и к знаку от основного текста', async () => {
    const writeText = captureClipboard()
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
    await click('Предыдущая страница')
    await click('Копировать текст страницы')
    expect(writeText).toHaveBeenLastCalledWith('𒀀')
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

it('копирует всю длинную сторону из модели, включая заэкранные строки и раскрытые сноски', () => {
  const title: Part = { k: 'note', t: 'заголовок' }
  const note: Part = { k: 'note', t: 'ab' }
  const lines: Line[] = Array.from({ length: 250 }, (_, n) => ({
    n,
    cuneiform: '𒀀',
    words: [[{ k: 'syl', t: 'nu' }, note], [{ k: 'syl', t: 'ḫa' }]],
  }))
  const text = pageText({ side: 'obv.', lines }, 'both', new Set([title, note]), [title])
  expect(text).toBe('(заголовок)' + '\n𒀀\nnu(ab) ḫa'.repeat(250))
})
