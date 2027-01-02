import type { BuildProgress_Serialize as BuildProgress, Stage } from './bindings'

// При добавлении стадии в ядре TypeScript потребует подпись и для нее.
const STAGES: Record<Stage, string> = {
  'cache-unusable': 'Сохранить архив для повторной сборки не удалось',
  'cached-archive-rejected': 'Сохраненная копия архива не прошла проверку',
  'archive-from-cache': 'Использую сохраненную копию архива',
  'zenodo-notice': 'Сведения об издании корпуса',
  'zenodo-unreachable': 'Сведения Zenodo сейчас недоступны',
  'proxy-unusable': 'Подключаюсь к Zenodo напрямую',
  downloading: 'Скачиваю архив',
  'download-retrying': 'Повторяю загрузку',
  'archive-kept': 'Архив сохранен',
  parsing: 'Разбираю архив',
  'entries-skipped': 'Пропускаю посторонние записи архива',
  indexed: 'Составил указатель документов',
  'reading-headers': 'Читаю заголовки документов',
  'headers-read': 'Заголовки прочитаны',
  writing: 'Записываю документы',
  'writing-pdfs': 'Перевожу документы в PDF',
  'checking-package': 'Проверяю, что получилось',
  'waiting-for-publication': 'Жду, пока другой запуск закончит публикацию в эту папку',
  'publishing-without-lock':
    'Этот диск не держит блокировку публикации – публикую без защиты от одновременного запуска',
  publishing: 'Публикую библиотеку',
  'checking-published': 'Проверяю опубликованный пакет',
  'previous-package-left': 'Прежний пакет оставлен на месте',
}

// При неизвестном размере загрузки полоса остается без процента.
// Ноль готовых PDF в начале конвертации, напротив, уже нужно показать.
export function describeProgress(progress: BuildProgress | null) {
  if (!progress) return { stage: 'Начинаю', fraction: null, pdfTally: null }
  const { stage, done, total, built } = progress
  const fraction =
    done !== null && total !== null && total > 0
      ? Math.min(100, Math.round((done / total) * 100))
      : null
  const pdfTally =
    stage === 'writing-pdfs' && done !== null && total !== null && built !== null
      ? { done, total, built }
      : null
  return { stage: STAGES[stage], fraction, pdfTally }
}
