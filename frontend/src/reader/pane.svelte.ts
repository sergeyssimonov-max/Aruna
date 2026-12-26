import { tick } from 'svelte'
import type { FragmentDoc, FragmentKey, ReaderApi } from './types'
import type { Mode, Place, Position } from './session'

export class Pane {
  doc = $state.raw<FragmentDoc | null>(null)
  message = $state('Выберите фрагмент слева.')
  selected = $state.raw<FragmentKey | null>(null)
  // Компонент привязан к панели и сохраняется при смене ее номера.
  reader?: { focusText(): void; flushPosition(): void }
  private layer = $state<Mode>('both')
  private modeRevision = 0
  initial = $state.raw<Position>({ page: 0, line: 0, zoom: 1 })
  position = this.initial
  fingerprint = ''
  revision = $state(0)
  private ticket = 0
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

  cancel() {
    this.ticket++
  }

  updatePosition(next: Position) {
    const { page, line, zoom } = this.position
    if (page === next.page && line === next.line && zoom === next.zoom) return false
    this.position = next
    return true
  }

  previous(direction: 'Back' | 'Forward') {
    return (direction === 'Back' ? this.back : this.forward).at(-1)
  }

  async open(
    api: ReaderApi,
    pkg: string,
    key: FragmentKey,
    fingerprint: string,
    restore?: Place,
    direction?: 'Back' | 'Forward',
  ) {
    const request = ++this.ticket
    const modeRevision = this.modeRevision
    this.selected = key
    if (!this.doc) this.message = 'Открываю…'
    try {
      // До обновления дерева выбор может измениться несколько раз.
      // Уже переданный ядру запрос завершается независимо от панели.
      await tick()
      if (request !== this.ticket) return
      const doc = await api.fragment(pkg, key)
      if (request !== this.ticket) return
      if (doc.key.cth !== key.cth || doc.key.id !== key.id || doc.cth !== key.cth) {
        throw new Error('Из библиотеки получена другая рукопись.')
      }
      // Пока ядро читало XML, можно было прокрутить прежний лист.
      // Доставляем и последнее событие, объединенное до следующего кадра.
      this.reader?.flushPosition()
      const current = this.place()
      if (direction === 'Back') this.back.pop()
      else if (direction === 'Forward') this.forward.pop()
      else this.forward = []
      if (current) {
        const stack = direction === 'Back' ? this.forward : this.back
        stack.push(current)
        if (stack.length > 100) stack.shift()
      }
      const page = Math.max(0, Math.min(restore?.page ?? 0, doc.pages.length - 1))
      const lines = doc.pages[page]?.lines.length ?? 0
      const line = Math.max(0, Math.min(restore?.line ?? 0, lines - 1))
      this.initial = { page, line, zoom: restore?.zoom ?? this.position.zoom }
      this.position = this.initial
      this.fingerprint = fingerprint
      if (restore && this.modeRevision === modeRevision) this.mode = restore.mode
      this.doc = doc
      this.message = ''
      this.revision++
      return true
    } catch (error) {
      if (request !== this.ticket) return
      // При отказе оставляем видимый лист, его позицию и историю без изменений.
      this.selected = this.doc?.key ?? key
      this.message = error instanceof Error ? error.message : String(error)
      return false
    }
  }
}
