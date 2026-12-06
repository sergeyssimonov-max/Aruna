import { fold } from './fold'
import type { Line, Page, Part } from './types'

import type { Mode as ReadingMode } from './session'
export type Hit = {
  page: number
  line: number
  layer: 'text' | 'signs'
  start: number
  end: number
}

export function labelOf(line: Line): string {
  return line.label ?? line.n?.toString() ?? ''
}

// Каждый фрагмент знает смещение в строке. Поиск может пересечь границу
// стилей и слов, при этом выделение не подменяет исходные символы.
export function runs(line: Line, layer: Hit['layer']) {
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
  let offset = 0
  return parts.map((part) => {
    const start = offset
    if (part.k !== 'note') offset += part.t.length
    return { part, start }
  })
}

export function matches(pages: Page[], mode: ReadingMode, query: string, exact: boolean) {
  const hits: Hit[] = []
  const key = (s: string) => (exact ? s.normalize('NFC') : fold(s))
  const needle = key(query.trim())
  if (!needle) return hits
  pages.forEach((page, p) =>
    page.lines.forEach((line, i) => {
      for (const layer of ['signs', 'text'] as const) {
        if (mode !== 'both' && mode !== layer) continue
        const value = runs(line, layer)
          .map(({ part }) => (part.k === 'note' ? '' : part.t))
          .join('')
        if (!key(value).includes(needle)) continue
        // В UTF-16 знак клинописи занимает две позиции. Диакритика может
        // занимать еще несколько, даже если при поиске она отброшена.
        let text = ''
        const offsets: number[] = []
        for (const m of value.matchAll(/\P{M}\p{M}*|\p{M}+/gu)) {
          const token = key(m[0])
          text += token
          for (let j = 0; j < token.length; j++) offsets.push(m.index)
        }
        offsets.push(value.length)
        for (
          let at = text.indexOf(needle);
          at >= 0;
          at = text.indexOf(needle, at + needle.length)
        ) {
          hits.push({
            page: p,
            line: i,
            layer,
            start: offsets[at],
            end: offsets[at + needle.length],
          })
        }
      }
    }),
  )
  return hits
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
