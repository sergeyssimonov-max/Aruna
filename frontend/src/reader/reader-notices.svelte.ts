// Один таймер на окно. Запоздалый ответ IPC после закрытия игнорируется.
export class ReaderNotices {
  text = $state('')
  private timer?: ReturnType<typeof setTimeout>
  private closed = false

  say = (text: string) => {
    if (this.closed) return
    this.text = text
    clearTimeout(this.timer)
    this.timer = setTimeout(() => (this.text = ''), 3200)
  }

  close() {
    this.closed = true
    clearTimeout(this.timer)
  }
}
