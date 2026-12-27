<script lang="ts">
  import { tick, untrack, onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import { lineAt, scrollReports, centerText } from './reader-geometry'
  import ReaderModes from './ReaderModes.svelte'
  import Note from './Note.svelte'
  import ReadingRow from './ReadingRow.svelte'
  import { canCopyPage, citationAddress, pageText } from './reading-text'
  import { writeText } from './clipboard'
  import {
    clampZoom,
    initialPosition,
    MAX_ZOOM,
    MIN_ZOOM,
    type Mode as ReadingMode,
    type Position,
  } from './session'
  import StatusBar from './StatusBar.svelte'
  import WindowControls from './WindowControls.svelte'
  import type { FragmentDoc, Part, WindowApi } from './types'

  interface Props {
    doc: FragmentDoc | null
    message?: string
    treeShown: boolean
    ontree: () => void
    onpdf: () => void
    savingPdf?: boolean
    windowApi?: WindowApi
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
    message = '',
    treeShown,
    ontree,
    onpdf,
    savingPdf = false,
    windowApi,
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
  const start = untrack(() => initialPosition(doc?.pages ?? [], initial))
  let zoom = $state(start.zoom)
  let stage = $state<HTMLDivElement>()
  const lastIndex = $derived(doc ? doc.pages.length - 1 : 0)
  const id = $derived(doc ? doc.key.cth + '/' + doc.key.id : '')
  let selection = $state.raw({ id: untrack(() => id), page: start.page })
  const index = $derived(selection.id === id ? selection.page : 0)
  const page = $derived(doc?.pages[index])
  const suffix = $derived(doc?.detail)
  const siglum = $derived(doc ? doc.label + (suffix ? ' · ' + suffix : '') : '')
  const description = $derived(
    doc ? 'CTH ' + doc.cth + (doc.cthName ? ' · ' + doc.cthName : '') : '',
  )
  const pageInfo = $derived(
    doc && page ? `${page.side ? page.side + ' · ' : ''}${index + 1} / ${doc.pages.length}` : '',
  )
  // Даже у одной рукописи в двух панелях примечания раскрываются независимо.
  const expanded = new SvelteSet<Part>()
  const notes = $derived(index === 0 ? doc?.notes : undefined)
  const canCopy = $derived(page && canCopyPage(page, mode, expanded, notes))
  let destroyed = false

  const lines = $derived(stage?.getElementsByClassName('pair'))
  const reports = scrollReports(report)

  export function flushPosition() {
    reports.flush()
  }

  let previous: Position | undefined
  function report() {
    if (!stage || !lines || !doc || destroyed) return
    const hint = previous?.page === index ? previous.line : undefined
    const line = lineAt(lines, stage.getBoundingClientRect().top, hint)
    if (previous?.page === index && previous.line === line && previous.zoom === zoom) return
    previous = { page: index, line, zoom }
    onposition?.(previous)
  }

  onMount(() => {
    if (stage && start.line) {
      const line = lines?.[start.line]
      if (line)
        stage.scrollTop += line.getBoundingClientRect().top - stage.getBoundingClientRect().top
    }
    report()
    return () => {
      reports.cancel()
      destroyed = true
    }
  })

  export function focusText() {
    stage?.focus({ preventScroll: true })
  }

  async function go(direction: number, bottom = false) {
    const next = index + direction
    if (!doc || next < 0 || next > lastIndex) return
    reports.cancel()
    const target = { id, page: next }
    selection = target
    await tick()
    if (destroyed || !stage || selection !== target || target.id !== id) return
    stage.scrollTop = bottom ? stage.scrollHeight : 0
    report()
  }

  function scrollScreen(d: number) {
    if (!stage) return
    const left = d > 0 ? stage.scrollHeight - stage.scrollTop - stage.clientHeight : stage.scrollTop
    if (left <= 1) void go(d, d < 0)
    else stage.scrollTop += d * stage.clientHeight * 0.9
  }

  // До следующего обновления DOM у всего ряда жестов один исходный лист.
  // Снимаем положение строки один раз и восстанавливаем после последнего изменения.
  let anchoring = false
  async function keepLine(y?: number) {
    if (anchoring || !stage || !lines || destroyed) return
    const viewport = stage
    const sheet = page
    const anchor = lines[lineAt(lines, y ?? viewport.getBoundingClientRect().top)]
    const top = anchor?.getBoundingClientRect().top
    anchoring = true
    await tick()
    anchoring = false
    if (destroyed || viewport !== stage || sheet !== page) return
    if (anchor?.isConnected && top !== undefined) {
      const shift = anchor.getBoundingClientRect().top - top
      if (shift) viewport.scrollTop += shift
    }
    report()
  }

  function setZoom(value: number, y?: number) {
    const next = clampZoom(Math.round(value * 10) / 10)
    if (zoom === next) return
    zoom = next
    void keepLine(y)
  }

  // Оба источника выбора слоя – меню macOS и кнопки читалки.
  let previousMode = untrack(() => mode)
  $effect.pre(() => {
    if (previousMode === mode) return
    previousMode = mode
    untrack(() => void keepLine())
  })

  function onkeydown(e: KeyboardEvent) {
    if (!active || e.defaultPrevented || e.altKey || document.querySelector('dialog[open]')) return
    if (
      e.target instanceof HTMLInputElement ||
      (e.target instanceof Element && e.target.closest('[role="tree"]'))
    )
      return
    if ((e.metaKey || e.ctrlKey) && !['+', '=', '-', '0'].includes(e.key)) return
    switch (e.key) {
      case 'ArrowRight':
        void go(1)
        break
      case 'ArrowLeft':
        void go(-1)
        break
      case 'PageDown':
        scrollScreen(1)
        break
      case 'PageUp':
        scrollScreen(-1)
        break
      case '+':
      case '=':
        setZoom(zoom + 0.1)
        break
      case '-':
        setZoom(zoom - 0.1)
        break
      case '0':
        setZoom(1)
        break
      default:
        return
    }
    e.preventDefault()
  }

  async function copy(text: string) {
    if (!text.trim()) return
    try {
      await writeText(text)
      if (!destroyed) onfail?.('Текст скопирован.')
    } catch {
      if (!destroyed) onfail?.('Не удалось скопировать текст.')
    }
  }
  // Ctrl или ⌘ и колесо. Обработчик не пассивный: иначе preventDefault не сработает.
  function wheelzoom(node: HTMLElement) {
    const h = (e: WheelEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return
      e.preventDefault()
      if (e.deltaY) setZoom(zoom + (e.deltaY < 0 ? 0.1 : -0.1), e.clientY)
    }
    node.addEventListener('wheel', h, { passive: false })
    return () => node.removeEventListener('wheel', h)
  }
</script>

<svelte:window {onkeydown} />

<section class="reader">
  <header>
    {#if !secondary}
      <button
        type="button"
        class="tree-toggle"
        aria-label={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
        title={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
        aria-pressed={treeShown}
        onclick={ontree}>☰</button
      >
    {/if}
    <h1 class="title" title={doc ? siglum + ' | ' + description : undefined}>
      {#if doc}
        <span>{siglum}</span><span class="divider">|</span><span>CTH {doc.cth}</span
        >{#if doc.cthName}&nbsp;·&nbsp;<span>{doc.cthName}</span>{/if}
      {/if}
    </h1>

    <div class="ctl">
      {#if !secondary && oncompare}
        <button
          type="button"
          class="compare"
          aria-label="Сравнение рукописей"
          aria-pressed={!!onclose}
          title={onclose ? 'Закрыть вторую панель' : 'Сравнить две рукописи'}
          onclick={oncompare}
        >
          <svg
            width="20"
            height="20"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            aria-hidden="true"
          >
            <rect x="2" y="4" width="20" height="16" rx="2" />
            <path d="M12 4v16" />
          </svg>
        </button>
        <span class="sep"></span>
      {/if}
      <ReaderModes
        {mode}
        onmode={(value: ReadingMode) => {
          mode = value
          onmode?.(value)
        }}
      />
      <span class="sep"></span>
      <button
        type="button"
        aria-label="Предыдущая страница"
        title="Предыдущая страница"
        disabled={!doc || index === 0}
        onclick={() => go(-1)}>‹</button
      >
      <output aria-live="polite" class="pg" title={pageInfo}>{pageInfo}</output>
      <button
        type="button"
        aria-label="Следующая страница"
        title="Следующая страница"
        disabled={!doc || index === lastIndex}
        onclick={() => go(1)}>›</button
      >

      <span class="sep"></span>

      <button
        type="button"
        class="zb"
        aria-label="Уменьшить"
        title="Уменьшить"
        disabled={zoom <= MIN_ZOOM}
        onclick={() => setZoom(zoom - 0.1)}>−</button
      >
      <button
        type="button"
        class="z"
        aria-label="Вернуть масштаб 100%"
        title="Вернуть 100%"
        disabled={zoom === 1}
        onclick={() => setZoom(1)}>{Math.round(zoom * 100)}%</button
      >
      <button
        type="button"
        class="zb"
        aria-label="Увеличить"
        title="Увеличить"
        disabled={zoom >= MAX_ZOOM}
        onclick={() => setZoom(zoom + 0.1)}>+</button
      >

      <span class="sep"></span>

      <button
        type="button"
        class="pdf"
        aria-label="Скачать PDF"
        title={doc && !doc.pdf ? 'PDF для этого документа не построен' : 'Скачать PDF'}
        disabled={!doc?.pdf || savingPdf}
        onclick={onpdf}>↓<span>PDF</span></button
      >

      {#if windowApi}
        <span class="sep"></span>
        <WindowControls api={windowApi} {onfail} />
      {/if}
    </div>
  </header>
  <div class="reading-field">
    {#if onclose || page}
      <div class="page-actions">
        {#if onclose}
          {@const label = secondary ? 'Закрыть вторую панель' : 'Закрыть первую панель'}
          <button type="button" aria-label={label} title={label} onclick={onclose}>
            <svg
              width="20"
              height="20"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              aria-hidden="true"
            >
              <path d="M5 5l14 14M19 5L5 19" />
            </svg>
          </button>
        {/if}
        {#if page}
          <button
            type="button"
            class="page-copy"
            aria-label="Копировать текст страницы"
            title="Копировать текст страницы"
            disabled={!canCopy}
            onclick={() => page && copy(pageText(page, mode, expanded, notes))}
          >
            <svg
              width="20"
              height="20"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.8"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
              ><rect x="8" y="3" width="13" height="13" rx="1.8" /><path
                d="M5 8H4.5A1.5 1.5 0 0 0 3 9.5v10A1.5 1.5 0 0 0 4.5 21h10a1.5 1.5 0 0 0 1.5-1.5V19"
              /></svg
            >
          </button>
        {/if}
      </div>
    {/if}
    {#key id}
      <div
        class="pages"
        tabindex="-1"
        bind:this={stage}
        {@attach wheelzoom}
        onscroll={reports.scroll}
      >
        {#if doc && page}
          {#key page}
            {#if notes?.length}
              <aside>
                {#each notes as part, j (j)}
                  <div><Note {part} {expanded} title /></div>
                {/each}
              </aside>
            {/if}
            <article class="sheet" style:--z={zoom} {@attach centerText}>
              {#each page.lines as line, i (i)}
                <ReadingRow
                  {line}
                  {mode}
                  {expanded}
                  {allNumbers}
                  address={citationAddress(siglum, page.side, line)}
                  {copy}
                />
              {/each}
            </article>
          {/key}
        {:else if message}
          <p class="empty">{message}</p>
        {/if}
      </div>
    {/key}
  </div>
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
  header {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.75rem 1.5rem;
    border-bottom: 1px solid var(--r-line);
  }
  /* Интерфейсный шрифт без засечек, тот же, что у дерева и кнопок. Засечки – только в листе. */
  .title {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: inherit;
    color: var(--r-ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .divider {
    margin: 0 0.5em;
    color: var(--r-lac);
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  header button,
  .page-actions button {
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
  header button:hover:not(:disabled),
  .page-actions button:hover:not(:disabled) {
    background: var(--r-sel);
  }
  header button:disabled,
  .page-actions button:disabled {
    color: var(--r-lac);
    cursor: default;
  }
  header button:focus-visible,
  .page-actions button:focus-visible {
    outline: 1.5px solid var(--r-ink);
    outline-offset: 2px;
  }
  .tree-toggle {
    margin-left: -0.4rem;
    color: var(--r-mute);
  }
  .ctl .z {
    width: auto;
    min-width: 3.4rem;
    padding: 0 0.4rem;
    font-size: 1em;
    font-variant-numeric: tabular-nums;
  }
  .ctl .z:disabled {
    color: var(--r-mute);
  }
  .ctl .pdf {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    width: auto;
    padding: 0 0.6rem;
    font-size: 1em;
  }
  .pg {
    min-width: 5.2rem;
    color: var(--r-mute);
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  .sep {
    width: 1px;
    height: 1rem;
    margin: 0 0.4rem;
    background: var(--r-line);
  }

  .reading-field {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .compare {
    padding: 0;
    color: var(--r-mute);
    margin-right: 0.5rem;
  }
  .compare[aria-pressed='true'] {
    background: var(--r-sel);
    color: var(--r-ink);
  }
  .page-copy {
    margin-left: auto;
  }
  .page-actions {
    display: flex;
    flex: none;
    margin: 0.55rem 1rem 0.15rem;
  }
  .page-actions button {
    padding: 0;
    color: var(--r-mute);
  }
  .pages {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  /* Засечки только здесь: хеттский текст на рабочем поле. */
  .sheet {
    /* Центрируем блок по самой длинной строке. Справа оставляем
       такое же место, какое слева занимают номера строк. */
    width: fit-content;
    max-width: min(calc(100% - 3rem), calc(42rem * var(--z)));
    margin: 0.4rem auto 5rem;
    /* В WKWebView сдвиг листа после переноса обходится без второй раскладки. */
    will-change: transform;
    font-family: var(--r-serif);
    font-size: calc(1.2rem * var(--z));
    line-height: 1.6;
    font-kerning: normal;
    text-rendering: optimizeLegibility;
    color: var(--r-ink);
  }
  /*
   * Шрифт клинописи – UllikummiA, тот, что назван в шапке описи. Он не системный, поэтому его
   * загружает правило @font-face: файл лежит в репозитории, и Vite кладет его в сборку окна.
   * Условия шрифта: cli/resources/fonts/UllikummiA-TERMS.txt, docs/FONTS.md.
   */
  @font-face {
    font-family: UllikummiA;
    src: url('../../../cli/resources/fonts/UllikummiA.ttf') format('truetype');
  }
  /* Одинаковая разметка основного текста и раскрытых примечаний. */
  .reader :global([data-k='sum']) {
    font-size: 0.92em;
    letter-spacing: 0.05em;
  }
  .reader :global([data-k='det']),
  .reader :global([data-k='sup']),
  .reader :global([data-k='sub']) {
    font-size: 0.7em;
    line-height: 0;
    vertical-align: super;
  }
  .reader :global([data-k='det']) {
    margin-right: 0.05em;
    color: var(--r-mute);
  }
  .reader :global([data-k='sub']) {
    vertical-align: sub;
  }
  .reader :global([data-k='lac']) {
    color: var(--r-mute);
  }
  .empty {
    margin: 3rem auto;
    max-width: 28rem;
    padding: 0 1.5rem;
    color: var(--r-mute);
    text-align: center;
  }

  aside {
    margin: 1.5rem auto;
    padding: 0 1.5rem;
    max-width: 42rem;
    overflow-wrap: anywhere;
  }
  .pages:focus {
    outline: none;
  }
  @container (max-width: 730px) {
    header {
      flex-wrap: wrap;
      gap: 0.4rem;
      padding: 0.6rem 0.8rem;
    }
    .title {
      flex-basis: calc(100% - 2.5rem);
      min-height: 1.9rem;
      line-height: 1.9rem;
    }
    .ctl {
      flex-wrap: wrap;
      flex: 1 0 100%;
      justify-content: space-between;
    }
    .pg {
      min-width: 3.6rem;
    }
    .sep {
      display: none;
    }
    .ctl .pdf {
      padding: 0 0.25rem;
    }
  }
  @container (max-width: 450px) {
    .pdf span {
      display: none;
    }
    .ctl {
      gap: 0;
    }
    header button {
      width: 1.6rem;
      padding: 0;
    }
    .ctl .z {
      min-width: 3rem;
      padding: 0;
    }
    .sheet {
      max-width: calc(100% - 1rem);
    }
  }
</style>
