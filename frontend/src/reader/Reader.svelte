<script lang="ts">
  import StatusBar from './StatusBar.svelte'
  import WindowControls from './WindowControls.svelte'
  import type { FragmentDoc, WindowApi } from './types'

  interface Props {
    doc: FragmentDoc | null
    /** Что сказать, когда документа нет: «Выберите фрагмент слева», «Открываю…», текст ошибки. */
    message?: string
    treeShown: boolean
    ontree: () => void
    onpdf: () => void
    /** Если передано, справа рисуются кнопки окна: свернуть, развернуть, во весь экран. */
    windowApi?: WindowApi
    onfail?: (message: string) => void
  }

  const { doc, message = '', treeShown, ontree, onpdf, windowApi, onfail }: Props = $props()

  const Z_MIN = 0.7
  const Z_MAX = 2

  let zoom = $state(1)
  let stage: HTMLDivElement | undefined = $state()

  // Страница помнит, какому документу принадлежит: при смене фрагмента возвращаемся на первую
  // без $effect и без пересоздания компонента, а масштаб при этом остается.
  let pos = $state({ id: '', i: 0 })
  const id = $derived(doc ? `${doc.key.cth}/${doc.key.id}` : '')
  const index = $derived(pos.id === id ? pos.i : 0)
  const page = $derived(doc?.pages[index])
  const lastIndex = $derived(doc ? doc.pages.length - 1 : 0)

  function go(d: number) {
    if (!doc) return
    const i = index + d
    if (i < 0 || i > lastIndex) return
    pos = { id, i }
    if (stage) stage.scrollTop = 0
  }

  function setZoom(v: number) {
    zoom = Math.min(Z_MAX, Math.max(Z_MIN, Math.round(v * 10) / 10))
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.target instanceof HTMLInputElement || e.metaKey || e.ctrlKey || e.altKey) return
    if (e.target instanceof Element && e.target.closest('[role="tree"]')) return
    switch (e.key) {
      case 'ArrowRight':
      case 'PageDown':
        go(1)
        break
      case 'ArrowLeft':
      case 'PageUp':
        go(-1)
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
    }
  }

  // Ctrl или ⌘ и колесо. Обработчик не пассивный: иначе preventDefault не сработает.
  function wheelzoom(node: HTMLElement) {
    const h = (e: WheelEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return
      e.preventDefault()
      setZoom(zoom + (e.deltaY < 0 ? 0.1 : -0.1))
    }
    node.addEventListener('wheel', h, { passive: false })
    return { destroy: () => node.removeEventListener('wheel', h) }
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
    return { destroy: () => observer.disconnect() }
  }

  // Настоящий пробел между словами: текст должен копироваться целиком, а не склеиваться.
  const space = ' '

  const showNumber = (n: number) => n === 1 || n % 5 === 0
</script>

<svelte:window {onkeydown} />

<section class="reader">
  <header>
    <button
      type="button"
      class="tree-toggle"
      aria-label={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
      title={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
      aria-pressed={treeShown}
      onclick={ontree}>☰</button
    >

    <h1 class="title" title={doc ? doc.label + ' | ' + doc.cthName : undefined}>
      {#if doc}
        <span>{doc.label}</span><span class="divider">|</span><span>{doc.cthName}</span>
      {/if}
    </h1>

    <div class="ctl">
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

  {#key id}
    <div class="pages" bind:this={stage} use:wheelzoom>
      {#if doc && page}
        {#key page}
          <article class="sheet" style:--z={zoom} use:centerText>
            {#each page.lines as line, i (i)}
              {#if line.cuneiform}
                <div class="ln cu-row">
                  <span class="n"></span>
                  <span class="cu" lang="hit-Xsux">{line.cuneiform}</span>
                </div>
              {/if}
              <div class="ln">
                <span class="n">{line.n !== null && showNumber(line.n) ? line.n : ''}</span>
                <span class="t"
                  >{#each line.words as word, w (w)}<span class="w"
                      >{#each word as p, k (k)}<span data-k={p.k}>{p.t}</span>{/each}</span
                    >{space}{/each}</span
                >
              </div>
            {/each}
          </article>
        {/key}
      {:else if message}
        <p class="empty">{message}</p>
      {/if}
    </div>
  {/key}
  <StatusBar meta={doc?.meta ?? null} />
</section>

<style>
  .reader {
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
  header button {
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
  header button:hover:not(:disabled) {
    background: var(--r-sel);
  }
  header button:disabled {
    color: var(--r-lac);
    cursor: default;
  }
  header button:focus-visible {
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
    margin: 3rem auto 5rem;
    font-family: var(--r-serif);
    font-size: calc(1.2rem * var(--z));
    line-height: 1.6;
    font-kerning: normal;
    text-rendering: optimizeLegibility;
    color: var(--r-ink);
  }
  .ln {
    display: grid;
    grid-template-columns: 2.6em minmax(0, 1fr) 2.6em;
    align-items: baseline;
  }
  .n {
    padding-right: 1.5em;
    color: var(--r-lac);
    font-family: var(--sans);
    font-size: 0.62em;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    text-align: right;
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
  /* Пара «клинопись + транслитерация» держится вместе, между парами воздух. */
  .cu-row {
    margin-top: 1.25em;
  }
  .sheet > .cu-row:first-child {
    margin-top: 0;
  }
  .cu {
    /* За UllikummiA – остальной стек проекта: знаки, которых в нем нет, рисуют Noto и STIX. */
    font-family: UllikummiA, var(--corpus), serif;
    display: block;
    font-size: 1.3em;
    line-height: 1.15;
    letter-spacing: 0.03em;
    overflow-wrap: anywhere;
  }
  .t {
    overflow-wrap: anywhere;
    letter-spacing: 0.01em;
    word-spacing: 0.14em;
  }
  [data-k='sum'] {
    font-size: 0.92em;
    letter-spacing: 0.05em;
  }
  [data-k='det'] {
    margin-right: 0.05em;
    color: var(--r-mute);
    font-size: 0.66em;
    line-height: 0;
    vertical-align: 0.42em;
  }
  [data-k='lac'] {
    color: var(--r-lac);
  }
  .empty {
    margin: 3rem auto;
    max-width: 28rem;
    padding: 0 1.5rem;
    color: var(--r-mute);
    text-align: center;
  }

  @media (max-width: 900px) {
    .pdf span {
      display: none;
    }
  }
  @media (max-width: 760px) {
    header {
      gap: 0.5rem;
      padding: 0.75rem 1rem;
    }
    .pg {
      min-width: 3.6rem;
    }
    .sep,
    .zb,
    .z {
      display: none;
    }
  }
</style>
