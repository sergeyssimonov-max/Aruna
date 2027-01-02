import type {
  CthNode_Serialize as CthNode,
  FragmentDoc_Serialize as FragmentDoc,
  FragmentKey,
  ReaderAction,
} from '../bindings'

export type {
  Cth,
  ReaderAction,
  CthNode_Serialize as CthNode,
  FragmentDoc_Serialize as FragmentDoc,
  FragmentKey,
  FragmentMeta_Serialize as FragmentMeta,
  FragmentRef_Serialize as FragmentRef,
  Line_Serialize as Line,
  Page_Serialize as Page,
  Part_Serialize as Part,
  PartKind,
} from '../bindings'

export interface ReaderHandle {
  focusText(): void
  flushPosition(): void
}

export interface PageNavigation {
  readonly index: number
  readonly zoom: number
  go(direction: number): Promise<void>
  setZoom(value: number): void
}

export interface ReaderApi {
  menu?(handle: (action: ReaderAction) => void): Promise<() => void>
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
