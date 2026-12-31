import { cleanup, fireEvent, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Tree from './Tree.svelte'
import type { TreeState } from './session'
import type { CthNode, FragmentRef } from './types'

interface Navigation {
  snapshot(): TreeState
  restore(state: TreeState): Promise<void>
  focusSearch(): void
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
})

function fragment(id: string, label: string, detail?: string): FragmentRef {
  return {
    id,
    label,
    detail,
    lang: 'Hit',
    corpus: null,
    year: null,
    editor: null,
    editorAliases: [],
  }
}

const tree: CthNode[] = [
  {
    cth: 76,
    name: 'Test',
    fragments: [fragment('a', 'KUB 19.6+', 'TLH'), fragment('b', 'KUB 19.6+', 'SVH · KBo 19.73a+')],
  },
  {
    cth: 832,
    name: 'Fragments',
    fragments: Array.from({ length: 400 }, (_, i) => fragment(String(i), `Fragment ${i}`)),
  },
]

describe('Навигация по дереву', () => {
  it('различает одинаковые сиглы, находит уточнение и открывает правильную запись', async () => {
    const onselect = vi.fn()
    render(Tree, { tree, selected: null, onselect })
    const input = screen.getByRole('searchbox')
    await userEvent.type(input, 'KUB 19.6+')
    expect(screen.getByText('Найдено рукописей – 2')).toBeVisible()
    expect(screen.getAllByText('KUB 19.6+')).toHaveLength(2)
    await fireEvent.input(input, { target: { value: 'KBo 19.73a+' } })
    expect(screen.getByText('Найдено рукописей – 1')).toBeVisible()
    await userEvent.click(screen.getByText('SVH · KBo 19.73a+'))
    expect(onselect).toHaveBeenCalledWith({ cth: 76, id: 'b' })
  })

  it('сворачивает найденные группы независимо от обычного дерева и сохраняет число совпадений', async () => {
    const { component }: { component: Navigation } = render(Tree, {
      tree,
      selected: null,
      onselect: vi.fn(),
    })
    await userEvent.click(screen.getByText('CTH 76'))
    await userEvent.type(screen.getByRole('searchbox'), 'hit')
    await userEvent.click(screen.getByRole('button', { name: 'Свернуть все группы' }))
    expect(screen.getByText('Найдено рукописей – 402')).toBeVisible()
    expect(screen.getAllByRole('treeitem')).toHaveLength(2)
    const saved = component.snapshot()
    await userEvent.click(screen.getByText('CTH 832'))
    expect(screen.getByText('Fragment 0')).toBeVisible()
    await component.restore(saved)
    expect(screen.getAllByRole('treeitem')).toHaveLength(2)
    component.focusSearch()
    await userEvent.keyboard('{Escape}')
    expect(screen.getByText('TLH')).toBeVisible()
    expect(screen.queryByText('Fragment 0')).not.toBeInTheDocument()
  })

  it('показывает выбранную рукопись после очистки запроса и держит один заголовок при прокрутке', async () => {
    const onchange = vi.fn()
    const { component }: { component: Navigation } = render(Tree, {
      tree,
      selected: { cth: 832, id: '360' },
      onselect: vi.fn(),
      onchange,
    })
    const input = screen.getByRole('searchbox')
    await userEvent.type(input, 'нет совпадений')
    expect(screen.getByText('Ничего не найдено.')).toBeVisible()
    await userEvent.clear(input)
    expect(screen.getByRole('treeitem', { selected: true })).toHaveTextContent('Fragment 360')
    const viewport = screen.getByRole('tree')
    viewport.scrollTop = 3200
    await fireEvent.scroll(viewport)
    expect(screen.getByText('CTH 832').closest('button')).toHaveClass('stuck')
    expect(screen.getAllByRole('treeitem').length).toBeLessThan(40)
    expect(component.snapshot().scrollTop).toBe(3200)
    expect(onchange).toHaveBeenCalled()
    await userEvent.click(screen.getByText('CTH 832'))
    expect(screen.getByText('CTH 832').closest('button')).toHaveAttribute('aria-expanded', 'false')
  })

  it('переходит от группы к дочерней строке и обратно стрелками в результатах поиска', async () => {
    render(Tree, { tree, selected: null, onselect: vi.fn() })
    await userEvent.type(screen.getByRole('searchbox'), 'KUB')
    await userEvent.keyboard('{ArrowDown}{ArrowRight}')
    expect(screen.getByText('TLH').closest('button')).toHaveFocus()
    await userEvent.keyboard('{ArrowLeft}{ArrowLeft}')
    const header = screen.getByText('CTH 76').closest('button')
    expect(header).toHaveFocus()
    expect(header).toHaveAttribute('aria-expanded', 'false')
  })
})

it('после нескольких прокруток стрелка идет от последнего окна, не возвращая старую строку', async () => {
  render(Tree, { tree, selected: null, onselect: vi.fn() })
  await userEvent.click(screen.getByText('CTH 832'))
  const viewport = screen.getByRole('tree')
  screen.getByText('Fragment 0').closest('button')!.focus()
  for (const y of [3200, 6400]) {
    viewport.scrollTop = y
    await fireEvent.scroll(viewport)
    expect(viewport).toHaveFocus()
  }
  await fireEvent.keyDown(viewport, { key: 'ArrowDown' })
  expect(screen.getByText('Fragment 199').closest('button')).toHaveFocus()
})

it('не отбирает фокус у поиска при отложенной навигации', async () => {
  render(Tree, { tree, selected: null, onselect: vi.fn() })
  const item = screen.getAllByRole('treeitem')[0]
  item.focus()
  const pending = fireEvent.keyDown(item, { key: 'ArrowDown' })
  const input = screen.getByRole('searchbox')
  input.focus()
  await pending
  expect(input).toHaveFocus()
})

it('переносит фокус через границу виртуального окна по End и Home', async () => {
  render(Tree, { tree, selected: null, onselect: vi.fn() })
  await userEvent.click(screen.getByText('CTH 832'))
  await userEvent.keyboard('{End}')
  expect(screen.getByText('Fragment 399').closest('button')).toHaveFocus()
  await userEvent.keyboard('{Home}')
  expect(screen.getByText('CTH 76').closest('button')).toHaveFocus()
})
