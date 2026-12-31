import type { Row } from './catalog-index'

export const ROW = 32
const OVERSCAN = 6

// При смене выдачи scrollTop может еще относиться к длинному списку.
// WebKit также допускает выход за границы при инерционной прокрутке.
export function treeWindow(length: number, scroll: number, height: number) {
  const max = Math.max(0, length * ROW - height)
  const y = Math.max(0, Math.min(scroll, max))
  const top = Math.min(Math.floor(y / ROW), Math.max(0, length - 1))
  return {
    top,
    first: Math.max(0, top - OVERSCAN),
    last: Math.min(length, Math.ceil((y + height) / ROW) + OVERSCAN),
    moreBelow: height > 0 && max > y + 0.5,
  }
}

export function pinnedHeader(top: number, row?: Row) {
  if (row?.kind === 'frag') return row.parent
  return row?.open ? top : -1
}

export function inWindow(index: number, first: number, last: number) {
  return index >= first && index < last
}
