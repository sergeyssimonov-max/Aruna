import { expect, it } from 'vitest'
import { newReaderWindow } from '../e2e/reader-window.js'
it('ждет закрытия окна сборки и выбирает новую читалку независимо от порядка окон', () => {
  const previous = new Set(['builder', 'reader'])
  expect(newReaderWindow('builder', previous, ['reader-next', 'builder'])).toBeUndefined()
  expect(newReaderWindow('builder', previous, ['reader', 'main'])).toBeUndefined()
  expect(newReaderWindow('builder', previous, ['reader', 'reader-next'])).toBe('reader-next')
  expect(
    newReaderWindow('builder', new Set(['reader-next', 'builder']), ['reader-next', 'reader']),
  ).toBe('reader')
  expect(newReaderWindow('main', new Set(['main']), ['reader'])).toBe('reader')
})
