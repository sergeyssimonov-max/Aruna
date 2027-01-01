/**
 * Rust сверяет результат генерации Specta с bindings.ts побайтно
 * (the_bindings_are_what_these_commands_produce). Здесь проверяем таблицу
 * команд в документации и данные, с которыми работают компонентные тесты.
 *
 * Образец stats-sample.json проверяет также тест оболочки
 * the_wire_shape_is_the_one_the_window_declares. Читаем файлы с диска
 * в проекте node, где import.meta.url указывает на файл репозитория.
 */
import { describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { commands } from '../src/bindings.ts'
import { STATS_SAMPLE } from '../src/stats.ts'

const SAMPLE = fileURLToPath(new URL('../../src-tauri/stats-sample.json', import.meta.url))
const CONTRACT = new URL('../../docs/FRONTEND-CONTRACT.md', import.meta.url)

const invoke = vi.hoisted(() =>
  vi.fn<(name: string, args?: object) => Promise<void>>().mockResolvedValue(undefined),
)
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

it('таблица команд IPC совпадает с именами и аргументами вызовов окна', async () => {
  // Specta собирает объект аргументов даже без значений. Перехватываем
  // только имена на границе invoke, не обращаясь к приложению.
  for (const command of Object.values(commands)) await Reflect.apply(command, undefined, [])
  const actual = invoke.mock.calls.map(
    ([name, args]) => `${name}(${Object.keys(args ?? {}).join(', ')})`,
  )
  const rows = readFileSync(CONTRACT, 'utf8').matchAll(/^\|[^|\n]+\|\s*`(\w+\([^)]*\))`\s*\|/gm)
  const documented = Array.from(rows, (row) => row[1])
  expect(documented.sort()).toEqual(actual.sort())
})

describe('образец ответа corpus_stats', () => {
  /**
   * Файл читается с диска, а не импортируется: импорт JSON прошел бы через
   * преобразование сборщика, и сверялось бы то, что получилось у Vite, а не
   * то, что написал Rust.
   */
  it('один и тот же в оболочке и в окне', () => {
    expect(JSON.parse(readFileSync(SAMPLE, 'utf8'))).toEqual(STATS_SAMPLE)
  })

  /**
   * **Пустые места приходят как `null`, а не как отсутствующие поля.**
   *
   * Разница видна только на этом образце, и она существенна для окна: строка
   * про письмо корпуса рисуется по `stats.fonts`, и `undefined` вместо `null`
   * прошел бы ту же проверку `{#if}`, но разошелся бы с типом – а тип теперь
   * порожден из Rust, и поле, которого нет, ловится `svelte-check`.
   */
  it('называет отсутствующее отсутствующим', () => {
    const recorded = JSON.parse(readFileSync(SAMPLE, 'utf8'))

    expect(recorded.walk.fonts).toBeNull()
    expect(recorded.walk.spread.largest).toBeNull()
    expect(Object.keys(recorded.walk)).toContain('fonts')
  })
})
