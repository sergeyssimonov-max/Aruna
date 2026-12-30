import { theme } from '../theme.svelte'
import type { Pane } from './pane.svelte'
import type { Panels } from './panels.svelte'
import type { ReaderApi, ReaderAction } from './types'

export function applyDisplay(cmd: ReaderAction, pane: Pane) {
  switch (cmd) {
    case 'Both':
      pane.mode = 'both'
      break
    case 'Text':
      pane.mode = 'text'
      break
    case 'Signs':
      pane.mode = 'signs'
      break
    case 'System':
      theme.set(null)
      break
    case 'Light':
      theme.set('light')
      break
    case 'Dark':
      theme.set('dark')
      break
    default:
      return false
  }
  return true
}

// Диалог общий для панелей. Ошибка относится только к той версии листа,
// с которой пользователь начал сохранение.
export class PdfDialog {
  busy = $state(false)

  async save(api: ReaderApi, pkg: string, panels: Panels, pane: Pane, say: (text: string) => void) {
    if (!pane.doc || this.busy) return
    this.busy = true
    const revision = pane.revision
    try {
      await api.savePdf(pkg, pane.doc.key)
    } catch (e) {
      if (panels.items.includes(pane) && pane.revision === revision) {
        say(e instanceof Error ? e.message : String(e))
      }
    } finally {
      this.busy = false
    }
  }
}
