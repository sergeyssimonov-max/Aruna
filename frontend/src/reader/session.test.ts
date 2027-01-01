import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte'
import { tick } from 'svelte'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import ReaderScreen from './ReaderScreen.svelte'
import { CatalogIndex } from './catalog-index'
import { DEFAULT_TREE_WIDTH, initialPosition, resolvePlace, type Place } from './session'
import { legacyPlaces } from './reader-startup'
import { loadSession, readSession, sessionKey, sessionWriter } from './session-storage'
import type { CthNode, ReaderAction, ReaderApi } from './types'

const pkg = '/test/TLHdig_Beta_0.4'
const other = '/test/TLHdig_Beta_0.3'
const legacyKey = 'aruna.reader.v1:/test'
const meta = { lang: 'Hit', year: null, corpus: null, editor: null }
const tree: CthNode[] = [
  {
    cth: 1,
    name: 'Anitta',
    fragments: ['One', 'Two'].map((label) => ({
      ...meta,
      id: label,
      label,
      editorAliases: [],
      fingerprint: 'hash-' + label,
    })),
  },
]
const place: Place = {
  key: { cth: 1, id: 'old' },
  label: 'One',
  caption: 'One',
  mode: 'both',
  page: 0,
  line: 0,
  zoom: 1,
  fingerprint: 'hash-One',
}
let send: (cmd: ReaderAction) => void
const api: ReaderApi = {
  menu: (handler: typeof send) => {
    send = handler
    return Promise.resolve(() => {})
  },
  tree: () => Promise.resolve(tree),
  fragment: (_, key) =>
    Promise.resolve({
      key,
      label: key.id,
      cth: 1,
      cthName: 'Anitta',
      meta,
      pdf: true,
      pages: ['obv.', 'rev.'].map((side) => ({
        side,
        lines: [{ n: 1, cuneiform: '𒀀', words: [[{ k: 'syl', t: 'an' }]] }],
      })),
    }),
  savePdf: async () => {},
}
beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  )
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
})

it('объединяет изменения и не оставляет отложенную запись после сохранения позиции', () => {
  vi.useFakeTimers()
  const saved = readSession(pkg)
  const snapshot = vi.fn(() => saved)
  const write = vi.spyOn(Storage.prototype, 'setItem')
  const writer = sessionWriter(pkg, snapshot, vi.fn())
  writer.schedule()
  saved.last = place
  writer.schedule()
  vi.runOnlyPendingTimers()
  expect(snapshot).toHaveBeenCalledOnce()
  expect(readSession(pkg).last).toEqual(place)

  writer.schedule()
  snapshot.mockImplementationOnce(() => {
    writer.schedule()
    return saved
  })
  expect(writer.save()).toBe(true)
  expect(vi.getTimerCount()).toBe(0)
  expect(write).toHaveBeenCalledOnce()
})

it('после отказа хранилища повторяет запись того же места', () => {
  const saved = { ...readSession(pkg), last: place }
  const failed = vi.fn()
  const writer = sessionWriter(pkg, () => saved, failed)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementationOnce(() => {
    throw new DOMException('QuotaExceededError')
  })
  expect(writer.save()).toBe(false)
  expect(failed).toHaveBeenCalledOnce()
  expect(writer.save()).toBe(true)
  expect(readSession(pkg).last).toEqual(place)
})

it('ограничивает позицию по выбранной стороне и сохраняет масштаб при новом переходе', async () => {
  const { pages } = await api.fragment(pkg, place.key)
  pages[0].lines.push({ n: 2, words: [], cuneiform: null })
  expect(initialPosition(pages, undefined, 1.7)).toEqual({ page: 0, line: 0, zoom: 1.7 })
  expect(initialPosition(pages, { page: 0, line: 99, zoom: 0.7 })).toEqual({
    page: 0,
    line: 1,
    zoom: 0.7,
  })
  expect(initialPosition(pages, { page: 9, line: 99, zoom: 3 })).toEqual({
    page: 1,
    line: 0,
    zoom: 2,
  })
  expect(initialPosition([], { page: 9, line: 99, zoom: 0.3 })).toEqual({
    page: 0,
    line: 0,
    zoom: 0.7,
  })
})

it('после пересборки требует единственного совпадения и отклоняет измененный XML', () => {
  expect(resolvePlace(tree, place)).toEqual({ cth: 1, id: 'One' })
  const one = tree[0].fragments[0]
  expect(
    resolvePlace([{ ...tree[0], fragments: [one, { ...one, id: 'other' }] }], place),
  ).toBeUndefined()
  expect(
    resolvePlace(tree, { ...place, key: { cth: 1, id: 'One' }, fingerprint: 'changed' }),
  ).toBeUndefined()
  localStorage.setItem(sessionKey(pkg), 'broken')
  expect(readSession(pkg).last).toBeUndefined()
})

