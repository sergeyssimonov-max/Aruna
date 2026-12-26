import type { Mode } from './session'
import type { Line, Part } from './types'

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

// И у цитаты, и у страницы доступность копирования зависит от видимых слоев.
export function canCopyLine(line: Line, mode: Mode): boolean {
  if (mode !== 'text' && hasSigns(line)) return true
  return mode !== 'signs' && line.words.some((word) => word.length > 0)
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

// Читаем всю сторону, включая заэкранные строки и раскрытые примечания.
// В обычной строке нет кнопок. Для остальных пропускаем целиком поддерево
// кнопки, включая значок, но сохраняем текст по обе стороны от нее.
function layerText(element: Element): string {
  if (!element.querySelector('button')) return element.textContent ?? ''
  const walker = document.createTreeWalker(
    element,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
    {
      acceptNode(node) {
        if (node.nodeName === 'BUTTON') return NodeFilter.FILTER_REJECT
        return node.nodeType === Node.TEXT_NODE ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP
      },
    },
  )
  let text = ''
  while (walker.nextNode()) text += walker.currentNode.textContent
  return text
}

export function visibleText(scope: HTMLElement) {
  return Array.from(scope.querySelectorAll('.cu, .t, .preamble'), (element) =>
    layerText(element).trim(),
  )
    .filter(Boolean)
    .join('\n')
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
