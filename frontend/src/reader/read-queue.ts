// Три чтения позволяют открыть A → B → A без ожидания первого ответа.
// В общий предел входят и вызовы IPC, пережившие закрытие своей панели.
const PER_PANE = 3
const PER_WINDOW = 2 * PER_PANE

export class ReadQueue {
  private total = 0
  private active = new Map<object, number>()
  private waiting = new Map<object, (granted: boolean) => void>()

  cancel(pane: object) {
    this.waiting.get(pane)?.(false)
    this.waiting.delete(pane)
  }

  private reserve(pane: object) {
    const count = this.active.get(pane) ?? 0
    if (count >= PER_PANE || this.total >= PER_WINDOW) return false
    this.active.set(pane, count + 1)
    this.total++
    return true
  }

  private release(pane: object) {
    const count = this.active.get(pane)!
    if (count === 1) this.active.delete(pane)
    else this.active.set(pane, count - 1)
    this.total--
    // Передаем одно место первой панели, не исчерпавшей собственный лимит.
    for (const [next, resume] of this.waiting) {
      if (!this.reserve(next)) continue
      this.waiting.delete(next)
      resume(true)
      break
    }
  }

  async read<T>(pane: object, current: () => boolean, work: () => Promise<T>) {
    if (!this.reserve(pane)) {
      const granted = await new Promise<boolean>((resume) => this.waiting.set(pane, resume))
      if (!granted) return
    }
    try {
      // Панель могли закрыть между передачей места и продолжением после await.
      if (current()) return await work()
    } finally {
      this.release(pane)
    }
  }
}
