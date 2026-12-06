<script lang="ts">
  import { tick, untrack, onMount } from 'svelte'
  import ReaderModes from './ReaderModes.svelte'
  import Note from './Note.svelte'
  import ReadingRow from './ReadingRow.svelte'
  import { matches, labelOf, visibleText, writeText } from './reading-text'
  import type { Mode as ReadingMode, Position } from './session'
  import StatusBar from './StatusBar.svelte'
  import WindowControls from './WindowControls.svelte'
  import type { FragmentDoc, WindowApi } from './types'

  interface Props {
    doc: FragmentDoc | null
    message?: string
    treeShown: boolean
    ontree: () => void
    onpdf: () => void
    windowApi?: WindowApi
    onfail?: (message: string) => void
    active?: boolean
    secondary?: boolean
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
    windowApi,
    onfail,
    active = true,
    secondary = false,
    mode: chosen = 'both',
    onmode,
    allNumbers = false,
    initial,
    onposition,
  }: Props = $props()

  let mode = $derived(chosen)
  const Z_MIN = 0.7
  const Z_MAX = 2
  const start = untrack(() => initial)
  let zoom = $state(Math.max(Z_MIN, Math.min(Z_MAX, start?.zoom ?? 1)))
  let stage = $state<HTMLDivElement>()
  let find = $state<HTMLInputElement>()
  let searching = $state(false)
  let query = $state('')
  let exact = $state(false)
  const hits = $derived(searching && doc ? matches(doc.pages, mode, query, exact) : [])
  let cursor = $derived(hits.length ? 0 : -1)
  const hit = $derived(hits[cursor])
  const lastIndex = $derived(doc ? doc.pages.length - 1 : 0)
  const id = $derived(doc ? doc.key.cth + '/' + doc.key.id : '')
  const initialId = untrack(() => id)
  let pos = $state({
    id: initialId,
    i: Math.max(
      0,
      Math.min(
        untrack(() => lastIndex),
        start?.page ?? 0,
      ),
    ),
  })
  const index = $derived(pos.id === id ? pos.i : 0)
  const page = $derived(doc?.pages[index])
  const suffix = $derived(doc?.detail)
  const siglum = $derived(doc ? doc.label + (suffix ? ' · ' + suffix : '') : '')
  const description = $derived(
    doc ? 'CTH ' + doc.cth + (doc.cthName ? ' · ' + doc.cthName : '') : '',
  )
  const canCopy = $derived(
    page?.lines.some(
      (l) => (mode !== 'text' && l.cuneiform) || (mode !== 'signs' && l.words.length),
    ),
  )
  let destroyed = false

  function lineAt(y: number) {
    if (!stage) return 0
    const lines = stage.querySelectorAll<HTMLElement>('.pair')
    let lo = 0,
      hi = lines.length
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2)
      if (lines[mid].getBoundingClientRect().bottom <= y) lo = mid + 1
      else hi = mid
    }
    return Math.max(0, Math.min(lo, lines.length - 1))
  }

  function report() {
    if (!stage || !doc || destroyed) return
    onposition?.({ page: index, line: lineAt(stage.getBoundingClientRect().top), zoom })
  }

  onMount(() => {
    if (stage && start?.line) {
      const line = stage.querySelectorAll('.pair')[start.line]
      if (line)
        stage.scrollTop += line.getBoundingClientRect().top - stage.getBoundingClientRect().top
    }
    report()
    return () => {
      destroyed = true
    }
  })

  export function focusText() {
    stage?.focus({ preventScroll: true })
  }

  export async function findText() {
    if (!doc) return
    searching = true
    await tick()
    find?.focus()
    find?.select()
  }

  function closeSearch() {
    searching = false
    focusText()
  }

  async function jump(delta: number) {
    await tick()
    cursor = delta && hits.length ? (cursor + delta + hits.length) % hits.length : 0
    const target = hits[cursor]
    if (!target || destroyed) return
    pos = { id, i: target.page }
    await tick()
    stage?.querySelector('mark')?.scrollIntoView?.({ block: 'center' })
    report()
  }

  async function go(d: number, bottom = false) {
    const i = index + d
    if (!doc || i < 0 || i > lastIndex) return
    pos = { id, i }
    await tick()
    if (stage) stage.scrollTop = bottom ? stage.scrollHeight : 0
    report()
  }

  function scrollScreen(d: number) {
    if (!stage) return
    const left = d > 0 ? stage.scrollHeight - stage.scrollTop - stage.clientHeight : stage.scrollTop
    if (left <= 1) void go(d, d < 0)
    else stage.scrollTop += d * stage.clientHeight * 0.9
  }

  // При смене слоя или масштаба удерживаем строку под указателем
  // или у верхнего края листа, даже если изменились все переносы.
  function anchorAt(y?: number) {
    const viewport = stage
    const anchor =
      viewport?.querySelectorAll('.pair')[lineAt(y ?? viewport.getBoundingClientRect().top)]
    const top = anchor?.getBoundingClientRect().top
    return () => {
      if (viewport && anchor?.isConnected && top !== undefined)
        viewport.scrollTop += anchor.getBoundingClientRect().top - top
      report()
    }
  }

  async function setZoom(value: number, y?: number) {
    const restore = anchorAt(y)
    zoom = Math.min(Z_MAX, Math.max(Z_MIN, Math.round(value * 10) / 10))
    await tick()
    restore()
  }

  // Оба источника выбора слоя – меню macOS и кнопки читалки.
  let previousMode = untrack(() => mode)
  $effect.pre(() => {
    if (previousMode === mode) return
    previousMode = mode
    const restore = anchorAt()
    void tick().then(restore)
  })

  function onkeydown(e: KeyboardEvent) {
    if (!active || e.defaultPrevented || e.altKey || document.querySelector('dialog[open]')) return
    if (
      searching &&
      e.key === 'Escape' &&
      !(e.target instanceof HTMLInputElement && e.target !== find)
    ) {
      e.preventDefault()
      closeSearch()
      return
    }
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
        void setZoom(zoom + 0.1)
        break
      case '-':
        void setZoom(zoom - 0.1)
        break
      case '0':
        void setZoom(1)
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
      if (e.deltaY) void setZoom(zoom + (e.deltaY < 0 ? 0.1 : -0.1), e.clientY)
    }
    node.addEventListener('wheel', h, { passive: false })
    return () => node.removeEventListener('wheel', h)
  }

  // После переноса самая длинная строка может оказаться короче колонки.
  // Сдвигаем весь лист вместе с номерами, сохраняя единый левый край строк.
  function centerText(sheet: HTMLElement) {
    const range = document.createRange()
    function align() {
      const box = sheet.getBoundingClientRect()
      let left = Infinity
      let right = -Infinity
      for (const text of sheet.querySelectorAll('.cu, .t')) {
        range.selectNodeContents(text)
        const bounds = range.getBoundingClientRect()
        if (!bounds.width) continue
        left = Math.min(left, bounds.left)
        right = Math.max(right, bounds.right)
      }
      const shift = left < right ? (box.left + box.right - left - right) / 2 : 0
      sheet.style.transform = `translateX(${shift}px)`
    }
    const observer = new ResizeObserver(align)
    observer.observe(sheet)
    return () => observer.disconnect()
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
      <button
        type="button"
        disabled={!doc}
        title="Поиск в рукописи (⌘F)"
        aria-label="Поиск в рукописи"
        aria-expanded={searching}
        onclick={() => (searching ? closeSearch() : findText())}
      >
        <svg
          width="18"
          height="18"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.8"
          aria-hidden="true"><circle cx="10" cy="10" r="7" /><path d="M15 15l6 6" /></svg
        >
      </button>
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
        disabled={!doc || index === 0}
        onclick={() => go(-1)}>‹</button
      >
      <output aria-live="polite" class="pg"
        >{doc && page
          ? `${page.side ? page.side + ' · ' : ''}${index + 1} / ${doc.pages.length}`
          : ''}</output
      >
      <button
        type="button"
        aria-label="Следующая страница"
        disabled={!doc || index === lastIndex}
        onclick={() => go(1)}>›</button
      >

      <span class="sep"></span>

      <button
        type="button"
        class="zb"
        aria-label="Уменьшить"
        disabled={zoom <= Z_MIN}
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
        disabled={zoom >= Z_MAX}
        onclick={() => setZoom(zoom + 0.1)}>+</button
      >

      <span class="sep"></span>

      <button
        type="button"
        class="pdf"
        aria-label="Скачать PDF"
        title={doc && !doc.pdf ? 'PDF для этого документа не построен' : 'Скачать PDF'}
        disabled={!doc?.pdf}
        onclick={onpdf}>↓<span>PDF</span></button
      >

      {#if windowApi}
        <span class="sep"></span>
        <WindowControls api={windowApi} {onfail} />
      {/if}
    </div>
  </header>
  {#if searching}
    <div class="find" role="search">
      <input
        type="search"
        aria-label="Найти в рукописи"
        placeholder="Найти в рукописи"
        bind:this={find}
        bind:value={query}
        oninput={() => jump(0)}
        onkeydown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault()
            void jump(e.shiftKey ? -1 : 1)
          }
        }}
      />
      <button
        type="button"
        title="Точное совпадение"
        aria-label="Точное совпадение"
        aria-pressed={exact}
        onclick={() => {
          exact = !exact
          void jump(0)
        }}>Aa</button
      >
      <output aria-live="polite">{hits.length ? cursor + 1 : 0} / {hits.length}</output>
      <button
        type="button"
        disabled={!hits.length}
        aria-label="Предыдущее совпадение"
        onclick={() => jump(-1)}>‹</button
      >
      <button
        type="button"
        disabled={!hits.length}
        aria-label="Следующее совпадение"
        onclick={() => jump(1)}>›</button
      >
      <button type="button" aria-label="Закрыть поиск" onclick={closeSearch}>×</button>
    </div>
  {/if}
  <div class="reading-field">
    {#if page}
      <button
        type="button"
        class="page-copy"
        aria-label="Копировать текст страницы"
        title="Копировать текст страницы"
        disabled={!canCopy}
        onclick={() => stage && copy(visibleText(stage))}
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
    {#key id}
      <div class="pages" tabindex="-1" bind:this={stage} {@attach wheelzoom} onscroll={report}>
        {#if doc && page}
          {#key page}
            {#if index === 0 && doc.notes?.length}
              <aside>
                {#each doc.notes as part, j (j)}
                  <div class="preamble"><Note {part} title /></div>
                {/each}
              </aside>
            {/if}
            <article class="sheet" style:--z={zoom} {@attach centerText}>
              {#each page.lines as line, i (i)}
                <ReadingRow
                  {line}
                  {mode}
                  {allNumbers}
                  address={[siglum, [page.side, labelOf(line)].filter(Boolean).join(' ')]
                    .filter(Boolean)
                    .join(', ')}
                  {copy}
                  hit={hit && hit.page === index && hit.line === i ? hit : undefined}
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
  <StatusBar {secondary} meta={doc?.meta ?? null} />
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
  .find button,
  .page-copy {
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
  .find button:hover,
  .find button[aria-pressed='true'],
  .page-copy:hover:not(:disabled) {
    background: var(--r-sel);
  }
  header button:disabled,
  .page-copy:disabled {
    color: var(--r-lac);
    cursor: default;
  }
  header button:focus-visible,
  .page-copy:focus-visible {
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
  .page-copy {
    align-self: flex-end;
    flex: none;
    margin: 0.55rem 1rem 0.15rem;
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
  .find {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    padding: 0.45rem 1rem;
    border-bottom: 1px solid var(--r-line);
    font-variant-numeric: tabular-nums;
    flex-wrap: wrap;
  }
  .find input {
    flex: 1;
    min-width: 6rem;
    background: none;
    color: inherit;
    font: inherit;
    border: 0;
    border-bottom: 1px solid var(--r-line);
  }
  .find button {
    padding: 0;
  }
  .find button:disabled {
    color: var(--r-lac);
  }
  @container (max-width: 730px) {
    header {
      flex-wrap: wrap;
      gap: 0.4rem;
      padding: 0.6rem 0.8rem;
    }
    .title {
      flex-basis: calc(100% - 2.5rem);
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
