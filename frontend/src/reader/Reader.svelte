<script lang="ts">
  import ReaderPage from './ReaderPage.svelte'
  import ReaderToolbar from './ReaderToolbar.svelte'
  import StatusBar from './StatusBar.svelte'
  import type { Mode as ReadingMode, Position } from './session'
  import type { FragmentDoc, PageNavigation, ReaderHandle, WindowApi } from './types'

  interface Props {
    doc: FragmentDoc | null
    revision?: number
    message?: string
    treeShown: boolean
    ontree: () => void
    onpdf: () => void
    savingPdf?: boolean
    windowApi?: WindowApi
    onretry?: () => void
    onfail?: (message: string) => void
    active?: boolean
    secondary?: boolean
    oncompare?: () => void
    onclose?: () => void
    mode?: ReadingMode
    onmode?: (value: ReadingMode) => void
    allNumbers?: boolean
    initial?: Position
    onposition?: (p: Position) => void
  }

  const {
    doc,
    revision,
    message = '',
    treeShown,
    ontree,
    onpdf,
    savingPdf = false,
    windowApi,
    onretry,
    onfail,
    active = true,
    secondary = false,
    oncompare,
    onclose,
    mode: chosen = 'both',
    onmode,
    allNumbers = false,
    initial,
    onposition,
  }: Props = $props()

  let mode = $derived(chosen)
  const suffix = $derived(doc?.detail)
  const siglum = $derived(doc ? doc.label + (suffix ? ' · ' + suffix : '') : '')
  let content = $state.raw<ReaderHandle & { navigation: PageNavigation }>()

  export function flushPosition() {
    content?.flushPosition()
  }

  export function focusText() {
    content?.focusText()
  }

  function chooseMode(value: ReadingMode) {
    mode = value
    onmode?.(value)
  }
</script>

<section class="reader">
  <ReaderToolbar
    {doc}
    {siglum}
    {treeShown}
    {ontree}
    {onpdf}
    {savingPdf}
    {windowApi}
    {onfail}
    {secondary}
    {oncompare}
    comparing={!!onclose}
    {mode}
    onmode={chooseMode}
    navigation={content?.navigation}
  />
  <!-- Повторное открытие той же рукописи тоже восстанавливает свое место.
       Заголовок, нижний бар и кнопки окна принадлежат панели. -->
  {#key revision ?? doc}
    <ReaderPage
      bind:this={content}
      {doc}
      {siglum}
      {message}
      {onretry}
      {onfail}
      {active}
      {secondary}
      {onclose}
      {mode}
      {allNumbers}
      {initial}
      {onposition}
    />
  {/key}
  <StatusBar meta={doc?.meta ?? null} />
</section>

<style>
  .reader {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    height: 100%;
    background: var(--r-paper);
    color: var(--r-ink);
  }
  :where(.reader) :global(:where(header, .ctl, .page-actions) > button) {
    display: grid;
    place-items: center;
    width: 1.9rem;
    height: 1.9rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--r-ink);
    font: inherit;
    cursor: pointer;
  }
  :where(.reader) :global(:where(header, .ctl, .page-actions) > button:hover:not(:disabled)) {
    background: var(--r-sel);
  }
  :where(.reader) :global(:where(header, .ctl, .page-actions) > button:disabled) {
    color: var(--r-lac);
    cursor: default;
  }
  :where(.reader) :global(:where(header, .ctl, .page-actions) > button:focus-visible) {
    outline: 1.5px solid var(--r-ink);
    outline-offset: 2px;
  }
</style>
