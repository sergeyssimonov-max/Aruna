import type { BuildFailure_Serialize as BuildFailure } from './bindings.ts'
import texts from './failure-texts.json' with { type: 'json' }

const sentences: Readonly<Record<string, string | undefined>> = texts.sentences
export const detailed: ReadonlySet<string> = new Set(texts.detailed)

const CANCELLED: Record<string, string | undefined> = {
  obtaining: 'Остановлено во время подготовки архива.',
  parsing: 'Остановлено во время чтения архива.',
  exporting: 'Остановлено во время подготовки пакета.',
  validating: 'Остановлено во время проверки временной копии.',
  publishing: 'Остановлено перед самой заменой пакета.',
}

export function explain(failure: BuildFailure): string {
  if (!failure.cancelled) {
    // Эти три команды оболочки уже возвращают утвержденные русские фразы.
    if (['busy', 'interrupted', 'destination_missing', 'edition'].includes(failure.code))
      return failure.message
    return sentences[failure.code] ?? 'Сборка остановилась. Программа не смогла объяснить причину.'
  }
  const stopped = failure.phase === null ? undefined : CANCELLED[failure.phase]
  return `${stopped ?? 'Остановлено.'} Прежний пакет, если он был, остался на месте.`
}
