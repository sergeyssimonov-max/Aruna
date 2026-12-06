<script lang="ts">
  import { tick } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import type { TreeState } from './session'
  import { fold } from './fold'
  import type { CthNode, FragmentKey, FragmentRef } from './types'

  interface Props {
    tree: CthNode[]
    selected: FragmentKey | null
    onselect: (key: FragmentKey) => void
    onchange?: () => void
  }

  const { tree, selected, onselect, onchange }: Props = $props()

  // В корпусе десятки тысяч фрагментов. В DOM живет только видимое окно строк.
  const ROW = 32
  const OVERSCAN = 6

  type Row =
    | { kind: 'cth'; node: CthNode; open: boolean; shown: number }
    | { kind: 'frag'; node: CthNode; frag: FragmentRef; parent: number }

  let query = $state('')
  const open = new SvelteSet<number>()
  // При поиске группы раскрыты по умолчанию. Сворачивание результатов
  // не должно менять состояние дерева, к которому вернемся после поиска.
  const folded = new SvelteSet<number>()
  let input: HTMLInputElement | undefined = $state()
  let scrollTop = $state(0)
  let height = $state(0)
  let cursor = $state(0)
  let viewport: HTMLDivElement | undefined = $state()

  // Поиск устроен как в описи (`inventory/filter.ts`): одна подстрока по свернутому тексту,
  // ячейки склеены переводом строки, чтобы запрос не перетекал из столбца в столбец, а группа,
  // совпавшая по номеру CTH или названию, стоит за все свои фрагменты.
  // Индекс строится один раз на дерево, а не на каждый символ запроса.
  const index = $derived(
    tree.map((node) => ({
      node,
      head: fold(
        `CTH ${node.cth}\n${node.name}\n${node.name.replace(/[ᵃ₀-₉]/g, (c) => c.normalize('NFKD'))}`,
      ),
      languages: node.fragments.map((f) => f.lang?.toLowerCase().split(', ')),
      texts: node.fragments.map((f) =>
        fold(
          [f.label, f.detail, f.lang, f.corpus, [f.editor, ...f.editorAliases].join(' '), f.year]
            .map((v) => v ?? '')
            .join('\n'),
        ),
      ),
    })),
  )

  const q = $derived(fold(query.trim()))
  const matches = $derived.by(() => {
    const language = q.startsWith('lang:') ? q.slice(5).trim() : ''
    const out: { node: CthNode; fragments: FragmentRef[] }[] = []
    for (const { node, head, texts, languages } of index) {
      let fragments = node.fragments
      if (language) fragments = fragments.filter((_, i) => languages[i]?.includes(language))
      else if (q && !head.includes(q)) fragments = fragments.filter((_, i) => texts[i].includes(q))
      if (!q || fragments.length) out.push({ node, fragments })
    }
    return out
  })
  const count = $derived(matches.reduce((sum, group) => sum + group.fragments.length, 0))
  const rows = $derived.by<Row[]>(() => {
    const out: Row[] = []
    for (const { node, fragments } of matches) {
      const expanded = q ? !folded.has(node.cth) : open.has(node.cth)
      const parent = out.length
      out.push({ kind: 'cth', node, open: expanded, shown: fragments.length })
      if (expanded) for (const frag of fragments) out.push({ kind: 'frag', node, frag, parent })
    }
    return out
  })

  const moreBelow = $derived(height > 0 && rows.length * ROW > scrollTop + height + 0.5)
  const topRow = $derived(Math.max(0, Math.floor(scrollTop / ROW)))
  const first = $derived(Math.max(0, topRow - OVERSCAN))
  const last = $derived(Math.min(rows.length, Math.ceil((scrollTop + height) / ROW) + OVERSCAN))
  // Оставляем в DOM один настоящий заголовок группы даже за границей окна.
  // Последняя рукопись вытесняет его при переходе к следующей группе.
  const pinned = $derived.by(() => {
    const row = rows[topRow]
    if (row?.kind === 'frag') return row.parent
    return row?.open ? topRow : -1
  })
  const visible = $derived.by(() => {
    const items = rows.slice(first, last).map((row, i) => ({ row, index: first + i }))
    if (pinned >= 0 && pinned < first) items.unshift({ row: rows[pinned], index: pinned })
    return items
  })
  const active = $derived(Math.min(cursor, Math.max(0, rows.length - 1)))

  function toggle(index: number) {
    const row = rows[index]
    if (row?.kind !== 'cth') return
    if (index === pinned) setScroll(index * ROW)
    const set = q ? folded : open
    if (set.has(row.node.cth)) set.delete(row.node.cth)
    else set.add(row.node.cth)
    cursor = index
    onchange?.()
  }

  export function collapseAll() {
    if (q) {
      for (const { node } of matches) folded.add(node.cth)
    } else open.clear()
    cursor = 0
    setScroll(0)
    onchange?.()
  }

  export function focusSearch() {
    input?.focus()
    input?.select()
  }

  export function snapshot(): TreeState {
    return { open: [...open], query, scrollTop, folded: [...folded] }
  }

  export async function restore(state: TreeState) {
    open.clear()
    folded.clear()
    for (const cth of state.open) open.add(cth)
    for (const cth of state.folded ?? []) folded.add(cth)
    query = state.query
    await tick()
    setScroll(Math.max(0, Math.min(state.scrollTop, rows.length * ROW - height)))
    cursor = topRow
  }

  function isSelected(row: Row): boolean {
    return (
      row.kind === 'frag' &&
      selected !== null &&
      selected.cth === row.node.cth &&
      selected.id === row.frag.id
    )
  }

  function setScroll(y: number) {
    if (viewport) viewport.scrollTop = y
    scrollTop = viewport?.scrollTop ?? y
  }

  export async function revealSelected() {
    query = ''
    folded.clear()
    if (selected) open.add(selected.cth)
    await tick()
    if (!input || q) return
    const index = rows.findIndex(isSelected)
    cursor = Math.max(0, index)
    setScroll(Math.max(0, cursor * ROW - Math.max(ROW, height / 2)))
    onchange?.()
  }

  function search(value: string) {
    query = value
    folded.clear()
    if (!q) {
      void revealSelected()
      return
    }
    cursor = 0
    setScroll(0)
    onchange?.()
  }

  async function move(to: number) {
    if (!viewport || rows.length === 0) return
    cursor = Math.min(rows.length - 1, Math.max(0, to))
    const top = cursor * ROW
    const reserve = rows[cursor].kind === 'frag' ? ROW : 0
    if (top < viewport.scrollTop + reserve) setScroll(top - reserve)
    else if (top + ROW > viewport.scrollTop + height) setScroll(top + ROW - height)
    await tick()
    viewport?.querySelector<HTMLElement>(`[data-index="${cursor}"]`)?.focus({ preventScroll: true })
  }

  function onkeydown(e: KeyboardEvent) {
    const row = rows[active]
    switch (e.key) {
      case 'ArrowDown':
        e.preventDefault()
        void move(active + 1)
        break
      case 'ArrowUp':
        e.preventDefault()
        void move(active - 1)
        break
      case 'PageUp':
      case 'PageDown':
        e.preventDefault()
        void move(
          active + (e.key === 'PageUp' ? -1 : 1) * Math.max(1, Math.floor(height / ROW) - 1),
        )
        break
      case 'Home':
        e.preventDefault()
        void move(0)
        break
      case 'End':
        e.preventDefault()
        void move(rows.length - 1)
        break
      case 'ArrowRight':
        e.preventDefault()
        if (row?.kind === 'cth') {
          if (!row.open) toggle(active)
          else if (row.shown) void move(active + 1)
        }
        break
      case 'ArrowLeft':
        e.preventDefault()
        if (row?.kind === 'frag') void move(row.parent)
        else if (row?.open) toggle(active)
        break
    }
  }
