import { cleanup, render, screen } from '@testing-library/svelte'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

// Система в этом файле темная. Заглушка стоит до импорта модуля темы, потому что он
// читает `matchMedia` при загрузке.
vi.hoisted(() => {
  globalThis.matchMedia = ((query: string) => ({
    matches: query.includes('dark'),
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof matchMedia
})

import ThemeToggle from './reader/ThemeToggle.svelte'

afterEach(cleanup)

describe('ThemeToggle', () => {
  it('без явного выбора показывает тему системы и ничего не ставит на корень', () => {
    render(ThemeToggle)
    expect(screen.getByRole('radio', { name: 'Ночная тема' })).toBeChecked()
    expect(screen.getByRole('radio', { name: 'Дневная тема' })).not.toBeChecked()
    expect(document.documentElement.dataset.theme).toBeUndefined()
  })

  it('дневная тема ставится явно, запоминается и перекрывает систему', async () => {
    render(ThemeToggle)
    await userEvent.click(screen.getByRole('radio', { name: 'Дневная тема' }))
    expect(screen.getByRole('radio', { name: 'Дневная тема' })).toBeChecked()
    expect(document.documentElement.dataset.theme).toBeUndefined()
    expect(localStorage.getItem('aruna.theme')).toBe('light')
  })

  it('ночная тема возвращается тем же переключателем', async () => {
    render(ThemeToggle)
    await userEvent.click(screen.getByRole('radio', { name: 'Ночная тема' }))
    expect(screen.getByRole('radio', { name: 'Ночная тема' })).toBeChecked()
    expect(document.documentElement.dataset.theme).toBeUndefined()
    expect(localStorage.getItem('aruna.theme')).toBe('dark')
  })
})
