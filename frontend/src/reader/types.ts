import type { CthNode, FragmentDoc, FragmentKey } from '../bindings'

export type {
  CthNode,
  FragmentDoc,
  FragmentKey,
  FragmentMeta,
  FragmentRef,
  Line,
  Page,
  Part,
  PartKind,
} from '../bindings'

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
