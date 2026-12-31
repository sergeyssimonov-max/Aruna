import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { tick } from 'svelte'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Reader from './Reader.svelte'
import ReaderScreen from './ReaderScreen.svelte'
import Tree from './Tree.svelte'
import { Panels } from './panels.svelte'
import type { Place } from './session'
import { readSession, sessionKey } from './session-storage'
import type { CthNode, FragmentDoc, FragmentRef, ReaderAction, ReaderApi, WindowApi } from './types'

// jsdom не измеряет дерево и лист. Каждый тест получает своего наблюдателя.
const disconnect = vi.fn()
beforeEach(() => {
  localStorage.clear()
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect = disconnect
    },
  )
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
})

const doc = (pdf = true): FragmentDoc => ({
  key: { cth: 1, id: 'KBo 3.22' },
  label: 'KBo 3.22',
  cth: 1,
  cthName: 'Proclamation of Anitta',
  pdf,
  meta: { lang: 'Hit', corpus: 'KBo 3', editor: null, year: '1974' },
  pages: [
    {
      side: 'Vs.',
      lines: [
        {
          n: 1,
          cuneiform: '𒀀𒉌',
          words: [[{ t: 'a-ni-it-ta-aš', k: 'syl' }], [{ t: 'LUGAL', k: 'sum' }]],
        },
      ],
    },
    { side: 'Rs.', lines: [{ n: 1, cuneiform: null, words: [[{ t: 'LUGAL', k: 'sum' }]] }] },
  ],
})

const frag = (id: string, over: Partial<FragmentRef> = {}): FragmentRef => ({
  id,
  label: id,
  lang: null,
  corpus: null,
  editor: null,
  year: null,
  editorAliases: [],
  ...over,
})

const cths: CthNode[] = [
  {
    cth: 1,
    name: 'Proclamation of Anitta',
    fragments: [
      frag('KBo 3.22', {
        lang: 'Hit',
        corpus: 'KBo 3',
        editor: 'Neu',
        editorAliases: ['Neu, E.'],
        year: '1974',
      }),
    ],
  },
  {
    cth: 81,
    name: 'Apology of Ḫattušili III',
    fragments: [frag('KUB 1.1', { lang: 'Akk', corpus: 'KUB 1', editor: 'Götze', year: '1921' })],
  },
]

describe('Tree', () => {
  it('переводит фокус из поиска в дерево и открывает рукопись с клавиатуры', async () => {
    const onselect = vi.fn()
    render(Tree, { tree: cths, selected: null, onselect })
    screen.getByRole('searchbox').focus()
    await userEvent.keyboard('{ArrowDown}')
    const group = screen.getByRole('treeitem', { name: /CTH 1 / })
    expect(group).toHaveFocus()
    await userEvent.keyboard('{ArrowRight}{ArrowDown}{Enter}')
    expect(onselect).toHaveBeenCalledWith({ cth: 1, id: 'KBo 3.22' })
    await userEvent.keyboard('{End}')
    expect(screen.getByRole('treeitem', { name: /CTH 81 / })).toHaveFocus()
    await userEvent.keyboard('{ArrowUp}{Home}{ArrowLeft}')
    expect(group).toHaveFocus()
    expect(group).toHaveAttribute('aria-expanded', 'false')
  })

  it('держит в DOM только окно строк, а не весь корпус', async () => {
    const big: CthNode = {
      cth: 470,
      name: 'Ritual fragments',
      fragments: Array.from({ length: 5000 }, (_, i) => frag(`f${i}`, { label: `KUB ${i}` })),
    }
    render(Tree, { tree: [big], selected: null, onselect: vi.fn() })
    await userEvent.click(screen.getByText('CTH 470'))
    expect(screen.getAllByRole('treeitem').length).toBeLessThan(40)
    const viewport = screen.getByRole('tree')
    await fireEvent.scroll(viewport, { target: { scrollTop: 32 * 2500 } })
    const stops = viewport.querySelectorAll('[tabindex="0"]')
    expect(stops).toHaveLength(1)
    expect(stops[0]).toHaveAttribute('data-index', '2500')
  })

  it('ищет по названию CTH без учета диакритики', async () => {
    render(Tree, { tree: cths, selected: null, onselect: vi.fn() })
    await userEvent.type(screen.getByRole('searchbox'), 'hattusili')
    expect(screen.getByText('CTH 81')).toBeInTheDocument()
    expect(screen.queryByText('CTH 1')).not.toBeInTheDocument()
  })

  it('ищет по всем атрибутам: sigla, lang, corpus, editor, его написаниям и году', async () => {
    render(Tree, { tree: cths, selected: null, onselect: vi.fn() })
    const box = screen.getByRole('searchbox')
    for (const [q, hit, miss] of [
      ['kub 1.1', 'CTH 81', 'CTH 1'],
      ['akk', 'CTH 81', 'CTH 1'],
      ['kbo 3', 'CTH 1', 'CTH 81'],
      ['gotze', 'CTH 81', 'CTH 1'],
      ['neu, e.', 'CTH 1', 'CTH 81'],
      ['1974', 'CTH 1', 'CTH 81'],
    ] as const) {
      await userEvent.clear(box)
      await userEvent.type(box, q)
      expect(screen.getByText(hit), q).toBeInTheDocument()
      expect(screen.queryByText(miss), q).not.toBeInTheDocument()
    }
  })

  it('группа, найденная по названию, стоит за все свои фрагменты', async () => {
    render(Tree, { tree: cths, selected: null, onselect: vi.fn() })
    await userEvent.type(screen.getByRole('searchbox'), 'anitta')
    expect(screen.getByText('KBo 3.22')).toBeInTheDocument()
  })

  it('находит Hat в любом месте списка и отличает язык от совпадения в названии', async () => {
    const group = {
      cth: 450,
      name: 'Funerary rituals (šalliš waštaiš)',
      fragments: [
        frag('KBo 25.184', { lang: 'Hit, Hat' }),
        frag('KUB 30.21+', { lang: 'Hit, Hat, Sum' }),
        frag('другой', { lang: 'Hit' }),
      ],
    }
    render(Tree, { tree: [cths[1], group], selected: null, onselect: vi.fn() })
    const input = screen.getByRole('searchbox')
    await userEvent.type(input, 'Hat')
    expect(screen.queryByText('KUB 1.1')).not.toBeInTheDocument()
    expect(screen.getByText('KBo 25.184')).toBeInTheDocument()
    expect(screen.getByText('KUB 30.21+')).toBeInTheDocument()
    expect(screen.queryByText('другой')).not.toBeInTheDocument()
    await userEvent.clear(input)
    await userEvent.type(input, 'Hattu')
    expect(screen.getByText('KUB 1.1')).toBeInTheDocument()
    await userEvent.clear(input)
    await userEvent.type(input, 'HAT')
    expect(screen.queryByText('KUB 1.1')).not.toBeInTheDocument()
    expect(screen.getByText('KUB 30.21+')).toBeInTheDocument()
  })

  it('принимает клавиатурное написание индексов в названиях CTH, как опись', async () => {
    const tree = [{ ...cths[0], name: 'Sᵃ UR.GI₇' }]
    render(Tree, { tree, selected: null, onselect: vi.fn() })
    await userEvent.type(screen.getByRole('searchbox'), 'Sa UR.GI7')
    expect(screen.getByText('KBo 3.22')).toBeInTheDocument()
  })

  it('не склеивает соседние столбцы в один запрос', async () => {
    render(Tree, { tree: cths, selected: null, onselect: vi.fn() })
    // конец sigla «KBo 3.22» и начало lang «Hit» в разных ячейках: вместе их не найти
    await userEvent.type(screen.getByRole('searchbox'), '3.22hit')
    expect(screen.getByText('Ничего не найдено.')).toBeInTheDocument()
  })

  it('сообщает о выборе фрагмента', async () => {
    const onselect = vi.fn()
    render(Tree, { tree: cths, selected: null, onselect })
    await userEvent.click(screen.getByText('CTH 1'))
    await userEvent.click(screen.getByText('KBo 3.22'))
    expect(onselect).toHaveBeenCalledWith({ cth: 1, id: 'KBo 3.22' })
  })
})

