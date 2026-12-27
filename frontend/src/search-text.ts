// Окно и автономная опись используют одинаковые правила для букв и индексов.
// Сиглы обычно состоят из ASCII. В этом случае разложение Unicode ничего не меняет.
export function fold(text: string): string {
  if (!/[\u0080-\uffff]/.test(text)) return text.toLowerCase()
  return text.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '')
}

export function searchQuery(input: string): string {
  return fold(input.trim())
}

// Дополнительное написание с клавиатуры допустимо только в заголовке CTH.
// Перевод строки не дает однострочному запросу соединить соседние поля.
export function searchHeading(label: string, title: string): string {
  const keyboard = title.replace(/[ᵃ₀-₉]/g, (index) => index.normalize('NFKD'))
  const fields = keyboard === title ? [label, title] : [label, title, keyboard]
  return fold(fields.join('\n'))
}
