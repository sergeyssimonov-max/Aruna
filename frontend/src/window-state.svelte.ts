import type {
  BuildFailure_Serialize as BuildFailure,
  BuildProgress_Serialize as BuildProgress,
  BuildReport,
  CorpusStats_Serialize as CorpusStats,
  Spread_Serialize as Spread,
  XmlSummary,
} from './bindings'

type Library =
  | {
      kind: 'present'
      stats: CorpusStats
      package: string
      markup: XmlSummary | null
    }
  | { kind: 'built'; report: BuildReport; spread: Spread | null; markup: XmlSummary | null }

type Building = {
  kind: 'building'
  control: 'running' | 'stopping' | 'publishing' | 'complete'
  previousPackage: string | null
  progress: BuildProgress | null
  manuscripts: number | null
  groups: number | null
  note: string | null
}

type Screen =
  | Library
  | { kind: 'reader'; package: string }
  | { kind: 'reading' }
  | { kind: 'absent' }
  | { kind: 'unreadable' }
  | Building
  | { kind: 'failed'; failure: BuildFailure }

export class WindowState {
  screen: Screen = $state({ kind: 'reading' })
  destination: string | null = $state(null)
  startupFontCheckFailed = $state(false)
  trouble: string | null = $state(null)
  edition: string | null = $state(null)
  launching = $state(false)

  // Номер текущего задания приходит с первым событием. До него может
  // прийти запоздавшее событие уже завершенного задания.
  private job: number | null = null
  private finished: number | null = null

  begin(chosen: string | null, previousPackage: string | null): void {
    this.destination = chosen
    this.job = null
    this.trouble = null
    this.screen = {
      kind: 'building',
      control: 'running',
      previousPackage,
      progress: null,
      manuscripts: null,
      groups: null,
      note: null,
    }
  }

  requestStop(): Building | undefined {
    const screen = this.screen
    if (screen.kind !== 'building' || screen.control !== 'running') return
    screen.control = 'stopping'
    this.trouble = null
    return screen
  }

  stopFailed(request: Building): void {
    // Пока IPC отвечал, мог начаться другой прогон или неделимая публикация.
    if (this.screen !== request || request.control !== 'stopping') return
    request.control = 'running'
    this.trouble = 'Не удалось передать просьбу об остановке. Нажмите «Отменить» еще раз.'
  }

  advance(event: BuildProgress): void {
    const screen = this.screen
    if (screen.kind !== 'building' || screen.control === 'complete' || event.job === this.finished)
      return
    this.job ??= event.job
    if (event.job !== this.job) return
    // После последней точки отмены запоздалый тик не должен возвращать кнопку.
    // Два поздних события защищают и от потери самого события publishing.
    const publishing =
      event.stage === 'publishing' ||
      event.stage === 'checking-published' ||
      event.stage === 'previous-package-left'
    if (screen.control === 'publishing' && !publishing) return
    if (publishing) {
      screen.control = 'publishing'
      this.trouble = null
    }
    screen.progress = event
    if (event.manuscripts !== null) screen.manuscripts = event.manuscripts
    if (event.groups !== null) screen.groups = event.groups
    if (event.note !== null) screen.note = event.note
  }

  finish(job: number | null = this.job): void {
    this.finished = job
    // Отчет уже получен, но чтение сводки пакета еще может идти.
    if (this.screen.kind === 'building') this.screen.control = 'complete'
  }
}
