import { tick } from 'svelte'
import type { FragmentDoc, FragmentKey, ReaderApi, ReaderHandle } from './types'
import { initialPosition, type Mode, type Place, type Position } from './session'

type Direction = 'Back' | 'Forward'
export type Navigation = { place: Place; source: Direction | 'startup' | 'bookmark' }
const HISTORY_LIMIT = 100
// Серия A → B → A проходит без ожидания. Две панели вместе занимают до шести чтений.
const MAX_ACTIVE_READS = 3

export class Pane {
  doc = $state.raw<FragmentDoc | null>(null)
  message = $state('Выберите фрагмент слева.')
  selected = $state.raw<FragmentKey | null>(null)
  // Компонент привязан к панели и сохраняется при смене ее номера.
  reader = $state.raw<ReaderHandle>()
  private layer = $state<Mode>('both')
  private modeRevision = 0
  initial = $state.raw<Position>({ page: 0, line: 0, zoom: 1 })
  position = this.initial
  fingerprint = ''
  revision = $state(0)
  private ticket = 0
  private reading = 0
  private resume?: () => void
  private back: Place[] = []
  private forward: Place[] = []

  get mode() {
    return this.layer
  }

  set mode(value: Mode) {
    // Даже явный выбор уже показанного слоя важнее сохраненного режима.
    this.modeRevision++
    this.layer = value
  }

  place(): Place | undefined {
    const d = this.doc
    if (!d) return
    const { page, line, zoom } = this.position
    const side = d.pages[page]
    const row = side?.lines[line]
    const address = [
      d.label,
      d.detail,
      'CTH ' + d.cth,
      side?.side ?? 'стр. ' + (page + 1),
      row?.label ?? row?.n ?? 'позиция ' + (line + 1),
    ].filter(Boolean)
    return {
      page,
      line,
      zoom,
      key: d.key,
      label: d.label,
      fingerprint: this.fingerprint,
      mode: this.mode,
      caption: address.join(' · '),
    }
  }

  private wakeWaiting() {
    const resume = this.resume
    this.resume = undefined
    resume?.()
  }

  cancel() {
    this.ticket++
    this.wakeWaiting()
  }

  updatePosition(next: Position) {
    const { page, line, zoom } = this.position
    if (page === next.page && line === next.line && zoom === next.zoom) return false
    this.position = next
    return true
  }

  previous(direction: Direction) {
    return (direction === 'Back' ? this.back : this.forward).at(-1)
  }

  // Меняем историю только после проверки ответа ядра. При обычном выборе
  // рукописи прежний путь вперед больше не относится к текущему переходу.
  private recordTransition(direction?: Direction) {
    const current = this.place()
    if (direction === 'Back') this.back.pop()
    else if (direction === 'Forward') this.forward.pop()
    else this.forward = []

    if (!current) return
    const stack = direction === 'Back' ? this.forward : this.back
    stack.push(current)
    if (stack.length > HISTORY_LIMIT) stack.shift()
  }

  async open(
    api: ReaderApi,
    pkg: string,
    key: FragmentKey,
    fingerprint: string,
    navigation?: Navigation,
  ): Promise<'opened' | 'stale' | 'failed'> {
    const request = ++this.ticket
    this.wakeWaiting()
    const modeRevision = this.modeRevision
    this.selected = key
    if (!this.doc) this.message = 'Открываю…'
    try {
      // До обновления дерева выбор может измениться несколько раз.
      // Уже переданный ядру запрос завершается независимо от панели.
      await tick()
      if (request !== this.ticket) return 'stale'
      if (this.reading >= MAX_ACTIVE_READS) {
        await new Promise<void>((resume) => {
          this.resume = resume
        })
        if (request !== this.ticket) return 'stale'
      }
      this.reading++
      let doc: FragmentDoc
      try {
        doc = await api.fragment(pkg, key)
      } finally {
        this.reading--
        this.wakeWaiting()
      }
      if (request !== this.ticket) return 'stale'
      if (doc.key.cth !== key.cth || doc.key.id !== key.id || doc.cth !== key.cth) {
        throw new Error('Из библиотеки получена другая рукопись.')
      }
      // Пока ядро читало XML, можно было прокрутить прежний лист.
      // Доставляем и последнее событие, объединенное до следующего кадра.
      this.reader?.flushPosition()
      const source = navigation?.source
      this.recordTransition(source === 'Back' || source === 'Forward' ? source : undefined)
      const restore = navigation?.place
      this.initial = initialPosition(doc.pages, restore, this.position.zoom)
      this.position = this.initial
      this.fingerprint = fingerprint
      if (restore && this.modeRevision === modeRevision) this.mode = restore.mode
      this.doc = doc
      this.message = ''
      this.revision++
      return 'opened'
    } catch (error) {
      if (request !== this.ticket) return 'stale'
      // При отказе оставляем видимый лист, его позицию и историю без изменений.
      this.selected = this.doc?.key ?? key
      this.message = error instanceof Error ? error.message : String(error)
      return 'failed'
    }
  }
}
