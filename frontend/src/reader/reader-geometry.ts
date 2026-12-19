// Коллекция остается актуальной при замене страницы. При смене режима
// меняется содержимое строк, сами элементы .pair сохраняются.
export function lineAt(lines: HTMLCollectionOf<Element>, y: number) {
  let lo = 0
  let hi = lines.length
  while (lo < hi) {
    const mid = Math.floor((lo + hi) / 2)
    if (lines[mid].getBoundingClientRect().bottom <= y) lo = mid + 1
    else hi = mid
  }
  return Math.max(0, Math.min(lo, lines.length - 1))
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

// После переноса самая длинная строка может оказаться короче колонки.
// Сдвигаем весь лист вместе с номерами, сохраняя единый левый край строк.
export function centerText(sheet: HTMLElement) {
  const range = document.createRange()
  function align() {
    const box = sheet.getBoundingClientRect()
    let left = Infinity
    let right = -Infinity
    for (const text of sheet.querySelectorAll('.cu, .t')) {
      range.selectNodeContents(text)
      const bounds = range.getBoundingClientRect()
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
