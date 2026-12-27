import { newReaderWindow } from './reader-window'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { isAbsolute, join, relative } from 'node:path'
import type { BuildFailure, BuildProgress, CorpusLocation, CorpusStats } from '../src/bindings'

declare global {
  interface Window {
    arunaBuildProbe?: {
      events: BuildProgress[]
      publishing: boolean
      stopping: boolean
      unlisten: () => void
    }
  }
}

/** Compare every file, including paths, without retaining the corpus in RAM. */
export function filesBelow(root: string): [string, string][] {
  const files: [string, string][] = []
  const visit = (folder: string) => {
    for (const entry of readdirSync(folder, { withFileTypes: true }).sort((a, b) =>
      a.name.localeCompare(b.name),
    )) {
      const path = join(folder, entry.name)
      if (entry.isDirectory()) visit(path)
      else {
        if (!entry.isFile()) throw new Error(`Unexpected non-file in E2E output: ${path}`)
        files.push([
          relative(root, path),
          createHash('sha256').update(readFileSync(path)).digest('hex'),
        ])
      }
    }
  }
  visit(root)
  return files
}

async function heard(): Promise<BuildProgress[]> {
  return await browser.tauri.execute(() => window.arunaBuildProbe?.events ?? [])
}

// После пересборки старое окно читалки может еще существовать.
export async function launchReader(): Promise<void> {
  const builder = await browser.getWindowHandle()
  const previous = new Set(await browser.getWindowHandles())
  await $('button=Запустить').click()
  let handles: string[] = []
  let reader: string | undefined
  try {
    await browser.waitUntil(async () => {
      handles = await browser.getWindowHandles()
      reader = newReaderWindow(builder, previous, handles)
      return !!reader
    })
  } catch (cause) {
    throw new Error(
      `Переход из ${builder}: окна до запуска [${[...previous]}], после [${handles}]`,
      { cause },
    )
  }
  if (!reader) throw new Error('Не найдено новое окно читалки.')
  await browser.tauri.switchWindow(reader)
  await expectReader()
}

// WebDriver возвращает управление до замены документа в WebKit.
export async function reloadReader(): Promise<void> {
  await browser.execute(() => {
    document.documentElement.dataset.beforeReload = '1'
  })
  await browser.refresh()
  await browser.waitUntil(
    () =>
      browser.execute(
        () => !!document.documentElement && !document.documentElement.dataset.beforeReload,
      ),
    { timeoutMsg: 'WebKit не заменил документ при перезагрузке читалки.' },
  )
  await expectReader()
}

export async function expectReader(): Promise<void> {
  await $('[role="treeitem"]').waitForDisplayed({ timeout: 300_000 })
  await expect($('[data-testid="primary"]')).not.toExist()
  await expect($('button=Читать')).not.toExist()
  await expect($('button=Назад')).not.toExist()
  await expect($('[role="radiogroup"]')).toBeDisplayed()
}

