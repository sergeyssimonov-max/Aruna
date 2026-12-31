import { ReadQueue } from './read-queue'
import { Pane } from './pane.svelte'

// Панели принадлежат одному окну. При закрытии сохраняем сам объект
// оставшейся панели вместе с ее историей, а не копируем открытый документ.
export class Panels {
  private readonly reads = new ReadQueue()
  items = $state.raw([new Pane(this.reads)])
  active = $state.raw(this.items[0])

  activate(pane: Pane) {
    if (!this.items.includes(pane) || this.active === pane) return false
    this.active = pane
    return true
  }

  split() {
    const [first, second] = this.items
    if (second) return second
    const next = new Pane(this.reads)
    next.mode = first.mode
    next.initial = { page: 0, line: 0, zoom: first.position.zoom }
    next.position = next.initial
    this.items = [first, next]
    this.active = next
    return next
  }

  close(pane: Pane) {
    if (this.items.length !== 2 || !this.items.includes(pane)) return
    const remaining = this.items[0] === pane ? this.items[1] : this.items[0]
    pane.cancel()
    this.items = [remaining]
    this.active = remaining
    return remaining
  }

  cancel() {
    for (const pane of this.items) pane.cancel()
  }
}