it('после перестановки одноименных рукописей с тем же run.id открывает место и закладку по XML', async () => {
  const saved = { ...place, key: { cth: 1, id: 'run:1:0' } }
  localStorage.setItem(sessionKey(pkg), JSON.stringify({ last: saved, bookmarks: [saved] }))
  const ref = tree[0].fragments[0]
  const moved = { ...ref, id: 'run:1:1@' + 'a'.repeat(64) }
  const other = { ...ref, id: 'run:1:0@' + 'b'.repeat(64), fingerprint: 'hash-Two' }
  const fragment = vi.fn(async (...args: Parameters<ReaderApi['fragment']>) => ({
    ...(await api.fragment(...args)),
    label: ref.label,
  }))
  const source = {
    ...api,
    tree: () => Promise.resolve([{ ...tree[0], fragments: [other, moved] }]),
    fragment,
  }
  const { container } = render(ReaderScreen, { pkg, api: source })
  await screen.findByText('Anitta')
  const key = { cth: 1, id: moved.id }
  expect(fragment).toHaveBeenCalledExactlyOnceWith(pkg, key)
  // jsdom не реализует методы модального диалога.
  const dialog = container.querySelector('dialog')!
  dialog.showModal = () => (dialog.open = true)
  dialog.close = () => (dialog.open = false)
  send('Bookmarks')
  await fireEvent.click(await screen.findByRole('button', { name: saved.caption }))
  await waitFor(() => expect(fragment).toHaveBeenCalledTimes(2))
  expect(fragment).toHaveBeenLastCalledWith(pkg, key)
  send('Bookmark')
  expect(readSession(pkg).bookmarks.map((mark) => mark.key)).toEqual([key])
})

it.each([null, {}, undefined])(
  'повреждение bookmarks=%j не сбрасывает остальные поля',
  (bookmarks) => {
    const tree = { open: [1], query: 'Hat', scrollTop: 32 }
    const saved = { last: place, width: 420, numbers: true, collapsed: true, tree }
    localStorage.setItem(sessionKey(pkg), JSON.stringify({ ...saved, bookmarks }))
    expect(readSession(pkg)).toEqual({ ...saved, bookmarks: [] })
  },
)

it('сохраняет выбранную ширину 315 в сеансе v2', () => {
  localStorage.setItem(sessionKey(pkg), JSON.stringify({ bookmarks: [], width: 315 }))
  expect(readSession(pkg).width).toBe(315)
})

it('после однократного отказа чтения восстанавливает сеанс до первой записи', async () => {
  const key = sessionKey(pkg)
  localStorage.setItem(key, JSON.stringify({ last: place, bookmarks: [place], width: 420 }))
  vi.spyOn(Storage.prototype, 'getItem').mockImplementationOnce(() => {
    throw new DOMException('SecurityError')
  })
  render(ReaderScreen, { pkg, api })
  await screen.findByText('Anitta')
  window.dispatchEvent(new Event('blur'))
  expect(readSession(pkg)).toMatchObject({ bookmarks: [place], width: 420 })
})

it('не записывает пустой сеанс поверх недоступной записи даже при закрытии', async () => {
  const key = sessionKey(pkg)
  const raw = JSON.stringify({ last: place, bookmarks: [place] })
  localStorage.setItem(key, raw)
  const read = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
    throw new DOMException('SecurityError')
  })
  const view = render(ReaderScreen, { pkg, api })
  await fireEvent.click(await screen.findByText('CTH 1'))
  await fireEvent.click(screen.getByText('One'))
  await screen.findByText('Anitta')
  send('Text')
  await tick()
  read.mockRestore()
  window.dispatchEvent(new Event('pagehide'))
  view.unmount()
  expect(localStorage.getItem(key)).toBe(raw)
})

