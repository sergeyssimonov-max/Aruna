import { getCurrentWindow } from '@tauri-apps/api/window'
import type { WindowApi } from './types'

/**
 * Управление окном через Tauri. Не подключено: окно `main` сегодня фиксированное
 * (`resizable: false`, 800×600), а `capabilities/default.json` не разрешает ничего из
 * этого. Чтобы включить, нужны явные правки конфигурации и разрешений:
 * `core:window:allow-minimize`, `core:window:allow-toggle-maximize`,
 * `core:window:allow-is-fullscreen`, `core:window:allow-set-fullscreen`, а также
 * `resizable: true` вместе с denylist плагина window-state (AGENTS.md, «Границы безопасности»).
 */
export function tauriWindow(): WindowApi {
  const win = getCurrentWindow()
  return {
    minimize: () => win.minimize(),
    toggleMaximize: () => win.toggleMaximize(),
    toggleFullscreen: async () => {
      await win.setFullscreen(!(await win.isFullscreen()))
    },
  }
}
