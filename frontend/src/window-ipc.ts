import { explain } from './failure-text'
import { open } from '@tauri-apps/plugin-dialog'
import { commands, events } from './bindings'
import type { WindowState } from './window-state.svelte'

export function windowActions(state: WindowState) {
  let revision = 0
  function subscribe(): () => void {
    let unlisten: (() => void) | null = null
    // Подписка может вернуться уже после закрытия окна.
    let gone = false

    void events.buildProgress
      .listen((event) => {
        if (!gone) state.advance(event.payload)
      })
      .then((stop) => {
        if (gone) {
          stop()
        } else {
          unlisten = stop
        }
      })
      .catch(() => {
        if (!gone) state.trouble = 'Не удалось получать сообщения о ходе сборки.'
      })

    return () => {
      revision++
      gone = true
      unlisten?.()
      unlisten = null
    }
  }

  async function load(mode: 'startup' | 'rebuild'): Promise<void> {
    const reading = ++revision
    void commands
      .startupFontCheckFailed()
      .then((failed) => {
        if (reading === revision) state.startupFontCheckFailed = failed
      })
      .catch(() => {
        // Прерванный вызов ничего не говорит о самих шрифтах.
      })
    try {
      const located = await commands.corpusLocation()
      if (reading !== revision) return
      if (located.status === 'error') {
        state.trouble = located.error
        state.screen = { kind: 'unreadable' }
        return
      }
      state.destination = located.data.destination ?? null
      if (!located.data.package_exists) {
        state.screen = { kind: 'absent' }
        return
      }
      const overview = await commands.corpusOverview(located.data.package)
      if (reading !== revision) return
      const data =
        overview.status === 'ok'
          ? overview.data
          : { stats: { status: 'error' as const, data: overview.error }, edition: null, xml: null }
      if (data.stats.status === 'error') {
        state.trouble = data.stats.data
        state.screen = { kind: 'unreadable' }
        return
      }
      state.edition = data.edition
      const report = {
        kind: 'present' as const,
        stats: data.stats.data,
        package: located.data.package,
        markup: data.xml,
      }
      if (mode === 'startup') {
        await enterReader(located.data.package, () => {
          state.screen = report
        })
      } else {
        state.screen = report
        if (state.edition !== null) void refresh(located.data.package, reading)
      }
    } catch {
      if (reading !== revision) return
      state.trouble = 'Не удалось прочитать сведения о пакете.'
      state.screen = { kind: 'unreadable' }
    }
  }

  async function refresh(path: string, reading: number): Promise<void> {
    try {
      const update = await commands.corpusUpdate(path)
      if (revision !== reading || state.screen.kind !== 'present') return
      if (update.status === 'error') state.trouble = update.error
      else if (update.data) await build(state.destination, path)
    } catch {
      if (revision === reading && state.screen.kind === 'present')
        state.trouble =
          'Не удалось проверить новые издания – сохраненную библиотеку можно читать без сети.'
    }
  }

  async function build(chosen: string | null, updatePath?: string): Promise<void> {
    if (state.launching || state.screen.kind === 'building') return
    const building = ++revision
    const previous =
      updatePath !== undefined && state.screen.kind === 'present' ? state.screen : null
    function failed(failure: import('./bindings').BuildFailure) {
      state.finish()
      if (previous !== null) {
        state.screen = previous
        state.trouble = failure.cancelled
          ? 'Обновление остановлено. Можно открыть прежнюю библиотеку.'
          : explain(failure) + ' Можно открыть прежнюю библиотеку.'
      } else {
        state.screen = { kind: 'failed', failure }
      }
    }
    state.begin(chosen, previous?.package ?? null)
    try {
      const built =
        updatePath === undefined
          ? await commands.buildCorpus(chosen)
          : await commands.buildUpdate(updatePath)
      if (building !== revision) return
      if (built.status === 'ok') {
        state.finish(built.data.job)
        // Итоги сборки дает отчет. Разбивку и пояснения читаем из того пакета,
        // который только что опубликован, в том числе при выборе другой папки.
        const overview = await commands.corpusOverview(built.data.package).catch(() => null)
        if (building !== revision) return
        const summary = overview?.status === 'ok' ? overview.data : null
        state.edition = summary?.edition ?? null
        state.screen = {
          kind: 'built',
          report: built.data,
          spread: summary?.stats.status === 'ok' ? summary.stats.data.spread : null,
          markup: summary?.xml ?? null,
        }
      } else {
        failed(built.error)
      }
    } catch (error: unknown) {
      if (building !== revision) return
      // Опоздавшие события этого прогона возможны и после обрыва моста.
      failed({
        code: 'broken',
        phase: null,
        message: String(error),
        retryable: true,
        cancelled: false,
      })
    }
  }

  /** Папка для пакета. Отмененный выбор – не событие: окно остается как было. */
  async function pickFolder(): Promise<void> {
    // Пока открыт диалог, окно может закрыться или начать другую сборку.
    if (state.launching) return
    const picking = ++revision
    try {
      const chosen = await open({ multiple: false, directory: true })
      if (picking !== revision || chosen === null) {
        return
      }
      await build(chosen)
    } catch {
      if (picking === revision) state.trouble = 'Не удалось открыть окно выбора папки.'
    }
  }

  /**
   * Попросить сборку остановиться – и сказать об этом словом «останавливаю».
   *
   * Подтверждение приходит дважды (§3 контракта): нажатие только подтверждает,
   * что просьбу услышали, а «Остановлено» окно скажет по отказу с `cancelled`,
   * пришедшему из ядра. Если публикация уже началась, решает ее результат.
   */
  async function stop(): Promise<void> {
    const screen = state.screen
    if (screen.kind !== 'building' || screen.control !== 'running') return
    const stopping = revision
    screen.control = 'stopping'
    state.trouble = null
    try {
      await commands.cancelBuild()
    } catch {
      if (stopping !== revision || screen.control !== 'stopping') return
      // `cancel_build` в Rust возвращает unit и отказать не может, так что
      // сюда попадает только сорванный вызов – а значит, никто ничего не
      // просил, и кнопка обязана вернуться.
      screen.control = 'running'
      state.trouble = 'Не удалось передать просьбу об остановке. Нажмите «Отменить» еще раз.'
    }
  }

  async function enterReader(path: string, onStartupFailure?: () => void): Promise<void> {
    if (state.launching) return
    const launching = ++revision
    state.launching = true
    try {
      const result = onStartupFailure
        ? await commands.readerWindow()
        : await commands.launchReader(path)
      if (launching !== revision) return
      if (result.status === 'error') state.trouble = result.error
      else if (onStartupFailure) state.screen = { kind: 'reader', package: path }
    } catch {
      if (launching === revision) state.trouble = 'Не удалось открыть читалку.'
    } finally {
      if (launching === revision) {
        state.launching = false
        if (state.screen.kind !== 'reader') onStartupFailure?.()
      }
    }
  }

  const launch = (path: string) => enterReader(path)

  return { subscribe, load, build, pickFolder, stop, launch }
}
