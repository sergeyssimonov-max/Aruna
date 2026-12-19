import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Reader from './Reader.svelte'
import ReaderScreen from './ReaderScreen.svelte'
import Tree from './Tree.svelte'
import { Panels } from './panels.svelte'
import { readSession, sessionKey, type Place } from './session'
import type { CthNode, FragmentDoc, FragmentRef, ReaderApi, WindowApi } from './types'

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
    expect(screen.getByText('KUB 1.1')).toBeInTheDocument()
    expect(screen.getByText('KBo 25.184')).toBeInTheDocument()
    expect(screen.getByText('KUB 30.21+')).toBeInTheDocument()
    expect(screen.queryByText('другой')).not.toBeInTheDocument()
    await userEvent.clear(input)
    await userEvent.type(input, 'lang:Hat')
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