it('различает основной номер и подразделы CTH в дереве, поиске, закладках и последнем месте', async () => {
  const groups = [547, '547.1', '547.10'].map((cth) => ({
    ...tree[0],
    cth,
    fragments: [{ ...tree[0].fragments[0], id: String(cth) }],
  }))
  const key = { cth: '547.1', id: '547.1' }
  const mark = { ...place, key }
  const savedTree = { open: [547, '547.1'], folded: ['547.10'], query: '547.', scrollTop: 0 }
  localStorage.setItem(
    sessionKey(pkg),
    JSON.stringify({ last: mark, bookmarks: [mark], tree: savedTree }),
  )
  expect(readSession(pkg)).toMatchObject({ last: mark, bookmarks: [mark], tree: savedTree })
  expect(resolvePlace(new CatalogIndex(groups.slice(2)), mark)).toBeUndefined()
  const fragment = vi.fn(async (...args: Parameters<ReaderApi['fragment']>) => ({
    ...(await api.fragment(...args)),
    cth: args[1].cth,
    label: mark.label,
  }))
  const source = { ...api, tree: () => Promise.resolve(groups), fragment }
  const { container } = render(ReaderScreen, { pkg, api: source })
  await waitFor(() => expect(container.querySelector('h1')).toHaveTextContent('CTH 547.1'))
  expect(fragment).toHaveBeenCalledExactlyOnceWith(pkg, key)
  expect(screen.queryByText('CTH 547')).toBeNull()
  await fireEvent.click(screen.getByText('CTH 547.10'))
  await fireEvent.click(container.querySelectorAll('.frag')[1])
  await waitFor(() =>
    expect(fragment).toHaveBeenLastCalledWith(pkg, { cth: '547.10', id: '547.10' }),
  )
})

it.each([false, 0, '', [' 547.1'], ['547.\n1']].map((folded) => ({ folded })))(
  'отбрасывает поврежденное folded=$folded, не теряя место и закладки',
  ({ folded }) => {
    const tree = { open: [1], query: '', scrollTop: 1, folded }
    const saved = { last: place, bookmarks: [place], tree }
    localStorage.setItem(sessionKey(pkg), JSON.stringify(saved))
    const session = readSession(pkg)
    expect(session.tree).toBeUndefined()
    expect(session.last).toEqual(place)
    expect(session.bookmarks).toEqual([place])
  },
)

it('открывает сохраненную рукопись даже при повреждении списка свернутых групп', async () => {
  const tree = { open: [1], query: '', scrollTop: 1, folded: false }
  localStorage.setItem(sessionKey(pkg), JSON.stringify({ last: place, bookmarks: [place], tree }))
  const fragment = vi.fn((...args: Parameters<ReaderApi['fragment']>) => api.fragment(...args))
  render(ReaderScreen, { pkg, api: { ...api, fragment } })
  await waitFor(() => expect(fragment).toHaveBeenCalledExactlyOnceWith(pkg, { cth: 1, id: 'One' }))
  window.dispatchEvent(new Event('pagehide'))
  expect(readSession(pkg).bookmarks).toEqual([place])
  expect(readSession(pkg).tree?.folded).toEqual([])
})

it('разделяет сеансы соседних изданий и копий издания в разных папках', () => {
  expect(sessionKey(pkg)).not.toBe(sessionKey(other))
  expect(sessionKey(pkg)).not.toBe(sessionKey('/copy/TLHdig_Beta_0.4'))
  const saved = {
    last: place,
    bookmarks: [place],
    tree: { open: [1], folded: [2], query: 'Hit', scrollTop: 140 },
    width: 420,
    collapsed: true,
    numbers: true,
  }
  localStorage.setItem(sessionKey(other), JSON.stringify(saved))
  expect(readSession(pkg)).toEqual({
    bookmarks: [],
    width: DEFAULT_TREE_WIDTH,
    collapsed: false,
    numbers: false,
  })
  expect(readSession(other)).toEqual(saved)
})

