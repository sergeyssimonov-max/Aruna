import { expect, it } from 'vitest'
import { fold, searchHeading, searchQuery } from './search-text'

it('сводит составные и разложенные знаки к одному запросу, сохраняя пунктуацию', () => {
  const name = 'Ḫattušili+'
  expect(searchQuery('  ' + name.normalize('NFD') + '  ')).toBe('hattusili+')
  expect(searchQuery(name)).toBe(fold(name.normalize('NFD')))
  expect(searchQuery('  ')).toBe('')
})

it('разрешает клавиатурную запись индексов только в названии группы', () => {
  const heading = searchHeading('CTH 547', 'Ḫe₂ᵃ')
  expect(heading).toContain('he2a')
  expect(heading).toContain('he₂ᵃ')
  expect(heading).not.toContain('547he')
  expect(fold('KBo 2.4₂')).not.toContain('2.42')
})