export function corpusLifecycle(): void {
  describe('Aruna native build lifecycle with an isolated corpus cache', () => {
    after(async () => {
      await browser.tauri.execute(async ({ core }) => {
        window.arunaBuildProbe?.unlisten()
        delete window.arunaBuildProbe
        await core.invoke('cancel_build')
      })
    })

    it('publishes a build, refuses a concurrent one and preserves every file after cancellation', async function () {
      // This is a whole-corpus build with PDFs, not part of the 60-second smoke
      // suite. Its own deadline leaves time for a second run cancelled in PDF.
      const root = process.env.ARUNA_E2E_ROOT
      if (!root) throw new Error('The corpus scenario requires the WDIO isolation directory')
      const location = (await browser.tauri.execute(({ core }) =>
        core.invoke('corpus_location'),
      )) as CorpusLocation
      const within = relative(root, location.downloads)
      if (!within || within.startsWith('..') || isAbsolute(within)) {
        throw new Error('The application did not select an isolated downloads directory')
      }
      mkdirSync(location.downloads, { recursive: true })
      writeFileSync(join(location.downloads, 'reader-note.txt'), 'Keep this file unchanged.\n')

      await browser.tauri.execute(async () => {
        const api = window as typeof window & {
          __TAURI__: { event: typeof import('@tauri-apps/api/event') }
        }
        // Короткое состояние остановки может пройти между опросами WebDriver.
        const probe = {
          events: [] as BuildProgress[],
          publishing: false,
          stopping: false,
          unlisten: () => {},
        }
        const unlisten = await api.__TAURI__.event.listen<BuildProgress>(
          'build-progress',
          ({ payload }) => {
            probe.events.push(payload)
          },
        )
        const observer = new MutationObserver(() => {
          const button = document.querySelector<HTMLButtonElement>('[data-testid="primary"]')
          if (!button?.disabled) return
          const status = document.querySelector('.patience')?.textContent ?? ''
          if (button.textContent?.includes('Завершаю') && status.includes('Публикация началась')) {
            probe.publishing = true
          }
          if (button.textContent?.includes('Останавливаю') && status.includes('Остановка может')) {
            probe.stopping = true
          }
        })
        observer.observe(document.body, { childList: true, subtree: true, characterData: true })
        probe.unlisten = () => {
          observer.disconnect()
          unlisten()
        }
        window.arunaBuildProbe = probe
      })

      await $('[data-testid="primary"]').click()
      // Ошибка подготовки (например, отсутствие шрифтов в ресурсах)
      // может произойти до первого события. Показываем причину из окна.
      await browser.waitUntil(
        async () =>
          (await heard()).some(({ stage }) => stage === 'archive-from-cache') ||
          (await $('h1').getText()) === 'Собрать не удалось',
        { timeout: 30_000, timeoutMsg: 'Не получено событие чтения архива из кеша.' },
      )
      if ((await $('h1').getText()) === 'Собрать не удалось') {
        throw new Error(await $('main').getText())
      }
      const first = (await heard()).slice(0, 4)
      expect(first.map(({ stage }) => stage)).toEqual([
        'zenodo-notice',
        'zenodo-notice',
        'zenodo-notice',
        'archive-from-cache',
      ])
      expect(first.slice(0, 3).map(({ note }) => note)).toEqual([
        'Проверяю последнее издание на Zenodo.',
        'Повторно запрашиваю сведения об издании на Zenodo.',
        'Zenodo не подтвердил последнее издание. Использую сохраненный архив Beta 0.4 (2026-11-19).',
      ])
      console.info('Corpus lifecycle: native build is reading the isolated cache')
      const busy = await browser.tauri.execute(({ core }) =>
        core.invoke('build_corpus', { destination: null }).then(
          () => null,
          (failure: unknown) => failure as BuildFailure,
        ),
      )
      expect(busy).toEqual({
        code: 'busy',
        phase: null,
        message: 'сборка уже идет',
        retryable: true,
        cancelled: false,
      })

      await browser.waitUntil(
        async () => {
          const heading = await $('h1').getText()
          if (heading === 'Собрать не удалось') throw new Error(await $('main').getText())
          return heading.endsWith('собрана')
        },
        { timeout: 300_000, interval: 500, timeoutMsg: 'The native build did not finish' },
      )
      const summary = (await $('main').getText()).replace(/\s+/g, ' ')
      for (const text of [
        'Документов – 24 130',
        'Групп CTH – 666',
        'PDF – 24 108',
        'Самая большая группа – CTH 832 (4 490)',
        'Групп из одной рукописи – 115',
        'Не могут быть преобразованы в PDF – 22 из 24 130',
        'В описи ссылка на такой документ открывает его XML.',
      ])
        expect(summary).toContain(text)
      expect(summary).not.toContain('Без PDF')
      await expect($('button=Читать')).not.toExist()
      await expect($('[role="tree"]')).not.toExist()
      const fits = await browser.execute(() => {
        const buttons = Array.from(document.querySelectorAll('button'))
        const content = document.querySelector('.ready')?.getBoundingClientRect()
        const footer = document.querySelector('.foot')?.getBoundingClientRect()
        return (
          !!content &&
          !!footer &&
          content.top >= 0 &&
          content.bottom <= footer.top + 1 &&
          buttons.length === 3 &&
          buttons.every((button) => {
            const box = button.getBoundingClientRect()
            return (
              box.top >= 0 && box.bottom <= innerHeight && box.left >= 0 && box.right <= innerWidth
            )
          })
        )
      })
      expect(fits).toBe(true)
      const completed = await heard()
      expect(new Set(completed.map(({ job }) => job)).size).toBe(1)
      expect(completed.some(({ stage }) => stage === 'downloading')).toBe(false)
      const pdf = completed.filter(({ stage }) => stage === 'writing-pdfs')
      expect(pdf[0]?.built).toBe(0)
      expect(pdf.at(-1)?.done).toBe(pdf.at(-1)?.total)
      expect(pdf.at(-1)?.built).toBe(24108)
      const checked = completed.findIndex(({ stage }) => stage === 'checking-package')
      const publishing = completed.findIndex(({ stage }) => stage === 'publishing')
      const published = completed.findIndex(({ stage }) => stage === 'checking-published')
      expect(checked).toBeGreaterThan(-1)
      expect(publishing).toBeGreaterThan(checked)
      expect(published).toBeGreaterThan(publishing)
      expect(completed[published]?.built).toBe(24108)
      expect(await browser.tauri.execute(() => window.arunaBuildProbe?.publishing)).toBe(true)
      // The edition selected during the build determines the published paths.
      const publishedLocation = (await browser.tauri.execute(({ core }) =>
        core.invoke('corpus_location'),
      )) as CorpusLocation
      expect(publishedLocation.downloads).toBe(location.downloads)
      expect(publishedLocation.package_exists).toBe(true)
      expect(publishedLocation.inventory_exists).toBe(true)
      const stats = (await browser.tauri.execute(
        ({ core }, path) => core.invoke('corpus_stats', { path }),
        publishedLocation.package,
      )) as CorpusStats
      expect(stats.manuscripts).toBe(24130)
      expect(stats.groups).toBe(666)
      expect(readFileSync(publishedLocation.inventory, 'utf8')).toContain('.pdf')
      const beforeCancel = filesBelow(location.downloads)
      expect(beforeCancel.filter(([file]) => file.endsWith('.xml'))).toHaveLength(24130)
      expect(beforeCancel.filter(([file]) => file.endsWith('.pdf'))).toHaveLength(24108)
      // Optional evidence for comparing two revisions on the same corpus.
      // Refuse to overwrite a previous run's evidence.
      const outputManifest = process.env.ARUNA_E2E_OUTPUT_MANIFEST
      if (outputManifest) {
        writeFileSync(outputManifest, `${JSON.stringify(beforeCancel, null, 2)}\n`, { flag: 'wx' })
      }
      console.info('Corpus lifecycle: 24130 XML and 24108 PDF files published')

      await browser.tauri.execute(() => {
        if (window.arunaBuildProbe) window.arunaBuildProbe.events.length = 0
      })
      await $('button=Пересобрать').click()
      await browser.waitUntil(
        async () =>
          (await heard()).some(({ stage, built }) => stage === 'writing-pdfs' && (built ?? 0) > 0),
        { timeout: 60_000, timeoutMsg: 'The next build did not reach the PDF phase' },
      )
      const stopStarted = performance.now()
      await $('[data-testid="primary"]').click()
      await browser.waitUntil(async () => (await $('h1').getText()) === 'Остановлено', {
        timeout: 30_000,
        timeoutMsg: 'Cancellation did not reach the interface',
      })
      console.info(
        `От нажатия до подтверждения остановки с учетом WebDriver – ${Math.round(performance.now() - stopStarted)} мс`,
      )
      expect(await browser.tauri.execute(() => window.arunaBuildProbe?.stopping)).toBe(true)
      const cancelled = await heard()
      expect(new Set(cancelled.map(({ job }) => job)).size).toBe(1)
      expect(cancelled[0]?.job).not.toBe(completed[0]?.job)
      expect(cancelled.some(({ stage }) => stage === 'checking-package')).toBe(false)
      expect(cancelled.some(({ stage }) => stage === 'publishing')).toBe(false)
      expect(cancelled.some(({ stage }) => stage === 'checking-published')).toBe(false)
      expect(filesBelow(location.downloads)).toEqual(beforeCancel)
      await expect($('[data-testid="primary"]')).toBeEnabled()
      console.info('Corpus lifecycle: cancellation preserved every output path and SHA-256')
      await browser.tauri.execute(() => {
        window.arunaBuildProbe?.unlisten()
        delete window.arunaBuildProbe
      })
      // Cancellation leaves the stop screen. A fresh load opens the preserved library.
      await reloadReader()
      // Exercise the embedded driver's special keys across the virtualized tree.
      await $('input[type="search"]').click()
      await browser.keys('ArrowDown')
      await expect($('[data-index="0"]')).toBeFocused()
      await browser.keys('End')
      await expect($(`[data-index="${stats.groups - 1}"]`)).toBeFocused()
      await browser.keys('Home')
      await expect($('[data-index="0"]')).toBeFocused()
      await $('.cth').click()
      await $('.frag').click()
      await $('.sheet').waitForDisplayed()
      console.info('Corpus lifecycle: a fresh load opened the published manuscript in the reader')
    }).timeout(600_000)
  })
}
