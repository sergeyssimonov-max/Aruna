/**
 * Образцы ответа `corpus_stats` для компонентных тестов.
 *
 * С 02.09.2026 тип приходит из Rust через Specta. Оператор `satisfies`
 * проверяет его при компиляции. Значения и явные `null` в ответе сверяем
 * с сериализацией Rust через общий файл `src-tauri/stats-sample.json`
 * в `tests/ipc-shape.test.ts`.
 */
import type { CorpusStats_Serialize as CorpusStats } from './bindings.ts'

type StatsSamples = {
  /** Статистика из манифеста Beta 0.3, включая сведения о шрифтах. */
  readonly manifest: CorpusStats
  /** Обход пустого каталога. Без чтения XML нет сведений о шрифтах. */
  readonly walk: CorpusStats
}

export const STATS_SAMPLE = {
  manifest: {
    manuscripts: 23936,
    groups: 663,
    source: 'manifest',
    spread: {
      largest: { label: 'CTH 832', fragments: 4480 },
      singletons: 116,
      without_cth: 0,
    },
    fonts: {
      not_in_nfc: 78,
      with_private_use: 1269,
      private_use_points: 7,
      anomalies: 0,
    },
  },
  walk: {
    manuscripts: 0,
    groups: 0,
    source: 'walk',
    spread: { largest: null, singletons: 0, without_cth: 0 },
    fonts: null,
  },
} as const satisfies StatsSamples
