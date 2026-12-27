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
