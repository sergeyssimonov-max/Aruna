import type { Mode } from './session'
import type { Line, Page, Part } from './types'

export function labelOf(line: Line): string {
  return line.label ?? line.n?.toString() ?? ''
}

export function citationAddress(siglum: string, side: string | null, line: Line): string {
  const location = [side, labelOf(line)].filter(Boolean).join(' ')
  return [siglum, location].filter(Boolean).join(', ')
}

export function hasSigns(line: Line): boolean {
  return Boolean(line.cuParts?.length || line.cuneiform)
}

// На macOS 13 WebKit может зависнуть при переносе смеси ▒ и клинописи
// (KUB 23.41+, 200 %). Отделяем серии знаков за пределами основной
// плоскости Unicode. При выводе между сериями нельзя вставлять пробелы.
export function signRuns(value: string): string[] {
  return value.split(/([\u{10000}-\u{10ffff}]+)/u).filter(Boolean)
}

// Межсловный пробел и соседние обычные слоги можно вывести одним
// фрагментом. Сумерограммы, индексы, лакуны и сноски сохраняют свои
// границы. Не изменяем исходные части, их читает и вторая панель.
export function wordRuns(words: Line['words']): Part[] {
  const parts: Part[] = []
  let plain = ''
  function flush() {
    if (plain) parts.push({ k: 'syl', t: plain })
    plain = ''
  }
  for (const [i, word] of words.entries()) {
    if (i) plain += ' '
    for (const part of word) {
      if (part.k === 'syl') plain += part.t
      else {
        flush()
        parts.push(part)
      }
    }
  }
  flush()
  return parts
}

// Rust уже склеил абзацы примечания в part.t через перевод строки.
// В cuneiform попадает и текст закрытых сносок, поэтому при наличии
// разметки берем только cuParts, как при показе строки.
function partText(part: Part, expanded: ReadonlySet<Part>): string {
  if (part.k !== 'note') return part.t
  return expanded.has(part) ? '(' + part.t + ')' : ''
}

// Для доступности кнопок достаточно первого видимого фрагмента.
// Всю строку и страницу собираем только при нажатии.
export function canCopyLine(line: Line, mode: Mode, expanded: ReadonlySet<Part>): boolean {
  const visible = (part: Part) => /\S/.test(partText(part, expanded))
  if (mode !== 'text') {
    if (line.cuParts?.length ? line.cuParts.some(visible) : /\S/.test(line.cuneiform ?? ''))
      return true
  }
  return mode !== 'signs' && line.words.some((word) => word.some(visible))
}

export function lineText(line: Line, mode: Mode, expanded: ReadonlySet<Part>): string {
  const join = (parts: Part[]) => parts.map((part) => partText(part, expanded)).join('')
  const layers: string[] = []
  if (mode !== 'text') {
    const signs = line.cuParts?.length ? join(line.cuParts) : (line.cuneiform ?? '')
    layers.push(signs.trim())
  }
  if (mode !== 'signs') layers.push(line.words.map(join).join(' ').trim())
  return layers.filter(Boolean).join('\n')
}

export function pageText(
  page: Page,
  mode: Mode,
  expanded: ReadonlySet<Part>,
  notes: Part[] = [],
): string {
  const lines = notes.map((note) => partText(note, expanded))
  for (const line of page.lines) lines.push(lineText(line, mode, expanded))
  return lines.filter(Boolean).join('\n')
}

export async function writeText(text: string) {
  if (navigator.clipboard?.writeText) return navigator.clipboard.writeText(text)
  // Старый WKWebView может не предоставлять Clipboard API.
  const field = document.createElement('textarea')
  const previous = document.activeElement
  field.value = text
  field.style.cssText = 'position:fixed;opacity:0;top:0;left:0'
  document.body.append(field)
  try {
    field.select()
    if (!document.execCommand('copy')) throw new Error('Не удалось скопировать текст.')
  } finally {
    field.remove()
    if (previous instanceof HTMLElement) previous.focus({ preventScroll: true })
  }
}
