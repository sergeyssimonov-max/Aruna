<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { watchSystemTheme } from '../theme.svelte'
  import Reader from './Reader.svelte'
  import { subscribeUntilClosed } from '../subscription'
  import ThemeToggle from './ThemeToggle.svelte'
  import Tree from './Tree.svelte'
  import type { Pane, Navigation } from './pane.svelte'
  import { CatalogIndex } from './catalog-index'
  import { Panels } from './panels.svelte'
  import {
    addBookmark,
    DEFAULT_TREE_WIDTH,
    MAX_TREE_WIDTH,
    resolvePlace,
    type Place,
    type TreeState,
    type Session,
  } from './session'
  import { ReaderNotices } from './reader-notices.svelte'
  import { planRestore } from './reader-startup'
  import { applyDisplay, PdfDialog } from './reader-actions.svelte'
  import { loadSession, sessionWriter } from './session-storage'
  import type { CthNode, FragmentKey, ReaderApi, WindowApi, ReaderAction } from './types'

  const { pkg, api, windowApi }: { pkg: string; api: ReaderApi; windowApi?: WindowApi } = $props()
  const stored = untrack(() => loadSession(pkg))
  const saved = stored.session
  const panes = new Panels()
  let treeStatus = $state<'idle' | 'loading' | 'failed' | 'ready'>('idle')
  const panels = $derived(panes.items)
  const active = $derived(panes.active)
  let catalog: {
    snapshot(): TreeState
    restore(state: TreeState): Promise<void>
    revealSelected(): Promise<void>
    collapseAll(): void
    focusSearch(): void
  }
  let tree = $state.raw<CthNode[]>([])
  const lookup = $derived(new CatalogIndex(tree))
  const pdfDialog = new PdfDialog()
  const notices = new ReaderNotices()
  const { say } = notices
  let collapsed = $state(saved.collapsed)
  let drawer = $state(false)
  let width = $state(window.innerWidth)
  let sidebar = $state(saved.width)
  let numbers = $state(saved.numbers)
  let bookmarks = $state.raw(saved.bookmarks)
  let dialog: HTMLDialogElement
  const narrow = $derived(width <= 760)
  const treeShown = $derived(narrow ? drawer : !collapsed)
  const minPaneWidth = 440
  const maxWidth = $derived(
    Math.max(DEFAULT_TREE_WIDTH, Math.min(MAX_TREE_WIDTH, width - minPaneWidth)),
  )
  const treeWidth = $derived(narrow ? DEFAULT_TREE_WIDTH : Math.min(sidebar, maxWidth))
  // При широком дереве две панели могут оказаться тесными даже на большом экране.
  const stacked = $derived(width <= 1200 || (treeShown && width - treeWidth < 2 * minPaneWidth))
  let disposed = false
  let writer: ReturnType<typeof sessionWriter> | undefined
  let lastPlace = saved.last

  function snapshot(): Session {
    for (const pane of panels) pane.reader?.flushPosition()
    const last = active.place() ?? panels.find((p) => p.doc)?.place()
    if (last?.fingerprint) lastPlace = last
    return {
      last: lastPlace,
      bookmarks,
      tree: catalog.snapshot(),
      width: sidebar,
      collapsed,
      numbers,
    }
  }

  function save() {
    return writer?.save()
  }

  function schedule() {
    writer?.schedule()
  }

  // Отмена намерения перевести фокус не отменяет открытие документа.
  // Например, пока ядро читает XML, можно начать следующий поиск.
  let focusRevision = 0

  function cancelFocus() {
    focusRevision++
  }

  function canFocus(revision: number, pane: Pane) {
    return !disposed && revision === focusRevision && active === pane && !dialog.open
  }

  function toggleTree() {
    cancelFocus()
    if (narrow) drawer = !drawer
    else collapsed = !collapsed
    schedule()
  }

  function activate(pane: Pane) {
    if (panes.activate(pane)) {
      cancelFocus()
      schedule()
    }
  }

  async function select(key: FragmentKey, navigation?: Navigation) {
    const pane = active
    const revision = ++focusRevision
    pane.reader?.flushPosition()
    const ref = lookup.find(key)
    drawer = false
    const result = await pane.open(api, pkg, key, ref?.fingerprint ?? '', navigation)
    if (result === 'stale') return
    if (result === 'failed') {
      if (panels.includes(pane) && pane.doc) say(pane.message)
      return
    }
    await tick()
    if (disposed || pane !== active || pane.selected !== key) return
    if (canFocus(revision, pane) && navigation?.source !== 'startup') {
      pane.reader?.focusText()
      if (navigation) await catalog.revealSelected()
    }
    schedule()
  }

  function jump(place: Place) {
    const key = resolvePlace(lookup, place)
    if (!key) return say('Не удалось однозначно найти эту версию рукописи в библиотеке.')
    void select(key, { place, source: 'bookmark' })
  }

  async function closePane(pane: Pane) {
    const remaining = panes.close(pane)
    if (!remaining) return
    const revision = ++focusRevision
    schedule()
    await tick()
    if (canFocus(revision, remaining)) remaining.reader?.focusText()
  }

  async function compare() {
    if (panels[1]) return closePane(panels[1])
    const next = panes.split()
    if (!treeShown) toggleTree()
    const revision = ++focusRevision
    await tick()
    if (canFocus(revision, next)) catalog.focusSearch()
  }

  function bookmark() {
    active.reader?.flushPosition()
    const place = active.place()
    if (!place?.fingerprint) return say('Сначала откройте рукопись.')
    bookmarks = addBookmark(lookup, bookmarks, place)
    if (!writer) return say('Закладка доступна только до закрытия окна.')
    if (save()) say('Закладка добавлена.')
  }

  async function action(cmd: ReaderAction) {
    if (disposed || treeStatus !== 'ready' || dialog.open) return
    if (applyDisplay(cmd, active)) return schedule()
    switch (cmd) {
      case 'Numbers':
        numbers = !numbers
        break
      case 'Compare':
        await compare()
        break
      case 'SearchTree':
      case 'Reveal':
      case 'Collapse': {
        if (!treeShown) toggleTree()
        const revision = ++focusRevision
        await tick()
        if (disposed || revision !== focusRevision) return
        if (cmd === 'SearchTree') catalog.focusSearch()
        else if (cmd === 'Reveal') await catalog.revealSelected()
        else catalog.collapseAll()
        break
      }
      case 'Back':
      case 'Forward': {
        const target = active.previous(cmd)
        if (target) await select(target.key, { place: target, source: cmd })
        else say('В этом направлении больше нет переходов.')
        break
      }
      case 'Bookmark':
        return bookmark()
      case 'Bookmarks':
        cancelFocus()
        dialog.showModal()
        break
    }
    schedule()
  }

  // При первом отказе хранилища повторяем чтение после загрузки дерева.
  // До окончания восстановления никакая прокрутка не должна вызвать запись.
  async function restoreTree() {
    const source = stored.status === 'unavailable' ? loadSession(pkg) : stored
    if (source !== stored) {
      collapsed = source.session.collapsed
      sidebar = source.session.width
      numbers = source.session.numbers
    }
    if (source.session.tree) await catalog.restore(source.session.tree)
    return source
  }

  function enableSession(source: ReturnType<typeof loadSession>) {
    if (source.status === 'unavailable') {
      say('Хранилище недоступно. Место чтения и закладки не будут сохранены.')
      return
    }
    if (source.status === 'damaged') say('Не удалось восстановить поврежденный сеанс.')
    const plan = planRestore(source, lookup)
    bookmarks = plan.bookmarks
    lastPlace = plan.target?.place
    writer = sessionWriter(pkg, snapshot, () =>
      say('Не удалось сохранить место чтения и закладки.'),
    )
    if (plan.persist && save() && plan.forgotten) {
      say('Прежнюю рукопись не удалось однозначно определить в этом издании.')
    }
    return plan.target
  }

  async function loadTree() {
    const data = await api.tree(pkg)
    if (disposed) return
    tree = data
    panes.active.message = 'Выберите фрагмент слева.'
    await tick()
    if (disposed) return
    const source = await restoreTree()
    if (disposed) return
    const target = enableSession(source)
    treeStatus = 'ready'
    if (target) return select(target.key, { place: target.place, source: 'startup' })
  }

  function openTree() {
    if (disposed || treeStatus === 'loading' || treeStatus === 'ready') return
    treeStatus = 'loading'
    panes.active.message = 'Читаю корпус…'
    void loadTree().catch((e: unknown) => {
      if (disposed) return
      panes.active.message = e instanceof Error ? e.message : String(e)
      if (treeStatus === 'loading') treeStatus = 'failed'
    })
  }

  onMount(watchSystemTheme)
  onMount(() => {
    const stop =
      api.menu &&
      subscribeUntilClosed<ReaderAction>(
        api.menu.bind(api),
        (cmd) => void action(cmd),
        () => say('Не удалось подключить меню читалки.'),
      )
    openTree()
    return () => {
      save()
      writer = undefined
      disposed = true
      stop?.()
      panes.cancel()
      notices.close()
    }
  })

  function pdf(pane: Pane) {
    return pdfDialog.save(api, pkg, panes, pane, say)
  }

  function onkeydown(e: KeyboardEvent) {
    if (dialog.open) return
    if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 'b') {
      e.preventDefault()
      toggleTree()
    } else if (e.key === 'Escape' && drawer) drawer = false
  }
  function resize(value: number) {
    sidebar = Math.min(maxWidth, Math.max(DEFAULT_TREE_WIDTH, value))
    schedule()
  }