describe('Reader', () => {
  const props = { treeShown: true, ontree: vi.fn(), onpdf: vi.fn() }

  it('пишет заголовок в одну строку: фрагмент и название CTH', () => {
    render(Reader, { ...props, doc: doc() })
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
      'KBo 3.22|CTH 1 · Proclamation of Anitta',
    )
  })

  it('показывает строки с повторными номерами и без номера или названия стороны', () => {
    const fragment = doc()
    const line = fragment.pages[0].lines[0]
    fragment.pages = [{ side: null, lines: [line, line, { ...line, n: null }] }]
    const { container } = render(Reader, { ...props, doc: fragment })
    expect(container.querySelectorAll('.t')).toHaveLength(3)
    expect(container.querySelector('.pg')?.textContent).toBe('1 / 1')
  })

  it('разделяет слова настоящим пробелом, чтобы текст копировался целиком', () => {
    render(Reader, { ...props, doc: doc() })
    expect(screen.getByText('a-ni-it-ta-aš').closest('.t')).toHaveTextContent('a-ni-it-ta-aš LUGAL')
  })

  it('показывает реквизиты в статусной строке, а отсутствующее заменяет прочерком', () => {
    render(Reader, { ...props, doc: doc() })
    const bar = screen.getByLabelText('Реквизиты документа')
    expect(bar).toHaveTextContent('Lang')
    expect(bar).toHaveTextContent('Corpus')
    expect(screen.getByText('Lang').nextElementSibling).toHaveTextContent('Hit')
    expect(screen.getByText('Corpus').nextElementSibling).toHaveTextContent('KBo 3')
    expect(screen.getByText('Editor').nextElementSibling).toHaveTextContent('–')
    expect(screen.getByText('Year').nextElementSibling).toHaveTextContent('1974')
  })

  it('ставит строку клинописи над транслитерацией и размечает ее языком', () => {
    render(Reader, { ...props, doc: doc() })
    const cu = screen.getByText('𒀀𒉌')
    expect(cu).toHaveAttribute('lang', 'hit-Xsux')
    expect(cu.closest('.ln')?.nextElementSibling).toHaveTextContent('a-ni-it-ta-aš LUGAL')
  })

  it('сохраняет все языки и порядок из описи в нижней строке', () => {
    const fragment = doc()
    fragment.meta.lang = 'Hit, Hat, Sum'
    render(Reader, { ...props, doc: fragment })
    expect(screen.getByLabelText('Реквизиты документа')).toHaveTextContent('Hit, Hat, Sum')
  })

  it('листает страницы и не выходит за края', async () => {
    render(Reader, { ...props, doc: doc() })
    expect(screen.getByText('Vs. · 1 / 2')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Предыдущая страница' })).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Следующая страница' }))
    expect(screen.getByText('Rs. · 2 / 2')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Следующая страница' })).toBeDisabled()
  })

  it('отключает наблюдение за листом при перелистывании и закрытии', async () => {
    disconnect.mockClear()
    const { unmount } = render(Reader, { ...props, doc: doc() })
    await userEvent.click(screen.getByRole('button', { name: 'Следующая страница' }))
    expect(disconnect).toHaveBeenCalledTimes(1)
    unmount()
    expect(disconnect).toHaveBeenCalledTimes(2)
  })

  it('при повторной прокрутке внутри строки не измеряет остальные и не дублирует позицию', () => {
    const fragment = doc()
    fragment.pages[0].lines = Array.from({ length: 16 }, (_, i) => ({
      ...fragment.pages[0].lines[0],
      n: i + 1,
    }))
    const onposition = vi.fn()
    const { container } = render(Reader, { ...props, doc: fragment, onposition })
    const stage = container.querySelector<HTMLElement>('.pages')!
    const read = vi.fn((i: number) => new DOMRect(0, i * 40 - stage.scrollTop, 60, 30))
    container.querySelectorAll('.pair').forEach((row, i) => {
      row.getBoundingClientRect = () => read(i)
    })
    let frame: FrameRequestCallback
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
      frame = callback
      return 0
    })
    vi.stubGlobal('cancelAnimationFrame', vi.fn())
    function scroll(top: number) {
      stage.scrollTop = top
      stage.dispatchEvent(new Event('scroll'))
      frame(0)
    }
    scroll(205)
    expect(onposition).toHaveBeenLastCalledWith({ page: 0, line: 5, zoom: 1 })
    onposition.mockClear()
    read.mockClear()
    scroll(212)
    expect(read.mock.calls).toEqual([[5]])
    expect(onposition).not.toHaveBeenCalled()
    scroll(230)
    expect(onposition).toHaveBeenCalledExactlyOnceWith({ page: 0, line: 6, zoom: 1 })
  })

  it('удерживает строку одним пересчетом для серии жестов до обновления листа', async () => {
    const onposition = vi.fn()
    const { container } = render(Reader, { ...props, doc: doc(), onposition })
    const page = container.querySelector<HTMLElement>('.pages')!
    const row = container.querySelector<HTMLElement>('.pair')!
    const box = vi
      .spyOn(row, 'getBoundingClientRect')
      .mockImplementation(
        () =>
          new DOMRect(
            0,
            (container
              .querySelector<HTMLElement>('.sheet')
              ?.style.getPropertyValue('--z')
              .trim() === '1.4'
              ? 45
              : 30) - page.scrollTop,
            60,
            30,
          ),
      )
    onposition.mockClear()
    for (let i = 0; i < 4; i++) {
      page.dispatchEvent(new WheelEvent('wheel', { metaKey: true, clientY: 40, deltaY: -1 }))
    }
    await tick()
    await tick()
    expect(screen.getByLabelText('Вернуть масштаб 100%')).toHaveTextContent('140%')
    expect(page.scrollTop).toBe(15)
    expect(onposition).toHaveBeenCalledExactlyOnceWith({ page: 0, line: 0, zoom: 1.4 })
    // Двоичный поиск и верх строки до переноса, затем сдвиг и запись позиции.
    expect(box.mock.calls.length).toBeLessThanOrEqual(4)
  })

  it('не переносит сдвиг и отложенные измерения на новый лист', async () => {
    const onposition = vi.fn()
    const { container, unmount } = render(Reader, { ...props, doc: doc(), onposition })
    const page = container.querySelector<HTMLElement>('.pages')!
    const zoom = screen.getByLabelText('Увеличить')
    const next = screen.getByLabelText('Следующая страница')
    page.scrollTop = 70
    onposition.mockClear()
    zoom.click()
    next.click()
    await tick()
    await tick()
    expect(page.scrollTop).toBe(0)
    expect(onposition).toHaveBeenCalledExactlyOnceWith({ page: 1, line: 0, zoom: 1.1 })
    onposition.mockClear()
    zoom.click()
    unmount()
    await tick()
    expect(onposition).not.toHaveBeenCalled()
  })

  it('меняет масштаб и возвращает 100%', async () => {
    render(Reader, { ...props, doc: doc() })
    const reset = screen.getByRole('button', { name: 'Вернуть масштаб 100%' })
    expect(reset).toBeDisabled()
    await userEvent.click(screen.getByRole('button', { name: 'Увеличить' }))
    expect(reset).toHaveTextContent('110%')
    expect(reset).toBeEnabled()
    await userEvent.click(reset)
    expect(reset).toHaveTextContent('100%')
    expect(reset).toBeDisabled()
  })

  it('не дает скачать PDF, которого нет в пакете', async () => {
    const onpdf = vi.fn()
    const { unmount } = render(Reader, { ...props, onpdf, doc: doc(false) })
    expect(screen.getByRole('button', { name: 'Скачать PDF' })).toBeDisabled()
    unmount()
    render(Reader, { ...props, onpdf, doc: doc(true) })
    await userEvent.click(screen.getByRole('button', { name: 'Скачать PDF' }))
    expect(onpdf).toHaveBeenCalledOnce()
  })

  it('рисует кнопки окна только когда управление передано', async () => {
    const minimize = vi.fn().mockResolvedValue(undefined)
    const windowApi: WindowApi = {
      minimize,
      toggleMaximize: vi.fn().mockResolvedValue(undefined),
      toggleFullscreen: vi.fn().mockRejectedValue(new Error('Окно не разрешило эту команду.')),
    }
    const onfail = vi.fn()
    const { unmount } = render(Reader, { ...props, doc: doc() })
    expect(screen.queryByRole('button', { name: 'Свернуть окно' })).not.toBeInTheDocument()
    unmount()
    render(Reader, { ...props, doc: doc(), windowApi, onfail })
    await userEvent.click(screen.getByRole('button', { name: 'Свернуть окно' }))
    expect(minimize).toHaveBeenCalledOnce()
    await userEvent.click(screen.getByRole('button', { name: 'Во весь экран' }))
    expect(onfail).toHaveBeenCalledWith('Окно не разрешило эту команду.')
  })
})

