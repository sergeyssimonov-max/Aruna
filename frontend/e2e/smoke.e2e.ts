import { execFileSync } from 'node:child_process'
import { basename, join, resolve, sep } from 'node:path'
import type { CorpusLocation } from '../src/bindings'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { editionUpgrade } from './edition-upgrade'
import { checkReaderCopy } from './reader-copy'
import {
  corpusLifecycle,
  expectReader,
  filesBelow,
  launchReader,
  reloadReader,
} from './corpus.lifecycle'

/**
 * Версия, которую приложение обязано о себе сообщать.
 *
 * Читается из манифеста оболочки, а не пишется здесь числом: поле `version`
 * убрано из `tauri.conf.json`, и манифест остался единственным местом, откуда
 * Tauri эту версию берет. Сверка с записанной константой проверяла бы, что
 * никто не менял константу, а не то, что приложение говорит правду о себе.
 */
function shellVersion(): string {
  const manifest = readFileSync(
    fileURLToPath(new URL('../../src-tauri/Cargo.toml', import.meta.url)),
    'utf8',
  )
  const match = manifest.match(/^\s*version\s*=\s*"([^"]+)"/m)
  if (!match) {
    throw new Error('src-tauri/Cargo.toml не объявляет версию')
  }
  return match[1]
}

const upgrading = Boolean(process.env.ARUNA_E2E_PREVIOUS_LIBRARY)

describe('Aruna window', () => {
  if (upgrading) return
  it('opens and shows the interface', async () => {
    if (process.env.ARUNA_E2E_CRASH_STATE) {
      it('keeps keyboard navigation in the tree after the focused row is virtualized away', async () => {
        await expectReader()
        const result = await browser.executeAsync((done) => {
          const tree = document.querySelector<HTMLElement>('[role="tree"]')!
          const row = tree.querySelectorAll<HTMLElement>('.row')[8]!
          row.focus()
          const initiallyFocused = document.activeElement === row
          const requested = tree.scrollTop + 3200
          tree.scrollTop = requested
          tree.dispatchEvent(new Event('scroll'))
          setTimeout(() => {
            const detached = !row.isConnected
            const inside = tree.contains(document.activeElement)
            const scroll = tree.scrollTop
            document.activeElement?.dispatchEvent(
              new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }),
            )
            setTimeout(
              () =>
                done({
                  initiallyFocused,
                  detached,
                  inside,
                  requested,
                  scroll,
                  nextRowFocused: document.activeElement?.matches('[role="treeitem"]') ?? false,
                }),
              0,
            )
          }, 0)
        })
        expect(result).toEqual({
          initiallyFocused: true,
          detached: true,
          inside: true,
          requested: expect.any(Number),
          scroll: expect.any(Number),
          nextRowFocused: true,
        })
        const { requested, scroll } = result as { requested: number; scroll: number }
        expect(scroll).toBe(requested)
      })
    }

    if (process.env.ARUNA_E2E_CRASH_STATE) {
      // The dedicated recovery test below waits for the package verification.
      await expect($('main')).toExist()
      return
    }
    await expect($('[data-testid="primary"]')).toExist()
    await expect($('button=Читать')).not.toExist()
    await expect($('[role="tree"]')).not.toExist()
  })

  it('reaches the Tauri backend', async () => {
    const kind = await browser.tauri.execute(({ core }) => typeof core.invoke)
    expect(kind).toBe('function')
    const version = await browser.tauri.execute(({ core }) => core.invoke('plugin:app|version'))
    expect(version).toBe(shellVersion())
  })

  it('can subscribe to events but cannot send them from the page', async () => {
    const emissions = await browser.tauri.execute(async () => {
      const { event } = (
        window as typeof window & {
          __TAURI__: { event: typeof import('@tauri-apps/api/event') }
        }
      ).__TAURI__
      const unsubscribe = await event.listen('aruna-acl-check', () => {})
      await unsubscribe()
      return await Promise.all(
        [event.emit('aruna-acl-check'), event.emitTo('main', 'aruna-acl-check')].map((result) =>
          result.then(
            () => 'resolved',
            (error: unknown) => String(error),
          ),
        ),
      )
    })
    expect(emissions).toHaveLength(2)
    for (const emission of emissions as string[]) {
      expect(emission).toMatch(/not allowed/i)
    }
  })

  /**
   * Сборка доходит до ядра и возвращается типизированным отказом.
   *
   * Проверяется здесь то, чего не может jsdom: команда действительно
   * зарегистрирована в настоящем приложении, аргумент доезжает в том написании,
   * в котором его ждет Tauri, и отказ пересекает границу структурой, а не
   * строкой.
   *
   * Аргумент за неделю сменил смысл дважды. До 06.09.2026 он назывался
   * `localArchive` и был источником; источник снят решением владельца, и
   * сценарий на время переезжал на `corpus_stats`. Теперь аргумент есть снова и
   * означает другое – папку, куда класть пакет, – а источник по-прежнему один.
   * Отказ на несуществующей папке стоит ровно ту же проверку и не строит
   * ничего: 384 МиБ в чужой папке загрузок и десяток секунд здесь недопустимы.
   *
   * Папка проверяется раньше шрифтов, так что сборка PDF тут не начинается.
   */
  it('carries a typed refusal back from the core', async () => {
    type Refusal = { code: string; retryable: boolean }
    const refusal = await browser.tauri.execute(({ core }) =>
      core
        .invoke('build_corpus', { destination: '/такой-папки-нет' })
        .then(() => ({ code: 'resolved', retryable: false }))
        .catch((error: unknown) => error as { code: string; retryable: boolean }),
    )
    expect((refusal as Refusal).code).toBe('destination_missing')
    expect((refusal as Refusal).retryable).toBe(false)
  })

  /**
   * **Окну выдано только то, что оно зовет** (с 22.09.2026, находка аудита
   * 21.09). Плагины, которыми пользуется одна Rust-сторона, из страницы
   * недостижимы: проверка разрешений стоит в настоящем приложении, и jsdom ее
   * не видит. Вызовы выбраны безвредными – если граница не держит, они только
   * читают. Хранилища здесь больше нет: плагин удален 22.09.2026 целиком.
   */
  it('refuses the page the plugins only the shell uses', async () => {
    const said = await browser.tauri.execute(({ core }) =>
      Promise.all(
        ([['plugin:window-state|filename', {}]] as const).map(([command, args]) =>
          core.invoke(command, args).then(
            () => `${command}: resolved`,
            (error: unknown) => `${command}: ${String(error)}`,
          ),
        ),
      ),
    )
    expect(said).toHaveLength(1)
    for (const line of said as string[]) {
      expect(line).toMatch(/not allowed/i)
    }
  })

  it('does not expose the former browser-opening command', async () => {
    const said = await browser.tauri.execute(({ core }) =>
      core.invoke('open_inventory', { path: '/такого-файла-нет' }).then(
        () => 'resolved',
        (error: unknown) => String(error),
      ),
    )
    expect(said).toMatch(/not found|not allowed/i)
  })

  /** Читающие команды читают только каталог с именем пакета. */
  it('reads nothing but a directory named as the package', async () => {
    const said = await browser.tauri.execute(({ core }) =>
      core.invoke('corpus_stats', { path: '/etc' }).then(
        () => 'resolved',
        (error: unknown) => String(error),
      ),
    )
    expect(said).toBe('это не пакет корпуса')
  })

  /** Остановить нечего — и это не ошибка. */
  it('takes a stop for a build that is not running', async () => {
    const stopped = await browser.tauri.execute(({ core }) =>
      core.invoke('cancel_build').then(
        () => 'ok',
        () => 'rejected',
      ),
    )
    expect(stopped).toBe('ok')
  })
})

