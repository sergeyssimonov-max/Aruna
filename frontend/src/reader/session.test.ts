import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte'
import { tick } from 'svelte'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import ReaderScreen from './ReaderScreen.svelte'
import { initialPosition, readSession, resolvePlace, sessionKey, type Place } from './session'
import type { CthNode, ReaderAction, ReaderApi } from './types'

const pkg = '/test/TLHdig_Beta_0.4'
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
  vi.unstubAllGlobals()
  localStorage.clear()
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
