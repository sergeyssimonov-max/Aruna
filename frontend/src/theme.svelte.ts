// Читалка и окно сборки используют одно хранилище WKWebView.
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

function apply(next: Theme | null) {
  choice = next
  if (next) document.documentElement.dataset.theme = next
  else delete document.documentElement.dataset.theme
}

/** Событие storage приходит только в другие окна того же источника. */
export function watchThemeChoice() {
  const sync = (event: StorageEvent) => {
    if (event.key === KEY || event.key === null) apply(read())
  }
  window.addEventListener('storage', sync)
  apply(read())
  return () => window.removeEventListener('storage', sync)
}

export const theme = {
  /** Действующая тема: явный выбор или то, что говорит система. */
  get current(): Theme {
    return choice ?? (system ? 'dark' : 'light')
  },
  set(next: Theme | null) {
    apply(next)
    try {
      if (next) localStorage.setItem(KEY, next)
      else localStorage.removeItem(KEY)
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
