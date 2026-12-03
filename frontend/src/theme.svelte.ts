// Тема окна: по умолчанию ее выбирает система, явный выбор из переключателя
// перекрывает систему и переживает перезапуск. Палитры лежат в `app.css`, этот модуль
// только ставит `data-theme` на корень и помнит выбор.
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

function apply() {
  if (choice) document.documentElement.dataset.theme = choice
  else delete document.documentElement.dataset.theme
}

export const theme = {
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
    apply()
  },
}

/** Применяет выбор до первого показа окна. При размонтировании App снимает подписку. */
export function initTheme() {
  apply()
  const query = systemTheme()
  system = query?.matches ?? false
  const changed = (event: MediaQueryListEvent) => {
    system = event.matches
  }
  query?.addEventListener('change', changed)
  return () => query?.removeEventListener('change', changed)
}
