import { expect, it, vi } from 'vitest'
import { readerApi } from './api'

const commands = vi.hoisted(() => ({
  corpusTree: vi.fn(),
  corpusFragment: vi.fn(),
  savePdf: vi.fn(),
}))
vi.mock('../bindings', () => ({ commands }))

const pkg = '/library/TLHdig_Beta_0.4'
const key = { cth: 1, id: 'fragment-1' }

it('передает пакет и ключ без изменений и возвращает данные команд', async () => {
  const tree = [{ cth: 1, name: 'Anitta', fragments: [] }]
  const fragment = { key, label: 'KBo 3.22' }
  commands.corpusTree.mockResolvedValueOnce({ status: 'ok', data: tree })
  commands.corpusFragment.mockResolvedValueOnce({ status: 'ok', data: fragment })
  commands.savePdf.mockResolvedValueOnce({ status: 'ok', data: null })
  expect(await readerApi.tree(pkg)).toBe(tree)
  expect(await readerApi.fragment(pkg, key)).toBe(fragment)
  expect(await readerApi.savePdf(pkg, key)).toBeUndefined()
  expect(commands.corpusTree).toHaveBeenCalledWith(pkg)
  expect(commands.corpusFragment).toHaveBeenCalledWith(pkg, 1, key.id)
  expect(commands.savePdf).toHaveBeenCalledWith(pkg, 1, key.id)
})

it('сохраняет предложение ядра в сообщении об ошибке', async () => {
  const error = 'Не удалось прочитать документ.'
  for (const command of Object.values(commands))
    command.mockResolvedValueOnce({ status: 'error', error })
  await expect(readerApi.tree(pkg)).rejects.toEqual(new Error(error))
  await expect(readerApi.fragment(pkg, key)).rejects.toEqual(new Error(error))
  await expect(readerApi.savePdf(pkg, key)).rejects.toEqual(new Error(error))
})