if (upgrading) editionUpgrade()
else if (process.env.ARUNA_E2E_CORPUS_CACHE) corpusLifecycle()

if (process.env.ARUNA_E2E_CRASH_STATE) {
  it('launches the reader from the rebuild screen in the native window', async () => {
    await expectReader()
    // Прежний адрес пересборки не должен превращать читалку в окно сборки.
    await browser.execute(() => history.replaceState(null, '', '?rebuild'))
    await reloadReader()
    await expect($('button=Запустить')).not.toExist()
    const reader = await browser.getWindowHandle()
    await browser.tauri.execute(({ core }) => core.invoke('e2e_open_builder'))
    await browser.waitUntil(async () => (await browser.getWindowHandles()).includes('builder'))
    await browser.tauri.switchWindow('builder')
    expect(await browser.getWindowHandle()).not.toBe(reader)
    await $('#app').waitForExist()
    // Размер рамки включает системный заголовок, в отличие от innerHeight.
    const size = () => browser.tauri.execute(({ core }) => core.invoke('e2e_window_size'))
    const initial = await size()
    expect(initial).toEqual([800, 600])
    const launch = await $('button=Запустить')
    await launch.waitForDisplayed()
    const ready = await size()
    expect(ready).toEqual(initial)
    console.info('Окно сборки при открытии и после появления кнопки', initial, ready)
    await launchReader()
    await $('input[type="search"]').setValue('KBo 3.22')
    const fragment = await $('.frag')
    await fragment.waitForDisplayed()
    await fragment.click()
    await $('.sheet').waitForDisplayed()
  }).timeout(600_000)

  it('reads the recovered library and validates the fallback inventory without rebuilding', async () => {
    const reference = process.env.ARUNA_E2E_EXPECTED_LIBRARY
    const isolated = process.env.ARUNA_E2E_ROOT
    if (!reference || !isolated) throw new Error('Missing reader recovery fixture')
    await expectReader()
    const location = (await browser.tauri.execute(({ core }) =>
      core.invoke('corpus_location'),
    )) as CorpusLocation
    expect(location.package).toBe(join(isolated, 'reader-library', basename(reference)))
    expect(location.inventory_exists).toBe(true)
    expect(filesBelow(location.package)).toEqual(filesBelow(reference))
    const html = readFileSync(location.inventory, 'utf8')
    const link = html.match(/href="(\.\/[^"]+\.pdf)"/)?.[1]
    if (!link) throw new Error('Missing PDF link in restored inventory')
    const pdf = resolve(location.package, decodeURIComponent(link))
    if (!pdf.startsWith(location.package + sep)) throw new Error('PDF outside test package')
    const pdfkit = fileURLToPath(
      new URL('../../cli/examples/pdf_gate/pdfkit.swift', import.meta.url),
    )
    const reader = join(isolated, 'pdfkit-reader')
    execFileSync('xcrun', ['swiftc', '-framework', 'PDFKit', pdfkit, '-o', reader])
    const opened = execFileSync(reader, [pdf], { encoding: 'utf8' }).trim().split('\t')
    expect(opened[0]).toBe('OPENED')
    expect(Number(opened[2])).toBeGreaterThan(0)
    await expect($('p.failure')).not.toExist()
  }).timeout(600_000)
}

if (!upgrading && (process.env.ARUNA_E2E_CORPUS_CACHE || process.env.ARUNA_E2E_CRASH_STATE)) {
  describe('Копирование из читалки', () => {
    it('сверяет лист и копию с моделью Rust в трех режимах', checkReaderCopy)
  })
}
