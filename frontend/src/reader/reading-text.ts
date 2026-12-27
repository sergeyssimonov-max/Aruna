import type { Mode } from './session'
import type { Line, Page, Part } from './types'

export function labelOf(line: Line): string {
  return line.label ?? line.n?.toString() ?? ''
}

export function citationAddress(siglum: string, side: string | null, line: Line): string {
  const location = [side, labelOf(line)].filter(Boolean).join(' ')
  return [siglum, location].filter(Boolean).join(', ')
}

// В плоский текст Rust входят и закрытые сноски. Лист и обе кнопки
// копирования должны предпочитать непустую разметку одного и того же слоя.
export function signsOf(line: Line): Part[] | string {
  return line.cuParts?.length ? line.cuParts : (line.cuneiform ?? '')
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
function partText(part: Part, expanded: ReadonlySet<Part>): string {
  if (part.k !== 'note') return part.t
  return expanded.has(part) ? '(' + part.t + ')' : ''
}

// Не собираем строки при отрисовке ради проверки доступности кнопки.
function hasText(parts: Part[], expanded: ReadonlySet<Part>) {
  return parts.some((part) => (part.k === 'note' ? expanded.has(part) : /\S/.test(part.t)))
}

export function canCopyLine(line: Line, mode: Mode, expanded: ReadonlySet<Part>): boolean {
  if (mode !== 'text') {
    const signs = signsOf(line)
    if (typeof signs === 'string' ? /\S/.test(signs) : hasText(signs, expanded)) return true
  }
  return mode !== 'signs' && line.words.some((word) => hasText(word, expanded))
}

export function canCopyPage(
  page: Page,
  mode: Mode,
  expanded: ReadonlySet<Part>,
  notes?: Part[],
): boolean {
  return (
    Boolean(notes && hasText(notes, expanded)) ||
    page.lines.some((line) => canCopyLine(line, mode, expanded))
  )
}

export function lineText(line: Line, mode: Mode, expanded: ReadonlySet<Part>): string {
  const join = (parts: Part[]) => parts.map((part) => partText(part, expanded)).join('')
  const layers: string[] = []
  if (mode !== 'text') {
    const signs = signsOf(line)
    layers.push((typeof signs === 'string' ? signs : join(signs)).trim())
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
