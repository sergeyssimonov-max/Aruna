import { afterEach, expect, it, vi } from 'vitest'
import { lineAt, scrollReports } from './reader-geometry'

afterEach(() => {
  vi.unstubAllGlobals()
})

it('учитывает границы строк и замену страницы в том же окне', () => {
  const stage = document.createElement('div')
  const rows = stage.getElementsByClassName('pair')
  expect(lineAt(rows, 5)).toBe(0)
  for (const bottom of [12, 27, 38]) {
    const row = document.createElement('div')
    row.className = 'pair'
    row.getBoundingClientRect = () => new DOMRect(0, 0, 100, bottom)
    stage.append(row)
  }
  expect(lineAt(rows, -1)).toBe(0)
  expect(lineAt(rows, 12)).toBe(1)
  expect(lineAt(rows, 37)).toBe(2)
  expect(lineAt(rows, 39)).toBe(2)
  stage.lastElementChild?.remove()
  expect(lineAt(rows, 39)).toBe(1)
})

it('объединяет прокрутку, сохраняет последнее положение и отменяет отложенный вызов', () => {
  let callback: () => void = () => undefined
  vi.stubGlobal('requestAnimationFrame', (fn: () => void) => {
    callback = fn
    return 0
  })
  const cancel = vi.fn()
  vi.stubGlobal('cancelAnimationFrame', cancel)
  const report = vi.fn()
  const queue = scrollReports(report)
  queue.scroll()
  queue.scroll()
  queue.scroll()
  expect(report).toHaveBeenCalledTimes(1)
  callback()
  expect(report).toHaveBeenCalledTimes(2)
  queue.scroll()
  queue.scroll()
  queue.flush()
  expect(report).toHaveBeenCalledTimes(4)
  queue.scroll()
  queue.scroll()
  queue.cancel()
  expect(cancel).toHaveBeenCalledWith(0)
  callback()
  expect(report).toHaveBeenCalledTimes(5)
})