</script>

<svelte:window {onkeydown} bind:innerWidth={width} onpagehide={save} onblur={save} />

<div class={['screen', { collapsed, open: drawer }]} style:--sidebar="{treeWidth}px">
  <aside inert={!treeShown} oninput={cancelFocus} onfocusin={cancelFocus}>
    <Tree
      bind:this={catalog}
      {tree}
      selected={active.selected}
      onselect={(key: FragmentKey) => void select(key)}
      onchange={schedule}
    />
    <button
      class="resize"
      aria-label="Ширина дерева"
      title="Перетащите границу или нажмите дважды для сброса"
      onpointerdown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onpointermove={(e) => {
        if (e.currentTarget.hasPointerCapture(e.pointerId)) resize(e.clientX)
      }}
      onkeydown={(e) => {
        if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
          e.preventDefault()
          resize(treeWidth + (e.key === 'ArrowLeft' ? -15 : 15))
        }
      }}
      ondblclick={() => resize(DEFAULT_TREE_WIDTH)}
    ></button>
  </aside>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={() => (drawer = false)}></div>
  <main class={{ split: panels.length > 1, stacked }} inert={narrow && drawer}>
    {#each panels as pane, i (pane)}
      <section
        aria-label={i ? 'Вторая рукопись' : 'Основная рукопись'}
        class={{ active: active === pane }}
        onpointerdown={() => activate(pane)}
        onfocusin={(event) => {
          // Кнопка сравнения управляет обеими панелями, даже если фокус вернулся на нее.
          if (event.target instanceof Element && event.target.closest('.compare')) return
          activate(pane)
        }}
      >
        <Reader
          bind:this={pane.reader}
          doc={pane.doc}
          revision={pane.revision}
          message={pane.message}
          onretry={treeStatus === 'failed' ? openTree : undefined}
          {treeShown}
          ontree={toggleTree}
          onpdf={() => void pdf(pane)}
          savingPdf={pdfDialog.busy}
          {windowApi}
          onfail={say}
          active={active === pane}
          secondary={i === 1}
          oncompare={() => void action('Compare')}
          onclose={panels.length === 2 ? () => void closePane(pane) : undefined}
          mode={pane.mode}
          onmode={(next: Pane['mode']) => {
            pane.mode = next
            schedule()
          }}
          allNumbers={numbers}
          initial={pane.initial}
          onposition={(p: Pane['position']) => {
            if (pane.updatePosition(p)) schedule()
          }}
        />
      </section>
    {/each}
    <div class="corner"><ThemeToggle /></div>
  </main>
  <dialog bind:this={dialog} aria-label="Закладки">
    <header>Закладки<button onclick={() => dialog.close()}>Закрыть</button></header>
    {#each bookmarks as mark (mark)}
      <div class="mark">
        <button
          onclick={() => {
            dialog.close()
            jump(mark)
          }}
        >
          {mark.caption}
        </button>
        <button
          aria-label={'Удалить закладку ' + mark.caption}
          onclick={() => {
            bookmarks = bookmarks.filter((b) => b !== mark)
            save()
          }}
        >
          ×
        </button>
      </div>
    {:else}
      <p>Чтобы сохранить место чтения, нажмите ⌘D.</p>
    {/each}
  </dialog>
  {#if notices.text}<div class="toast" role="status">{notices.text}</div>{/if}
</div>

<style>
  /*
   * Токены экрана выведены из палитры `app.css`: текст, заголовок, фон и рамка контрола.
   * Без явного выбора экран наследует системную тему.
   * Интерфейс набран `--sans`; шрифт с засечками объявлен здесь один раз и нужен только листу
   * с хеттским текстом. `--corpus` стоит перед общим serif, как в остальных стеках проекта.
   */
  .screen {
    --r-ink: var(--text-h);
    --r-mute: var(--text);
    --r-line: var(--control);
    --r-paper: var(--bg);
    --r-panel: rgb(127 127 140 / 0.07);
    --r-sel: rgb(127 127 140 / 0.15);
    --r-lac: rgb(127 127 140 / 0.75);
    --r-serif: 'Noto Serif', ui-serif, 'Iowan Old Style', Palatino, Georgia, var(--corpus), serif;

    position: relative;
    display: grid;
    flex: 1;
    min-width: 0;
    grid-template-columns: var(--sidebar) 1fr;
    height: 100svh;
    min-height: 0;
    color: var(--r-ink);
    background: var(--r-paper);
    font-family: var(--sans);
  }
  aside,
  main {
    min-width: 0;
    min-height: 0;
  }
  aside {
    position: relative;
  }
  .resize {
    position: absolute;
    right: -4px;
    width: 9px;
    padding: 0;
    top: 0;
    bottom: 0;
    background: transparent;
    border: none;
    cursor: col-resize;
    touch-action: none;
    z-index: 2;
  }
  .resize:focus-visible {
    outline: 1px solid var(--r-mute);
  }
  .corner {
    position: absolute;
    right: 1.5rem;
    bottom: 0.75rem;
  }
  main {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .split {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  main > section {
    min-width: 0;
    min-height: 0;
    position: relative;
  }
  main > section:last-of-type {
    --theme-space: 6.5rem;
  }
  @media (prefers-reduced-motion: no-preference) {
    .split > section + section {
      animation: reveal 140ms ease-out;
    }
  }
  @keyframes reveal {
    from {
      opacity: 0.65;
    }
    to {
      opacity: 1;
    }
  }
  /* Разделитель не меняет ширину панели у порога переноса инструментов. */
  .split > section + section::before {
    content: '';
    position: absolute;
    inset: 0 auto 0 0;
    width: 1px;
    background: var(--r-line);
    pointer-events: none;
    z-index: 1;
  }
  .split > section.active::after {
    content: '';
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 2px;
    background: var(--r-mute);
    pointer-events: none;
  }
  dialog {
    width: min(32rem, 80vw);
    max-height: 70vh;
    border: 1px solid var(--r-line);
    border-radius: 12px;
    background: var(--r-paper);
    color: var(--r-ink);
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.28);
  }
  dialog header,
  .mark {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.4rem 0;
  }
  .mark {
    border-top: 1px solid var(--r-line);
  }
  dialog button {
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    padding: 0.5rem;
    text-align: left;
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  dialog button:hover {
    background: var(--r-sel);
  }
  .split.stacked {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: repeat(2, minmax(0, 1fr));
  }
  .split.stacked > section + section::before {
    inset: 0 0 auto;
    width: auto;
    height: 1px;
  }
  @media (max-width: 760px) {
    .corner {
      right: 1rem;
    }
    .resize {
      display: none;
    }
  }
  .scrim {
    display: none;
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 1.5rem;
    transform: translateX(-50%);
    max-width: 90vw;
    padding: 0.55rem 0.95rem;
    border-radius: 8px;
    background: var(--r-ink);
    color: var(--r-paper);
  }

  @media (min-width: 761px) {
    .collapsed {
      grid-template-columns: 1fr;
    }
    .collapsed aside {
      display: none;
    }
  }
  @media (max-width: 760px) and (prefers-reduced-motion: no-preference) {
    aside {
      transition: transform 0.2s;
    }
  }
  @media (max-width: 760px) {
    .screen {
      grid-template-columns: 1fr;
    }
    aside {
      position: fixed;
      inset: 0 auto 0 0;
      width: min(100%, var(--sidebar));
      z-index: 5;
      background: var(--r-paper);
      transform: translateX(-102%);
    }
    .open aside {
      transform: none;
    }
    .open .scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 4;
      background: rgb(0 0 0 / 0.28);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    aside {
      transition: none;
    }
  }
</style>
