// Ответ драйвера может временно содержать оба окна читалки и окно сборки.
export function newReaderWindow(builder: string, previous: ReadonlySet<string>, handles: string[]) {
  if (handles.includes(builder)) return
  return handles.find((id) => !previous.has(id) && (id === 'reader' || id === 'reader-next'))
}
