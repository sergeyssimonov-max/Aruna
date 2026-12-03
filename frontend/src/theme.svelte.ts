// Выбор читалки сохраняется между запусками и не меняет тему основного окна.
export type Theme = 'light' | 'dark'

const KEY = 'aruna.theme'

const systemTheme = () =>
  typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null

function read(): Theme | null {
  try {
    const value = localStorage.getItem(KEY)
    return value === 'light' || value === 'dark' ? value : null
  } catch {
    return null
  }
}

let choice = $state<Theme | null>(read())
let system = $state(systemTheme()?.matches ?? false)

export const theme = {
  get override() {
    return choice
  },
  /** Действующая тема: явный выбор или то, что говорит система. */
  get current(): Theme {
    return choice ?? (system ? 'dark' : 'light')
  },
  set(next: Theme) {
    choice = next
    try {
      localStorage.setItem(KEY, next)
    } catch {
      // Хранилище недоступно: выбор живет до закрытия окна.
    }
  },
}

/** Следим за системной темой только пока открыта читалка. */
export function watchSystemTheme() {
  const query = systemTheme()
  system = query?.matches ?? false
  const changed = (event: MediaQueryListEvent) => {
    system = event.matches
  }
  query?.addEventListener('change', changed)
  return () => query?.removeEventListener('change', changed)
}
