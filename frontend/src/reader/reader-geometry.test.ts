import { afterEach, expect, it, vi } from 'vitest'
import { centerText, lineAt, scrollReports } from './reader-geometry'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function page() {
  const sheet = document.createElement('article')
  const observe = vi.fn()
  const disconnect = vi.fn()
  let resize: () => void = () => undefined
  vi.stubGlobal(
    'ResizeObserver',
    class {
      constructor(callback: () => void) {
        resize = callback
      }
      observe = observe
      disconnect = disconnect
    },
  )
  function ink(left: number, width: number) {
    const span = document.createElement('span')
    const rect = vi.fn(() => new DOMRect(left, 0, width, 20))
    span.className = 'ink'
    span.getBoundingClientRect = rect
    sheet.append(span)
    return { span, rect }
  }
  return { sheet, ink, resize: () => resize(), observe, disconnect }
}

it('центрирует общий видимый текст после переноса без Range и повторного поиска узлов', () => {
  const { sheet, ink, resize, observe, disconnect } = page()
  const lookup = vi.spyOn(sheet, 'getElementsByClassName')
  const query = vi.spyOn(sheet, 'querySelectorAll')
  const range = vi.spyOn(document, 'createRange')
  const transform = vi.spyOn(sheet.style, 'transform', 'set')
  // При переносе крайние точки могут принадлежать разным строкам.
  sheet.getBoundingClientRect = () => new DOMRect(20, 0, 460, 200)
  const signs = ink(70, 180)
  const text = ink(100, 300)
  ink(0, 0)
  const detach = centerText(sheet)
  expect(observe).toHaveBeenCalledWith(sheet)
  resize()
  expect(sheet.style.transform).toBe('translateX(15px)')
  resize()
  expect(transform).toHaveBeenCalledTimes(1)
  expect(signs.rect).toHaveBeenCalledTimes(2)
  expect(text.rect).toHaveBeenCalledTimes(2)
  expect(lookup).toHaveBeenCalledTimes(1)
  expect(query).not.toHaveBeenCalled()
  expect(range).not.toHaveBeenCalled()
  detach()
  expect(disconnect).toHaveBeenCalledOnce()
})

it('учитывает смену слоев на том же листе и сбрасывает сдвиг без видимого текста', () => {
  const { sheet, ink, resize } = page()
  sheet.getBoundingClientRect = () => new DOMRect(0, 0, 400, 200)
  const text = ink(50, 280.5)
  const detach = centerText(sheet)
  resize()
  expect(sheet.style.transform).toBe('translateX(9.75px)')
  text.span.remove()
  const signs = ink(50, 320)
  resize()
  expect(sheet.style.transform).toBe('translateX(-10px)')
  expect(text.rect).toHaveBeenCalledOnce()
  signs.span.remove()
  ink(40, 0)
  resize()
  expect(sheet.style.transform).toBe('translateX(0px)')
  detach()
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

it('при плавной прокрутке проверяет только прежнюю строку и ее соседа', () => {
  const stage = document.createElement('div')
  const rows = stage.getElementsByClassName('pair')
  const read = vi.fn((i: number) => new DOMRect(0, i * 40, 100, 30))
  for (let i = 0; i < 120; i++) {
    const row = document.createElement('div')
    row.className = 'pair'
    row.getBoundingClientRect = () => read(i)
    stage.append(row)
  }
  const top = 40 * 50
  expect(lineAt(rows, top + 5, 50)).toBe(50)
  expect(read.mock.calls).toEqual([[50]])
  read.mockClear()
  expect(lineAt(rows, top + 30, 50)).toBe(51)
  expect(read).toHaveBeenCalledTimes(2)
  read.mockClear()
  expect(lineAt(rows, top - 15, 50)).toBe(49)
  expect(read).toHaveBeenCalledTimes(2)
  read.mockClear()
  expect(lineAt(rows, 112 * 40 + 5, 50)).toBe(112)
  expect(read.mock.calls.length).toBeLessThanOrEqual(9)
})

it('после переноса ищет по новым границам, включая зазор и пустые строки', () => {
  const stage = document.createElement('div')
  const rows = stage.getElementsByClassName('pair')
  let boxes = [
    [5, 17.5],
    [22, 38],
    [38, 38],
    [45, 50],
    [55, 74],
  ]
  for (let i = 0; i < boxes.length; i++) {
    const row = document.createElement('div')
    row.className = 'pair'
    row.getBoundingClientRect = () => new DOMRect(0, boxes[i][0], 100, boxes[i][1] - boxes[i][0])
    stage.append(row)
  }
  function checkPositions() {
    for (const y of [-1, 5, 17.5, 18, 22, 37, 38, 45, 50, 59, 74, 100]) {
      const expected = boxes.findIndex(([, bottom]) => bottom > y)
      for (const hint of [undefined, 0, 1, 2, 3, 4, 99]) {
        expect(lineAt(rows, y, hint)).toBe(expected === -1 ? boxes.length - 1 : expected)
      }
    }
  }
  checkPositions()
  boxes = [
    [5, 38],
    [42, 49],
    [51, 60],
    [65, 78],
    [78, 93],
  ]
  checkPositions()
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