it('разделяет закладки v1 по сборкам при совпадающем XML и сохраняет исходную запись', async () => {
  const older = { ...place, key: { cth: 1, id: 'beta3:1:0' } }
  const newer = { ...place, key: { cth: 1, id: 'beta4:1:0' } }
  const raw = JSON.stringify({
    last: older,
    bookmarks: [
      older,
      newer,
      { ...newer, fingerprint: 'changed' },
      { ...newer, label: 'Other' },
      { ...newer, key: { ...newer.key, cth: 2 } },
      null,
    ],
    tree: { open: [1], folded: [2], query: 'Hit', scrollTop: 140 },
    width: 420,
    collapsed: true,
    numbers: true,
  })
  localStorage.setItem(legacyKey, raw)
  function start(path: string, mark: Place) {
    const ref = { ...tree[0].fragments[0], id: mark.key.id }
    const fragment = vi.fn(api.fragment.bind(api))
    const source = {
      ...api,
      fragment,
      tree: () => Promise.resolve([{ ...tree[0], fragments: [ref] }]),
    }
    return { ...render(ReaderScreen, { pkg: path, api: source }), fragment }
  }

  const first = start(pkg, newer)
  await screen.findByText('CTH 1')
  await waitFor(() => expect(readSession(pkg).bookmarks).toEqual([newer]))
  expect(first.fragment).not.toHaveBeenCalled()
  first.unmount()
  const saved = readSession(pkg)
  expect(saved.last).toBeUndefined()
  expect(saved.tree).toMatchObject({ open: [], query: '', scrollTop: 0 })
  expect(saved.width).toBe(DEFAULT_TREE_WIDTH)
  expect(saved.collapsed).toBe(false)
  expect(saved.numbers).toBe(false)

  const second = start(other, older)
  await waitFor(() => expect(second.fragment).toHaveBeenCalledWith(other, older.key))
  await screen.findByText('Anitta')
  second.unmount()
  expect(readSession(other).bookmarks).toEqual([older])
  expect(readSession(other).last?.key).toEqual(older.key)
  expect(localStorage.getItem(legacyKey)).toBe(raw)
})

it('переносит старый ключ v1 только для той же сборки и позиции и выдает ключ нового дерева', () => {
  const mark = { ...place, key: { cth: 1, id: 'run:1:0' } }
  localStorage.setItem(legacyKey, JSON.stringify({ last: mark, bookmarks: [mark] }))
  const current = (prefix: string) => ({
    ...tree[0].fragments[0],
    id: prefix + '@' + 'a'.repeat(64),
  })
  const migrate = (...ids: string[]) =>
    legacyPlaces(
      loadSession(pkg).legacy!,
      new CatalogIndex([{ ...tree[0], fragments: ids.map(current) }]),
    )
  const updated = { ...mark, key: { cth: 1, id: current(mark.key.id).id } }
  expect(migrate('run:1:0')).toEqual({ last: updated, bookmarks: [updated] })
  expect(migrate('other:1:0')).toBeUndefined()
  expect(migrate('run:1:1')).toBeUndefined()
  expect(migrate('run:1:0', 'run:1:1')).toBeUndefined()
})

it('не возвращает удаленную закладку из общей записи после перехода на v2', async () => {
  const mark = { ...place, key: { cth: 1, id: 'One' } }
  localStorage.setItem(legacyKey, JSON.stringify({ last: mark, bookmarks: [mark] }))
  localStorage.setItem(sessionKey(pkg), JSON.stringify({ bookmarks: [] }))
  const fragment = vi.fn(api.fragment.bind(api))
  const reopened = render(ReaderScreen, { pkg, api: { ...api, fragment } })
  await screen.findByText('CTH 1')
  await tick()
  window.dispatchEvent(new Event('pagehide'))
  reopened.unmount()
  expect(fragment).not.toHaveBeenCalled()
  expect(readSession(pkg).bookmarks).toEqual([])
})

it('открывает дерево при поврежденной общей записи и не перезаписывает ее', async () => {
  localStorage.setItem(legacyKey, 'broken')
  render(ReaderScreen, { pkg, api })
  await fireEvent.click(await screen.findByText('CTH 1'))
  await fireEvent.click(screen.getByText('One'))
  await screen.findByText('Anitta')
  send('Bookmark')
  expect(readSession(pkg).bookmarks[0].label).toBe('One')
  expect(localStorage.getItem(legacyKey)).toBe('broken')
})