</script>

<div class="tree">
  <div class="search">
    <input
      type="search"
      placeholder="CTH, siglum, lang, corpus, editor"
      aria-label="Поиск по всем атрибутам"
      title="Для поиска только по языку введите, например, lang:Hat"
      autocomplete="off"
      spellcheck="false"
      bind:this={input}
      value={query}
      oninput={(e) => search(e.currentTarget.value)}
      onkeydown={(e) => {
        if (e.key === 'Escape' && query) {
          e.preventDefault()
          e.stopPropagation()
          search('')
        } else if (e.key === 'ArrowDown') {
          e.preventDefault()
          void move(0)
        }
      }}
    />
    {#if q}
      <output class="count">Найдено рукописей – {count}</output>
    {/if}
    <button
      class="collapse"
      type="button"
      aria-label="Свернуть все группы"
      title="Свернуть все группы"
      onclick={collapseAll}
      disabled={!rows.some((r) => r.kind === 'cth' && r.open)}
    >
      <svg aria-hidden="true" width="16" height="16" viewBox="0 0 16 16">
        <path
          d="M3 1.5 8 6 13 1.5M3 14.5 8 10 13 14.5"
          fill="none"
          stroke="currentColor"
          stroke-linecap="round"
          stroke-linejoin="round"
          stroke-width="1.4"
        />
      </svg>
    </button>
  </div>

  {#if rows.length === 0}
    <p class="none">Ничего не найдено.</p>
  {:else}
    <div
      class="viewport"
      class:fade={moreBelow}
      role="tree"
      aria-label="Корпус"
      tabindex="-1"
      bind:this={viewport}
      bind:clientHeight={height}
      onscroll={(e) => {
        scrollTop = e.currentTarget.scrollTop
        onchange?.()
      }}
      {onkeydown}
    >
      <div class="spacer" style:height="{rows.length * ROW}px">
        {#each visible as { row, index } (row.kind === 'cth' ? `c${row.node.cth}` : `f${row.node.cth}/${row.frag.id}`)}
          {@const stuck = row.kind === 'cth' && index === pinned && scrollTop > index * ROW}
          {@const y =
            stuck && row.kind === 'cth'
              ? Math.min(scrollTop, (index + row.shown - 1) * ROW)
              : index * ROW}
          <button
            type="button"
            role="treeitem"
            class="row"
            class:stuck
            class:cth={row.kind === 'cth'}
            class:frag={row.kind === 'frag'}
            aria-level={row.kind === 'cth' ? 1 : 2}
            aria-expanded={row.kind === 'cth' ? row.open : undefined}
            aria-selected={row.kind === 'frag' ? isSelected(row) : undefined}
            tabindex={index === active ? 0 : -1}
            data-index={index}
            title={row.kind === 'cth'
              ? row.node.name
              : [row.frag.label, row.frag.detail].filter(Boolean).join(' · ')}
            style:transform="translateY({y}px)"
            onfocus={() => (cursor = index)}
            onclick={() =>
              row.kind === 'cth' ? toggle(index) : onselect({ cth: row.node.cth, id: row.frag.id })}
          >
            {#if row.kind === 'cth'}
              <i class:down={row.open}></i>
              <span class="label">CTH {row.node.cth}</span>
              <small>{row.shown}</small>
            {:else}
              <span class="label">{row.frag.label}</span>
              {#if row.frag.detail}<small class="detail">{row.frag.detail}</small>{/if}
            {/if}
          </button>
        {/each}
      </div>
    </div>
    {#if moreBelow}
      <svg class="more" aria-hidden="true" width="22" height="10" viewBox="0 0 22 10">
        <path
          d="M3 2.5 11 7.5 19 2.5"
          fill="none"
          stroke="currentColor"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    {/if}
  {/if}
</div>

<style>
  .tree {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    background: var(--r-panel);
    border-right: 1px solid var(--r-line);
  }
  .search {
    position: relative;
    margin: 1.05rem 0.75rem 1rem 1.5rem;
    padding-right: 2rem;
  }
  .collapse {
    position: absolute;
    right: 0;
    top: 0.25rem;
    display: grid;
    place-items: center;
    width: 1.75rem;
    height: 1.75rem;
    color: var(--r-mute);
    background: none;
    border: 0;
    border-radius: 5px;
    cursor: pointer;
  }
  .collapse:disabled {
    visibility: hidden;
  }
  .collapse:hover {
    background: var(--r-sel);
  }
  .count {
    display: block;
    margin-top: 0.5rem;
    color: var(--r-mute);
  }
  .search input {
    width: 100%;
    padding: 0.5rem 0;
    border: 0;
    border-bottom: 1px solid var(--r-line);
    background: none;
    color: var(--r-ink);
    font: inherit;
    outline: none;
    appearance: none;
  }
  .search input::placeholder {
    color: var(--r-mute);
  }
  .search input:focus {
    border-bottom-color: var(--r-ink);
  }
  .viewport {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 0.75rem;
    margin-bottom: 22px;
    outline: none;
  }
  .fade {
    -webkit-mask-image: linear-gradient(to bottom, black calc(100% - 18px), transparent);
    mask-image: linear-gradient(to bottom, black calc(100% - 18px), transparent);
  }
  .more {
    position: absolute;
    bottom: 7px;
    left: 50%;
    transform: translateX(-50%);
    color: var(--r-mute);
    opacity: 0.65;
    pointer-events: none;
  }
  .spacer {
    position: relative;
  }
  .row {
    position: absolute;
    inset: 0 0 auto 0;
    height: 32px;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--r-ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row:hover {
    background: var(--r-sel);
  }
  .row:focus-visible {
    outline: 1.5px solid var(--r-ink);
    outline-offset: -1.5px;
  }
  .label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .row.stuck {
    z-index: 1;
    background: linear-gradient(var(--r-panel), var(--r-panel)), var(--r-paper);
    border-radius: 0;
    box-shadow: 0 1px var(--r-line);
  }
  .detail {
    max-width: 48%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 1em;
  }
  .cth i {
    flex: none;
    width: 0.4rem;
    height: 0.4rem;
    margin-right: 0.1rem;
    border-right: 1.3px solid var(--r-mute);
    border-bottom: 1.3px solid var(--r-mute);
    transform: rotate(-45deg);
    transition: transform 0.15s;
  }
  .cth i.down {
    transform: rotate(45deg);
  }
  .cth small {
    color: var(--r-mute);
    font-size: 1em;
    font-variant-numeric: tabular-nums;
  }
  .frag {
    padding-left: 2.2rem;
    color: var(--r-mute);
  }
  .frag[aria-selected='true'] {
    background: var(--r-sel);
    color: var(--r-ink);
  }
  .frag[aria-selected='true']::before {
    content: '';
    position: absolute;
    left: 1.45rem;
    top: 6px;
    bottom: 6px;
    width: 2px;
    background: var(--r-ink);
  }
  .none {
    margin: 0;
    padding: 0.75rem 1.5rem;
    color: var(--r-mute);
  }
  @media (prefers-reduced-motion: reduce) {
    .row.stuck {
      z-index: 1;
      background: linear-gradient(var(--r-panel), var(--r-panel)), var(--r-paper);
      border-radius: 0;
      box-shadow: 0 1px var(--r-line);
    }
    .detail {
      max-width: 48%;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-size: 1em;
    }
    .cth i {
      transition: none;
    }
  }
</style>
