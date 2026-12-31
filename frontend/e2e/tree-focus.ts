import { expectReader } from './corpus.lifecycle'

export async function checkTreeFocus() {
  await expectReader()
  const requested = await browser.execute(() => {
    const tree = document.querySelector<HTMLElement>('[role="tree"]')!
    const row = tree.querySelectorAll<HTMLElement>('[role="treeitem"]')[8]
    row.focus()
    if (document.activeElement !== row) throw new Error('Не удалось установить фокус на строку')
    row.dataset.focusProbe = 'origin'
    const target = tree.scrollTop + 3200
    tree.scrollTop = target
    // В перекрытом окне WebKit может отложить scroll до следующего кадра.
    // Доставляем событие явно, как в исходном сценарии восстановления.
    tree.dispatchEvent(new Event('scroll'))
    return target
  })
  // Ждем фактического удаления строки.
  await browser.waitUntil(
    () => browser.execute(() => !document.querySelector('[data-focus-probe="origin"]')),
    { timeoutMsg: 'Исходная строка не вышла из виртуального окна' },
  )
  const scroll = await browser.execute(() => {
    const tree = document.querySelector<HTMLElement>('[role="tree"]')!
    if (!tree.contains(document.activeElement)) throw new Error('Дерево потеряло фокус')
    const y = tree.scrollTop
    document.activeElement?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }),
    )
    return y
  })
  expect(scroll).toBe(requested)
  await browser.waitUntil(
    () =>
      browser.execute(
        () => document.activeElement?.matches('[role="tree"] [role="treeitem"]') ?? false,
      ),
    { timeoutMsg: 'После ArrowDown фокус не вернулся на строку дерева' },
  )
  console.info('Tree focus regression: passed')
}
