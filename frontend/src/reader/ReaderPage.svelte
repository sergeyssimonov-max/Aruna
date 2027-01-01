<script lang="ts">
  import { tick, untrack, onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import { lineAt, scrollReports, centerText } from './reader-geometry'
  import Note from './Note.svelte'
  import ReadingRow from './ReadingRow.svelte'
  import { canCopyPage, citationAddress, pageText } from './reading-text'
  import { writeText } from './clipboard'
  import { clampZoom, initialPosition, type Mode, type Position } from './session'
  import type { FragmentDoc, Part } from './types'

  interface Props {
    doc: FragmentDoc | null
    siglum: string
    message: string
    onretry?: () => void
    onfail?: (message: string) => void
    active: boolean
    secondary: boolean
    onclose?: () => void
    mode: Mode
    allNumbers: boolean
    initial?: Position
    onposition?: (p: Position) => void
  }

  const {
    doc,
    siglum,
    message,
    onretry,
    onfail,
    active,
    secondary,
    onclose,
    mode,
    allNumbers,
    initial,
    onposition,
  }: Props = $props()
  const start = untrack(() => initialPosition(doc?.pages ?? [], initial))
  let zoom = $state(start.zoom)
  let stage = $state<HTMLDivElement>()
  const lastIndex = $derived(doc ? doc.pages.length - 1 : 0)
  let index = $state(start.page)
  const page = $derived(doc?.pages[index])
  export const navigation = {
    get index() {
      return index
    },
    get zoom() {
      return zoom
    },
    go,
    setZoom,
  }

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

  let turn = 0
  async function go(direction: number, bottom = false) {
    const next = index + direction
    if (!doc || next < 0 || next > lastIndex) return
    reports.cancel()
    const request = ++turn
    index = next
    await tick()
    if (destroyed || !stage || request !== turn) return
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

<div class="reading-field">
  {#if onclose || page}
    <div class="page-actions">
      {#if onclose}
        {const label = $derived(secondary ? 'Закрыть вторую панель' : 'Закрыть первую панель')}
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
          >
            <rect x="8" y="3" width="13" height="13" rx="1.8" /><path
              d="M5 8H4.5A1.5 1.5 0 0 0 3 9.5v10A1.5 1.5 0 0 0 4.5 21h10a1.5 1.5 0 0 0 1.5-1.5V19"
            />
          </svg>
        </button>
      {/if}
    </div>
  {/if}
  <div class="pages" tabindex="-1" bind:this={stage} {@attach wheelzoom} onscroll={reports.scroll}>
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
    {:else if message || onretry}
      <div class="empty">
        <p>{message}</p>
        {#if onretry}
          <button type="button" class="control" onclick={onretry}>Повторить загрузку дерева</button>
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .reading-field {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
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
  .reading-field :global([data-k='sum']) {
    font-size: 0.92em;
    letter-spacing: 0.05em;
  }
  .reading-field :global([data-k='det']),
  .reading-field :global([data-k='sup']),
  .reading-field :global([data-k='sub']) {
    font-size: 0.7em;
    line-height: 0;
    vertical-align: super;
  }
  .reading-field :global([data-k='det']) {
    margin-right: 0.05em;
    color: var(--r-mute);
  }
  .reading-field :global([data-k='sub']) {
    vertical-align: sub;
  }
  .reading-field :global([data-k='lac']) {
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
  @container (max-width: 450px) {
    .sheet {
      max-width: calc(100% - 1rem);
    }
  }
</style>
