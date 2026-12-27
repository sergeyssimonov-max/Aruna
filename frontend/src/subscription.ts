// Регистрация Tauri завершается асинхронно. Владелец получает синхронную
// функцию очистки, даже если окно закроется до ответа listen.
export function subscribeUntilClosed<T>(
  listen: (deliver: (value: T) => void) => Promise<() => void>,
  receive: (value: T) => void,
  report: () => void,
) {
  let closed = false
  let stop: (() => void) | undefined
  async function connect() {
    try {
      const off = await listen((value) => {
        if (!closed) receive(value)
      })
      if (closed) off()
      else stop = off
    } catch {
      if (!closed) report()
    }
  }

  void connect()
  return () => {
    if (closed) return
    closed = true
    stop?.()
    stop = undefined
  }
}
