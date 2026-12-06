import type { Line, Part } from './types'

export function labelOf(line: Line): string {
  return line.label ?? line.n?.toString() ?? ''
}

// Сохраняем исходную разметку и пробелы между словами для отображения.
export function runs(line: Line, layer: 'signs' | 'text'): Part[] {
  const parts: Part[] = []
  if (layer === 'signs') {
    if (line.cuParts?.length) parts.push(...line.cuParts)
    else if (line.cuneiform) parts.push({ k: 'syl', t: line.cuneiform })
  } else {
    for (const word of line.words) {
      if (parts.length) parts.push({ k: 'syl', t: ' ' })
      parts.push(...word)
    }
  }
  return parts
}

// Читаем только текстовые слои текущей стороны. В буфер не попадают
// кнопки, служебные подписи, закрытые сноски и скрытый режимом слой.
export function visibleText(scope: HTMLElement) {
  return Array.from(scope.querySelectorAll<HTMLElement>('.cu, .t, .preamble'), (element) => {
    const copy = element.cloneNode(true) as HTMLElement
    for (const button of copy.querySelectorAll('button')) button.remove()
    return copy.textContent?.trim()
  })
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
