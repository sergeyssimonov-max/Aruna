import userEvent from '@testing-library/user-event'
import { afterEach, expect, it, vi } from 'vitest'

afterEach(() => {
  document.body.replaceChildren()
  vi.unstubAllGlobals()
})

it('moves focus and selection in a native radio group without CSS.escape', async () => {
  vi.stubGlobal('CSS', {})
  expect(typeof globalThis.CSS.escape).toBe('undefined')
  const radios = ['light', 'dark'].map((value) => {
    const input = document.createElement('input')
    input.type = 'radio'
    input.name = 'aruna theme[0]'
    input.value = value
    document.body.append(input)
    return input
  })
  const [light, dark] = radios
  if (!light || !dark) throw new Error('Missing test radios')
  light.checked = true
  light.focus()
  const user = userEvent.setup()
  for (const [key, selected, previous] of [
    ['ArrowRight', dark, light],
    ['ArrowLeft', light, dark],
    ['ArrowDown', dark, light],
    ['ArrowUp', light, dark],
  ] as const) {
    await user.keyboard(`{${key}}`)
    expect(selected).toHaveFocus()
    expect(selected).toBeChecked()
    expect(previous).not.toBeChecked()
  }
})