it('сохраняет сторону, масштаб, режим, дерево и закладку, восстанавливает после перезапуска', async () => {
  const first = render(ReaderScreen, { pkg, api })
  await fireEvent.click(await screen.findByText('CTH 1'))
  await fireEvent.click(screen.getByText('One'))
  await screen.findByText('Anitta')
  await fireEvent.click(screen.getByLabelText('Следующая страница'))
  await fireEvent.click(screen.getByLabelText('Увеличить'))
  send('Text')
  await tick()
  send('Bookmark')
  expect(readSession(pkg).bookmarks[0]).toMatchObject({ page: 1, zoom: 1.1, mode: 'text' })
  first.unmount()
  render(ReaderScreen, { pkg, api })
  await screen.findByText('rev. · 2 / 2')
  expect(screen.getByLabelText('Транслитерация')).toHaveAttribute('aria-pressed', 'true')
  expect(screen.getByLabelText('Вернуть масштаб 100%')).toHaveTextContent('110%')
  expect(screen.getByText('Two')).toBeVisible()
})
it('разделяет историю и команды двух панелей, возвращается к системной теме', async () => {
  const { container } = render(ReaderScreen, { pkg, api })
  await fireEvent.click(await screen.findByText('CTH 1'))
  const choose = async (label: string) => {
    await fireEvent.click(container.querySelectorAll('.frag')[label === 'One' ? 0 : 1])
    await waitFor(() => expect(container.querySelector('.active h1')).toHaveTextContent(label))
  }
  await choose('One')
  await choose('Two')
  send('Back')
  await waitFor(() => expect(container.querySelector('h1')).toHaveTextContent('One'))
  send('Forward')
  await waitFor(() => expect(container.querySelector('h1')).toHaveTextContent('Two'))
  send('Compare')
  await tick()
  await choose('One')
  send('Signs')
  await tick()
  expect(container.querySelectorAll('.reader')).toHaveLength(2)
  expect(container.querySelectorAll('.t')).toHaveLength(1)
  send('Compare')
  await tick()
  expect(container.querySelector('h1')).toHaveTextContent('Two')
  send('Dark')
  expect(localStorage.getItem('aruna.theme')).toBe('dark')
  send('System')
  expect(localStorage.getItem('aruna.theme')).toBeNull()
})
it('снимает запоздалую подписку меню после закрытия', async () => {
  const off = vi.fn()
  const { unmount } = render(ReaderScreen, {
    pkg,
    api: {
      ...api,
      menu: (handler: typeof send) => {
        send = handler
        return Promise.resolve(off)
      },
    },
  })
  unmount()
  await tick()
  expect(off).toHaveBeenCalledOnce()
  send('Light')
  expect(localStorage.getItem('aruna.theme')).toBeNull()
})
it('сохраняет вторую панель и общую тему при закрытии первой и повторном сравнении', async () => {
  const { container } = render(ReaderScreen, { pkg, api })
  await fireEvent.click(await screen.findByText('CTH 1'))
  const theme = screen.getByLabelText('Тема оформления')
  const toggle = () => screen.getByLabelText('Сравнение рукописей')
  await fireEvent.click(toggle())
  expect(toggle()).toHaveAttribute('aria-pressed', 'true')
  expect(screen.getByRole('searchbox')).toHaveFocus()
  toggle().focus()
  await tick()
  expect(screen.getByLabelText('Вторая рукопись')).toHaveClass('active')
  await fireEvent.click(screen.getByText('Two'))
  await waitFor(() => expect(container.querySelector('.active h1')).toHaveTextContent('Two'))
  const kept = container.querySelectorAll('.reader')[1]
  await fireEvent.click(screen.getByLabelText('Закрыть первую панель'))
  expect(container.querySelector('.reader')).toBe(kept)
  expect(toggle()).toHaveAttribute('aria-pressed', 'false')
  await fireEvent.click(toggle())
  expect(screen.getByLabelText('Тема оформления')).toBe(theme)
  await fireEvent.click(screen.getByLabelText('Закрыть вторую панель'))
  expect(container.querySelector('.reader')).toBe(kept)
  expect(screen.queryByLabelText('Закрыть первую панель')).toBeNull()
})

it('при массовом переносе не принимает неоднозначную запись и сохраняет порядок', () => {
  const id = 'run:1:0'
  const first = { ...place, key: { cth: 1, id } }
  const last = { ...place, label: 'Two', fingerprint: 'hash-Two', key: { cth: 1, id: 'run:1:1' } }
  const suffix = '@' + 'a'.repeat(64)
  const [one, two] = tree[0].fragments
  const group = {
    ...tree[0],
    fragments: [
      { ...one, id: id + suffix },
      { ...two, id: last.key.id + suffix },
      { ...two, id: 'run:1:2' + suffix },
    ],
  }
  const marks = Array.from({ length: 64 }, (_, line) => ({ ...first, line }))
  const migrated = legacyPlaces(
    { ...readSession(pkg), bookmarks: [...marks, last] },
    new CatalogIndex([group]),
  )
  expect(migrated?.bookmarks).toEqual(
    marks.map((mark) => ({ ...mark, key: { cth: 1, id: id + suffix } })),
  )
})

it('пропускает поврежденные ключи и небезопасные координаты отдельно от целых закладок', () => {
  const bookmarks = [
    place,
    { ...place, line: 2 ** 54 },
    { ...place, fingerprint: '' },
    { ...place, key: { cth: 1, id: '' } },
  ]
  localStorage.setItem(sessionKey(pkg), JSON.stringify({ bookmarks }))
  expect(readSession(pkg).bookmarks).toEqual([place])
})
