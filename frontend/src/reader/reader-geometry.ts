// Ищем первую строку, нижний край которой ниже y. Зазор между строками
// относится к следующей строке, место под последней – к последней.
export function lineAt(lines: HTMLCollectionOf<Element>, y: number, hint?: number) {
  let lo = 0
  let hi = lines.length - 1
  if (hi <= 0) return 0

  // При прокрутке обычно достаточно прежней строки и ее соседа.
  // Переносы и раскрытые примечания меняют границы, поэтому помним только номер.
  if (hint !== undefined && hint >= 0 && hint <= hi) {
    const row = lines[hint].getBoundingClientRect()
    if (y >= row.bottom) {
      if (hint === hi) return hi
      lo = hint + 1
      if (lo === hi || y < lines[lo].getBoundingClientRect().bottom) return lo
      lo++
    } else {
      if (hint === 0 || y >= row.top) return hint
      hi = hint - 1
      const above = lines[hi].getBoundingClientRect()
      if (y >= above.bottom) return hint
      if (y >= above.top) return hi
    }
  }

  // При скачке ищем только в оставшейся части листа.
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2)
    if (lines[mid].getBoundingClientRect().bottom <= y) lo = mid + 1
    else hi = mid
  }
  return lo
}

// Первое событие обрабатываем сразу, последующие объединяем до следующего кадра.
export function scrollReports(report: () => void) {
  let frame: number | undefined
  let pending = false

  function flush() {
    if (frame !== undefined) cancelAnimationFrame(frame)
    frame = undefined
    if (pending) {
      pending = false
      report()
    }
  }

  function scroll() {
    if (frame !== undefined) {
      pending = true
      return
    }
    frame = requestAnimationFrame(flush)
    report()
  }

  function cancel() {
    pending = false
    flush()
  }

  return { scroll, flush, cancel }
}

// Ячейки сетки растягиваются на всю колонку. Вложенные строчные элементы
// охватывают сам текст, который даже на предельной ширине после переноса
// может не дойти до правого края. Номера сдвигаются вместе с листом.
export function centerText(sheet: HTMLElement) {
  // При смене режима страница та же, но один из слоев появляется или исчезает.
  const texts = sheet.getElementsByClassName('ink')
  function align() {
    const box = sheet.getBoundingClientRect()
    let left = Infinity
    let right = -Infinity
    for (const text of texts) {
      const bounds = text.getBoundingClientRect()
      if (!bounds.width) continue
      left = Math.min(left, bounds.left)
      right = Math.max(right, bounds.right)
    }
    const shift = left < right ? (box.left + box.right - left - right) / 2 : 0
    const transform = `translateX(${shift}px)`
    if (sheet.style.transform !== transform) sheet.style.transform = transform
  }
  const observer = new ResizeObserver(align)
  observer.observe(sheet)
  return () => observer.disconnect()
}
