import type { FragmentDoc, FragmentKey, ReaderApi } from './types'
import type { Mode, Place, Position } from './session'

export class Pane {
  doc = $state.raw<FragmentDoc | null>(null)
  message = $state('Выберите фрагмент слева.')
  selected = $state.raw<FragmentKey | null>(null)
  mode = $state<Mode>('both')
  initial = $state.raw<Position>({ page: 0, line: 0, zoom: 1 })
  position = this.initial
  fingerprint = ''
  revision = $state(0)
  private ticket = 0
  private back: Place[] = []
  private forward: Place[] = []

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
    this.selected = key
    if (!this.doc) this.message = 'Открываю…'
    try {
      const doc = await api.fragment(pkg, key)
      if (request !== this.ticket) return false
      const current = this.place()
      if (direction === 'Back') this.back.pop()
      else if (direction === 'Forward') this.forward.pop()
      else this.forward = []
      if (current) {
        const stack = direction === 'Back' ? this.forward : this.back
        stack.push(current)
        if (stack.length > 100) stack.shift()
      }
      this.initial = restore
        ? { page: restore.page, line: restore.line, zoom: restore.zoom }
        : { page: 0, line: 0, zoom: this.position.zoom }
      this.position = this.initial
      this.fingerprint = fingerprint
      if (restore) this.mode = restore.mode
      this.doc = doc
      this.message = ''
      this.revision++
      return true
    } catch (error) {
      if (request !== this.ticket) return false
      this.doc = null
      this.message = error instanceof Error ? error.message : String(error)
      return false
    }
  }
}
