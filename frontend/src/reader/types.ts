/**
 * Форма данных читального экрана. Когда ядро начнет отдавать дерево и документы,
 * эти типы заменит реэкспорт из `bindings.ts`; числа там будут u32, как и везде на границе.
 */

/** syl – слоговая запись, sum – шумерограмма или аккадограмма, det – детерминатив, lac – скобка или лакуна */
export type PartKind = 'syl' | 'sum' | 'det' | 'lac'

export interface Part {
  t: string
  k: PartKind
}

/** Слово – последовательность частей без пробелов между ними. */
export interface Line {
  n: number
  /** Строка клинописи (Unicode) над транслитерацией; null, если в документе ее нет. */
  cuneiform: string | null
  words: Part[][]
}

/** Одна страница читалки: сторона таблички и ее строки. */
export interface Page {
  side: string
  lines: Line[]
}

/**
 * Реквизиты документа для статусной строки. Ядро ничего не додумывает:
 * чего в XML нет, приходит как null, а окно рисует прочерк (XML-CONTRACT §4).
 */
export interface FragmentMeta {
  lang: string | null
  corpus: string | null
  editor: string | null
  year: string | null
}

/**
 * Фрагмент в дереве. Кроме сиглы (`label`) несет те же реквизиты, что статусная строка,
 * потому что поиск идет по всем атрибутам, как в описи: CTH, sigla, lang, corpus, editor, year.
 * `editorAliases` – прочие написания того же редактора (`presentation::EDITOR_ALIASES`):
 * по ним ищут, но не показывают.
 */
export interface FragmentRef extends FragmentMeta {
  id: string
  label: string
  editorAliases: string[]
}

/** Узел дерева: CTH с названием по Laroche и его фрагментами. */
export interface CthNode {
  cth: number
  name: string
  fragments: FragmentRef[]
}

export interface FragmentKey {
  cth: number
  id: string
}

export interface FragmentDoc {
  key: FragmentKey
  label: string
  cth: number
  cthName: string
  pages: Page[]
  meta: FragmentMeta
  /** PDF в пакете может отсутствовать: тогда кнопка неактивна. */
  pdf: boolean
}

/**
 * Что экран просит у ядра. Ошибка читающих команд – одно предложение (контракт §3),
 * экран показывает его как есть. Реализация появится вместе с командами в Rust.
 */
export interface ReaderApi {
  tree(pkg: string): Promise<CthNode[]>
  fragment(pkg: string, key: FragmentKey): Promise<FragmentDoc>
  /** Открывает диалог сохранения и копирует готовый PDF из пакета. */
  savePdf(pkg: string, key: FragmentKey): Promise<void>
}

/** Управление окном. Если не передано, кнопки окна не рисуются. */
export interface WindowApi {
  minimize(): Promise<void>
  toggleMaximize(): Promise<void>
  toggleFullscreen(): Promise<void>
}