describe('ReaderScreen', () => {
  const fragment = vi.fn().mockResolvedValue(doc())
  const api = (): ReaderApi => ({
    tree: vi.fn().mockResolvedValue(cths),
    fragment,
    savePdf: vi.fn().mockResolvedValue(undefined),
  })

  const last: Place = {
    key: { cth: 1, id: 'old' },
    fingerprint: 'sha',
    label: 'KBo 3.22',
    caption: 'KBo 3.22',
    mode: 'both',
    page: 1,
    line: 0,
    zoom: 1,
  }

  it.each([0, 2])('предупреждает только один раз при числе совпадений %i', async (count) => {
    const pkg = '/library/pkg'
    localStorage.setItem(sessionKey(pkg), JSON.stringify({ last, bookmarks: [last] }))
    const fragments = Array.from({ length: count }, (_, i) =>
      frag(String(i), { label: last.label, fingerprint: last.fingerprint }),
    )
    const reader = {
      ...api(),
      tree: vi.fn().mockResolvedValue([{ ...cths[0], fragments }, cths[1]]),
      fragment: vi.fn(),
    }
    const first = render(ReaderScreen, { pkg, api: reader })
    expect(await screen.findByText(/Прежнюю рукопись/)).toBeInTheDocument()
    expect(readSession(pkg).last).toBeUndefined()
    first.unmount()
    render(ReaderScreen, { pkg, api: reader })
    expect(await screen.findByText('CTH 81')).toBeInTheDocument()
    expect(screen.queryByText(/Прежнюю рукопись/)).not.toBeInTheDocument()
    expect(reader.fragment).not.toHaveBeenCalled()
    expect(readSession(pkg).bookmarks).toEqual([last])
  })

  it('сохраняет место для повторной попытки при ошибке чтения найденной рукописи', async () => {
    const pkg = '/library/pkg'
    localStorage.setItem(sessionKey(pkg), JSON.stringify({ last, bookmarks: [] }))
    const entry = frag('new', { label: last.label, fingerprint: last.fingerprint })
    const reader = {
      ...api(),
      tree: vi.fn().mockResolvedValue([{ ...cths[0], fragments: [entry] }]),
      fragment: vi.fn().mockRejectedValue(new Error('Ошибка чтения.')),
    }
    const view = render(ReaderScreen, { pkg, api: reader })
    expect(await screen.findByText('Ошибка чтения.')).toBeInTheDocument()
    window.dispatchEvent(new Event('pagehide'))
    view.unmount()
    expect(readSession(pkg).last).toEqual(last)
  })

  it('держит переключатель темы в нижней строке, даже когда документ не открыт', () => {
    render(ReaderScreen, { pkg: '/p', api: api() })
    expect(screen.getByRole('radiogroup', { name: 'Тема оформления' })).toBeInTheDocument()
    expect(screen.queryByLabelText('Реквизиты документа')).not.toBeInTheDocument()
  })

  it('меняет тему окна и снимает слушатель при закрытии', async () => {
    const addEventListener = vi.fn()
    const removeEventListener = vi.fn()
    vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener, removeEventListener }))
    const { unmount } = render(ReaderScreen, { pkg: '/p', api: api() })
    expect(addEventListener).toHaveBeenCalledExactlyOnceWith('change', expect.any(Function))
    const change = addEventListener.mock.calls[0][1] as (event: { matches: boolean }) => void
    change({ matches: true })
    const night = screen.getByRole('radio', { name: 'Ночная тема' })
    await vi.waitFor(() => expect(night).toBeChecked())
    expect(document.documentElement).not.toHaveAttribute('data-theme')
    await userEvent.click(night)
    change({ matches: false })
    expect(night).toBeChecked()
    expect(document.documentElement).toHaveAttribute('data-theme', 'dark')
    unmount()
    expect(removeEventListener.mock.calls).toEqual(addEventListener.mock.calls)
  })

  it('открывает фрагмент из дерева и сворачивает дерево по ⌘B', async () => {
    const a = api()
    const { unmount } = render(ReaderScreen, { pkg: '/p', api: a })
    await userEvent.click(await screen.findByText('CTH 1'))
    await userEvent.click(screen.getByText('KBo 3.22'))
    expect(await screen.findByText('Proclamation of Anitta')).toBeInTheDocument()
    expect(fragment).toHaveBeenCalledWith('/p', { cth: 1, id: 'KBo 3.22' })

    const toggle = screen.getByRole('button', { name: 'Свернуть дерево' })
    await fireEvent.keyDown(window, { key: 'b', metaKey: true })
    expect(toggle).toHaveAccessibleName('Показать дерево')

    unmount()
    const shortcut = new KeyboardEvent('keydown', { key: 'b', metaKey: true, cancelable: true })
    window.dispatchEvent(shortcut)
    expect(shortcut.defaultPrevented).toBe(false)
  })

  it('показывает ошибку ядра как есть', async () => {
    const a = api()
    a.tree = vi.fn().mockRejectedValue(new Error('Пакет не найден.'))
    render(ReaderScreen, { pkg: '/p', api: a })
    expect(await screen.findByText('Пакет не найден.')).toBeInTheDocument()
  })

  it('повторяет чтение дерева один раз и только затем восстанавливает сеанс', async () => {
    const pkg = '/library/retry'
    const key = sessionKey(pkg)
    const saved = JSON.stringify({ last, bookmarks: [last] })
    localStorage.setItem(key, saved)
    const entry = frag('new', { label: last.label, fingerprint: last.fingerprint })
    let finish!: (data: CthNode[]) => void
    const tree = vi
      .fn<ReaderApi['tree']>()
      .mockRejectedValueOnce(new Error('Ошибка чтения.'))
      .mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)))
    const d = doc()
    d.key = { cth: 1, id: entry.id }
    const reader = {
      ...api(),
      tree,
      fragment: vi.fn().mockResolvedValue(d),
      menu: vi.fn().mockResolvedValue(vi.fn()),
    }
    const view = render(ReaderScreen, { pkg, api: reader })
    const retry = await screen.findByRole('button', { name: 'Повторить загрузку дерева' })
    retry.click()
    retry.click()
    await tick()
    expect(retry).not.toBeInTheDocument()
    expect(tree).toHaveBeenCalledTimes(2)
    window.dispatchEvent(new Event('pagehide'))
    expect(localStorage.getItem(key)).toBe(saved)
    finish([{ ...cths[0], fragments: [entry] }])
    await screen.findByText(/Rs. · 2 \/ 2/)
    expect(reader.fragment).toHaveBeenCalledOnce()
    expect(reader.menu).toHaveBeenCalledOnce()
    view.unmount()
    expect(readSession(pkg).bookmarks).toEqual([last])
  })

  it('после отказа дерева и хранилища повторно читает сеанс до первой записи', async () => {
    const pkg = '/library/recovered'
    const key = sessionKey(pkg)
    const saved = JSON.stringify({ last, bookmarks: [last], width: 420 })
    localStorage.setItem(key, saved)
    const read = vi.spyOn(Storage.prototype, 'getItem').mockImplementationOnce(() => {
      throw new DOMException('SecurityError')
    })
    const entry = frag('new', { label: last.label, fingerprint: last.fingerprint })
    const tree = vi
      .fn<ReaderApi['tree']>()
      .mockRejectedValueOnce(new Error('Ошибка чтения.'))
      .mockResolvedValue([{ ...cths[0], fragments: [entry] }])
    const fragment = vi.fn().mockRejectedValue(new Error('Нет доступа к XML.'))
    try {
      const view = render(ReaderScreen, { pkg, api: { ...api(), tree, fragment } })
      const retry = await screen.findByText('Повторить загрузку дерева')
      window.dispatchEvent(new Event('blur'))
      expect(localStorage.getItem(key)).toBe(saved)
      await fireEvent.click(retry)
      await screen.findByText('Нет доступа к XML.')
      view.unmount()
      expect(fragment).toHaveBeenCalledOnce()
      expect(readSession(pkg)).toMatchObject({ last, bookmarks: [last], width: 420 })
    } finally {
      read.mockRestore()
    }
  })

  it('игнорирует ответ повторной загрузки после закрытия читалки', async () => {
    let finish!: (data: CthNode[]) => void
    const tree = vi
      .fn<ReaderApi['tree']>()
      .mockRejectedValueOnce('Нет доступа')
      .mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)))
    const view = render(ReaderScreen, { pkg: '/closed', api: { ...api(), tree } })
    await fireEvent.click(await screen.findByText('Повторить загрузку дерева'))
    view.unmount()
    finish(cths)
    await tick()
    expect(localStorage.getItem(sessionKey('/closed'))).toBeNull()
  })

  it('не запускает таймер уведомления при отказе сохранения PDF после закрытия экрана', async () => {
    let refuse!: (error: Error) => void
    const saving = new Promise<void>((_, reject) => {
      refuse = reject
    })
    const savePdf = vi.fn().mockReturnValue(saving)
    const { unmount } = render(ReaderScreen, { pkg: '/p', api: { ...api(), savePdf } })
    await userEvent.click(await screen.findByText('CTH 1'))
    await userEvent.click(screen.getByText('KBo 3.22'))
    await screen.findByRole('heading', { name: /Proclamation of Anitta/ })
    await userEvent.click(screen.getByRole('button', { name: 'Скачать PDF' }))
    expect(savePdf).toHaveBeenCalledOnce()

    unmount()
    const timer = vi.spyOn(globalThis, 'setTimeout')
    try {
      refuse(new Error('Не удалось сохранить PDF.'))
      await saving.catch(() => undefined)
      expect(timer.mock.calls.filter(([, delay]) => delay === 3200)).toHaveLength(0)
    } finally {
      timer.mockRestore()
    }
  })

  it('сохраняет PDF видимой рукописи, пока загружается следующая', async () => {
    const a = api()
    let refuse!: (error: Error) => void
    const next = new Promise<FragmentDoc>((_, reject) => {
      refuse = reject
    })
    a.fragment = vi.fn().mockResolvedValueOnce(doc()).mockReturnValueOnce(next)
    const savePdf = vi.fn().mockResolvedValue(undefined)
    a.savePdf = savePdf
    render(ReaderScreen, { pkg: '/p', api: a })
    await userEvent.click(await screen.findByText('CTH 1'))
    await userEvent.click(screen.getByText('KBo 3.22'))
    await screen.findByRole('heading', { name: /Proclamation of Anitta/ })
    await userEvent.click(screen.getByText('CTH 81'))
    await userEvent.click(screen.getByText('KUB 1.1'))
    await userEvent.click(screen.getByRole('button', { name: 'Скачать PDF' }))
    expect(savePdf).toHaveBeenCalledWith('/p', { cth: 1, id: 'KBo 3.22' })
    refuse(new Error('Рукопись недоступна.'))
    expect(await screen.findByText('Рукопись недоступна.')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Proclamation of Anitta/ })).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Скачать PDF' }))
    expect(savePdf).toHaveBeenLastCalledWith('/p', doc().key)
  })

  it('при закрытии отменяет запрос и сохраняет вторую панель', async () => {
    const panes = new Panels()
    const first = panes.active
    const next = panes.split()
    expect(panes.active).toBe(next)
    const pending = first.open(api(), '/p', doc().key, 'hash')
    expect(panes.close(first)).toBe(next)
    await pending
    expect(first.doc).toBeNull()
    expect(panes.activate(first)).toBe(false)
    expect(panes.close(next)).toBeUndefined()
    expect(panes.active).toBe(next)
  })

  function loadSequence() {
    const responses: {
      resolve: (doc: FragmentDoc) => void
      reject: (error: Error) => void
    }[] = []
    const entries = ['A', 'B', 'C'].map((id) => frag(id, { fingerprint: 'sha-' + id }))
    let menu!: (cmd: ReaderAction) => void
    const unsubscribe = vi.fn()
    const savePdf = vi.fn<ReaderApi['savePdf']>().mockResolvedValue(undefined)
    const reader: ReaderApi = {
      tree: () => Promise.resolve([{ ...cths[0], fragments: entries }]),
      fragment: () => new Promise((resolve, reject) => responses.push({ resolve, reject })),
      savePdf,
      menu: (handle) => {
        menu = handle
        return Promise.resolve(unsubscribe)
      },
    }
    const pkg = '/library/pkg'
    const view = render(ReaderScreen, { pkg, api: reader })
    const choose = (label: string) => {
      const row = Array.from(view.container.querySelectorAll('.frag .label')).find(
        (node) => node.textContent === label,
      )
      if (!row?.parentElement) throw new Error('В дереве нет строки ' + label)
      return fireEvent.click(row.parentElement)
    }
    const finish = async (n: number, id: string) => {
      const d = doc()
      d.key = { cth: 1, id }
      d.label = id
      d.pages[0].lines[0].words = [[{ k: 'syl', t: 'Текст ' + id }]]
      responses[n].resolve(d)
      await tick()
      await tick()
    }
    const act = async (cmd: ReaderAction) => {
      menu(cmd)
      await tick()
    }
    return { ...view, responses, choose, finish, act, savePdf, pkg, unsubscribe }
  }

  it('сохраняет последний выбор, режим, цитату и PDF при ответах в обратном порядке', async () => {
    const run = loadSequence()
    const write = vi.fn().mockResolvedValue(undefined)
    vi.stubGlobal('navigator', { clipboard: { writeText: write } })
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.choose('B')
    await run.choose('A')
    await run.act('Text')
    await run.finish(2, 'A')
    const page = run.container.querySelector('.pages')
    await vi.waitFor(() => expect(page).toHaveFocus())
    await run.finish(1, 'B')
    run.responses[0].reject(new Error('Поздний отказ.'))
    await tick()
    expect(run.container.querySelector('.pages')).toBe(page)
    expect(run.container.querySelector('.sheet .cu')).toBeNull()
    expect(run.container.querySelector('.frag[aria-selected="true"]')).toHaveTextContent('A')
    expect(screen.queryByText('Поздний отказ.')).not.toBeInTheDocument()
    await fireEvent.click(screen.getByLabelText(/Копировать цитату/))
    expect(write).toHaveBeenCalledWith(expect.stringMatching(/^Текст A\nA/))
    await fireEvent.click(screen.getByLabelText('Скачать PDF'))
    expect(run.savePdf).toHaveBeenCalledWith(run.pkg, { cth: 1, id: 'A' })
    await run.act('Bookmark')
    expect(readSession(run.pkg).bookmarks[0].key.id).toBe('A')
    await run.choose('C')
    await run.finish(3, 'C')
    await run.act('Back')
    await run.finish(4, 'A')
    expect(screen.getByText('Текст A')).toBeInTheDocument()
    await run.act('Forward')
    await run.finish(5, 'C')
    expect(screen.getByText('Текст C')).toBeInTheDocument()
  })

  it('сохраняет панель инструментов, но сбрасывает лист при каждом открытии', async () => {
    const run = loadSequence()
    await fireEvent.click(await screen.findByText('CTH 1'))
    const header = run.container.querySelector('main header')
    const footer = run.container.querySelector('main footer')
    const next = screen.getByLabelText('Следующая страница')
    expect(next).toBeDisabled()
    for (const [i, id] of ['A', 'B', 'B'].entries()) {
      const previous = run.container.querySelector('.pages')
      await run.choose(id)
      await run.finish(i, id)
      expect(run.container.querySelector('main header')).toBe(header)
      expect(run.container.querySelector('main footer')).toBe(footer)
      expect(run.container.querySelector('.pages')).not.toBe(previous)
      expect(run.container.querySelector('h1 span')).toHaveTextContent(id)
      expect(run.container.querySelector('.sheet')).toHaveTextContent('Текст ' + id)
      expect(next).toBeEnabled()
      await fireEvent.click(next)
      expect(next).toBeDisabled()
      expect(run.container.querySelector('.pg')).toHaveTextContent('2 / 2')
    }
    await run.act('Back')
    await run.finish(3, 'B')
    expect(run.container.querySelector('.pg')).toHaveTextContent('2 / 2')
    expect(run.container.querySelector('main header')).toBe(header)
  })

  it('учитывает доступную ширину обеих панелей при изменении дерева', async () => {
    vi.stubGlobal('innerWidth', 1210)
    const run = loadSequence()
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.finish(0, 'A')
    await run.act('Compare')
    const main = run.container.querySelector('main')!
    const handle = screen.getByLabelText('Ширина дерева')
    const page = main.querySelector('.sheet')
    expect(main).toHaveClass('split')
    expect(main).not.toHaveClass('stacked')
    for (let i = 0; i < 3; i++) await fireEvent.keyDown(handle, { key: 'ArrowRight' })
    expect(main).toHaveClass('stacked')
    await fireEvent.keyDown(handle, { key: 'ArrowLeft' })
    expect(main).not.toHaveClass('stacked')
    expect(main.querySelector('.sheet')).toBe(page)
  })

  it.each([0, 1])(
    'закрывает панель %i во время открытия и оставляет фокус на уцелевшем листе',
    async (i) => {
      const run = loadSequence()
      await fireEvent.click(await screen.findByText('CTH 1'))
      await run.choose('A')
      await run.finish(0, 'A')
      await run.act('Compare')
      await run.choose('B')
      await run.finish(1, 'B')
      const sheets = run.container.querySelectorAll<HTMLElement>('.pages')
      sheets[i].focus()
      await tick()
      await run.choose('C')
      await fireEvent.click(
        screen.getByLabelText(i ? 'Закрыть вторую панель' : 'Закрыть первую панель'),
      )
      await run.finish(2, 'C')
      expect(run.container.querySelector('.pages')).toBe(sheets[1 - i])
      expect(sheets[1 - i]).toHaveFocus()
      await fireEvent.click(screen.getByLabelText('Следующая страница'))
      await run.act('Bookmark')
      expect(readSession(run.pkg).bookmarks[0]).toMatchObject({ label: i ? 'A' : 'B', page: 1 })
      await run.act('Compare')
      await run.choose('C')
      await run.finish(3, 'C')
      expect(run.container.querySelector('.active .sheet')).toHaveTextContent('Текст C')
      run.unmount()
      expect(run.unsubscribe).toHaveBeenCalledOnce()
    },
  )

  it('поздний ответ открывает лист, не прерывая новый поиск в той же панели', async () => {
    const run = loadSequence()
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    const input = screen.getByRole('searchbox')
    input.focus()
    await fireEvent.input(input, { target: { value: 'B' } })
    await run.finish(0, 'A')
    expect(input).toHaveFocus()
    expect(input).toHaveValue('B')
    expect(screen.getByText('Текст A')).toBeInTheDocument()
  })

  it('при позднем ответе оставляет фокус в другой панели', async () => {
    const run = loadSequence()
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.act('Compare')
    const input = run.container.querySelector('aside input')
    expect(input).toHaveFocus()
    await run.finish(0, 'A')
    expect(input).toHaveFocus()
    expect(run.container.querySelector('main > section.active .sheet')).toBeNull()
    expect(screen.getByText('Текст A')).toBeInTheDocument()
  })

  it('не заменяет открытую рукопись ответом с чужим ключом', async () => {
    const run = loadSequence()
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.finish(0, 'A')
    await run.choose('B')
    await run.finish(1, 'C')
    expect(run.container.querySelector('h1 span')).toHaveTextContent('A')
    expect(run.container.querySelector('.frag[aria-selected="true"]')).toHaveTextContent('A')
    expect(run.container.querySelector('.sheet')).toHaveTextContent('Текст A')
  })

  it('обрабатывает pagehide один раз и освобождает отложенную подписку', async () => {
    const source = api()
    let connect!: (unsubscribe: () => void) => void
    let command!: (cmd: ReaderAction) => void
    source.menu = (fn) => {
      command = fn
      return new Promise((resolve) => (connect = resolve))
    }
    const stop = vi.fn()
    const view = render(ReaderScreen, { pkg: '/p', api: source })
    await fireEvent.click(await screen.findByText('CTH 1'))
    const stringify = vi.spyOn(JSON, 'stringify')
    const write = vi.spyOn(Storage.prototype, 'setItem')
    try {
      window.dispatchEvent(new Event('pagehide'))
      const saves = stringify.mock.calls.filter(
        ([data]) =>
          typeof data === 'object' && data !== null && 'tree' in data && 'bookmarks' in data,
      )
      expect(write).toHaveBeenCalledOnce()
      expect(saves).toHaveLength(1)
    } finally {
      write.mockRestore()
      stringify.mockRestore()
      view.unmount()
    }
    connect(stop)
    await tick()
    expect(stop).toHaveBeenCalledOnce()
    command('Compare')
    expect(view.container.querySelector('.reader')).toBeNull()
  })

  it.each(['Text', 'Both'] as const)(
    'учитывает выбор %s во время восстановления',
    async (choice) => {
      const pkg = '/library/pkg'
      const place: Place = {
        ...last,
        key: { cth: 1, id: 'A' },
        label: 'A',
        fingerprint: 'sha-A',
        mode: 'signs',
        page: 0,
      }
      localStorage.setItem(sessionKey(pkg), JSON.stringify({ last: place, bookmarks: [place] }))
      const run = loadSequence()
      await vi.waitFor(() => expect(run.responses).toHaveLength(1))
      await run.act(choice)
      await run.finish(0, 'A')
      expect(Boolean(run.container.querySelector('.sheet .cu'))).toBe(choice === 'Both')
      expect(run.container.querySelector('.sheet .t')).toHaveTextContent('Текст A')
    },
  )

  const nextTurn = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

  it('при быстрой смене выбора ждет только последний запрос каждой панели', async () => {
    const panels = new Panels()
    const left = panels.active
    const right = panels.split()
    const source = api()
    const started: string[] = []
    const finish = new Map<string, () => void>()
    source.fragment = (_, key) =>
      new Promise((resolve, reject) => {
        started.push(key.id)
        finish.set(key.id, () => {
          if (key.id === 'B') reject(new Error('Ошибка XML'))
          else resolve({ ...doc(), key })
        })
      })
    const open = (id: string, pane = left) => pane.open(source, '/p', { cth: 1, id }, id)
    const a = open('A')
    await nextTurn()
    const b = open('B')
    await nextTurn()
    const c = open('C')
    await nextTurn()
    const pending = []
    for (let i = 0; i < 100; i++) {
      pending.push(open(String(i)))
      await nextTurn()
    }
    const last = open('last')
    const other = open('right', right)
    await nextTurn()
    expect(started).toEqual(['A', 'B', 'C', 'right'])
    expect(await Promise.all(pending)).toEqual(Array(100).fill('stale'))
    finish.get('B')!()
    expect(await b).toBe('stale')
    await nextTurn()
    expect(started).toEqual(['A', 'B', 'C', 'right', 'last'])
    finish.get('last')!()
    finish.get('right')!()
    finish.get('C')!()
    expect(await c).toBe('stale')
    finish.get('A')!()
    expect(await Promise.all([last, other, a])).toEqual(['opened', 'opened', 'stale'])
    expect(left.doc?.key.id).toBe('last')
    expect(right.doc?.key.id).toBe('right')
    expect(left.previous('Back')).toBeUndefined()
  })

  it('учитывает незавершенные чтения закрытых панелей до ответа ядра', async () => {
    const panels = new Panels()
    const source = api()
    const finish: (() => void)[] = []
    const requests: Promise<string>[] = []
    source.fragment = (_, key) =>
      new Promise((resolve, reject) => {
        finish.push(() => {
          if (key.id === '1') reject(new Error('Ошибка XML'))
          else resolve({ ...doc(), key })
        })
      })
    async function choose() {
      const id = String(requests.length)
      requests.push(panels.active.open(source, '/p', { cth: 1, id }, id))
      await nextTurn()
    }
    for (let i = 0; i < 3; i++) await choose()
    for (let cycle = 0; cycle < 4; cycle++) {
      const right = panels.split()
      for (let i = 0; i < 3; i++) await choose()
      if (cycle < 3) panels.close(right)
    }
    expect(finish).toHaveLength(6)
    finish[1]()
    await nextTurn()
    expect(finish).toHaveLength(7)
    finish.forEach((done, i) => {
      if (i !== 1) done()
    })
    const results = await Promise.all(requests)
    expect(results.filter((r) => r === 'stale')).toHaveLength(13)
    expect(panels.items.map((p) => p.doc?.key.id)).toEqual(['2', '14'])
  })

  it('при закрытии панели снимает ожидание до завершения чтения', async () => {
    const panels = new Panels()
    const pane = panels.split()
    const source = api()
    let finish!: (value: FragmentDoc) => void
    const reading = new Promise<FragmentDoc>((done) => {
      finish = done
    })
    const fragment = vi.fn(() => reading)
    source.fragment = fragment
    const open = () => pane.open(source, '/p', doc().key, 'hash')
    const a = open()
    await nextTurn()
    const b = open()
    await nextTurn()
    const c = open()
    await nextTurn()
    const d = open()
    await nextTurn()
    panels.close(pane)
    expect(await d).toBe('stale')
    finish(doc())
    expect(await c).toBe('stale')
    expect(await Promise.all([a, b])).toEqual(['stale', 'stale'])
    expect(fragment).toHaveBeenCalledTimes(3)
  })

  it('пропускает устаревшие запросы одного такта до вызова ядра', async () => {
    const pane = new Panels().active
    const source = api()
    const open = vi.fn().mockResolvedValue(doc())
    source.fragment = open
    const first = pane.open(source, '/p', { cth: 1, id: 'B' }, 'sha-B')
    const second = pane.open(source, '/p', doc().key, 'sha-A')
    await Promise.all([first, second])
    expect(open).toHaveBeenCalledExactlyOnceWith('/p', doc().key)
    expect(pane.doc?.label).toBe('KBo 3.22')
    expect(pane.previous('Back')).toBeUndefined()
  })

  it('не открывает второй диалог PDF и разрешает сохранение после отмены', async () => {
    const run = loadSequence()
    let cancel!: () => void
    run.savePdf.mockReturnValueOnce(
      new Promise<void>((done) => {
        cancel = done
      }),
    )
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.finish(0, 'A')
    const pdf = screen.getByLabelText('Скачать PDF')
    await fireEvent.click(pdf)
    expect(pdf).toBeDisabled()
    await fireEvent.click(pdf)
    expect(run.savePdf).toHaveBeenCalledOnce()
    cancel()
    await vi.waitFor(() => expect(pdf).toBeEnabled())
    await fireEvent.click(pdf)
    expect(run.savePdf).toHaveBeenCalledTimes(2)
  })

  it('сохраняет путь вперед при отказе и очищает его после нового перехода', async () => {
    const pane = new Panels().active
    const source = api()
    source.fragment = (_, key) => Promise.resolve({ ...doc(), key, label: key.id })
    const open = (id: string) => pane.open(source, '/p', { cth: 1, id }, 'sha-' + id)
    await open('A')
    await open('B')
    const back = pane.previous('Back')!
    await pane.open(source, '/p', back.key, back.fingerprint, { place: back, source: 'Back' })
    expect(pane.doc?.label).toBe('A')
    expect(pane.previous('Forward')?.label).toBe('B')

    const unavailable = { ...source, fragment: vi.fn().mockRejectedValue(new Error('Ошибка XML')) }
    await pane.open(unavailable, '/p', { cth: 1, id: 'C' }, 'sha-C')
    expect(pane.doc?.label).toBe('A')
    expect(pane.previous('Forward')?.label).toBe('B')

    await open('C')
    expect(pane.previous('Back')?.label).toBe('A')
    expect(pane.previous('Forward')).toBeUndefined()
  })

  it('при переходе забирает последнюю прокрутку до записи в историю', async () => {
    const pane = new Panels().active
    await pane.open(api(), '/p', doc().key, 'hash')
    pane.reader = {
      focusText: vi.fn(),
      flushPosition() {
        pane.updatePosition({ page: 1, line: 0, zoom: 1.7 })
      },
    }
    await pane.open(api(), '/p', doc().key, 'hash')
    expect(pane.previous('Back')).toMatchObject({ page: 1, zoom: 1.7 })
  })

  it('не показывает отказ PDF от уже закрытой панели', async () => {
    const run = loadSequence()
    let reject!: (e: Error) => void
    const saving = new Promise<void>((_, no) => {
      reject = no
    })
    run.savePdf.mockReturnValueOnce(saving)
    await fireEvent.click(await screen.findByText('CTH 1'))
    await run.choose('A')
    await run.finish(0, 'A')
    await fireEvent.click(screen.getByLabelText('Скачать PDF'))
    await run.act('Compare')
    await fireEvent.click(screen.getByLabelText('Закрыть первую панель'))
    expect(run.savePdf).toHaveBeenCalledOnce()
    reject(new Error('Ошибка экспорта A.'))
    await saving.catch(() => undefined)
    await tick()
    expect(screen.queryByText('Ошибка экспорта A.')).not.toBeInTheDocument()
  })

  it('записывает состояние при уходе со страницы один раз и снимает слушатель', async () => {
    const { unmount } = render(ReaderScreen, { pkg: '/p', api: api() })
    await userEvent.click(await screen.findByText('CTH 1'))
    const write = vi.spyOn(Storage.prototype, 'setItem')
    try {
      await userEvent.click(screen.getByText('CTH 81'))
      window.dispatchEvent(new Event('pagehide'))
      window.dispatchEvent(new Event('pagehide'))
      expect(write).toHaveBeenCalledTimes(1)
      unmount()
      window.dispatchEvent(new Event('pagehide'))
      expect(write).toHaveBeenCalledTimes(1)
    } finally {
      write.mockRestore()
    }
  })
})
