<script lang="ts">
  import { tick } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import { fold } from './fold'
  import type { CthNode, FragmentKey, FragmentRef } from './types'

  interface Props {
    tree: CthNode[]
    selected: FragmentKey | null
    onselect: (key: FragmentKey) => void
  }

  const { tree, selected, onselect }: Props = $props()

  // Корпус: 663 CTH и почти 24 тысячи фрагментов. В DOM живет только видимое окно строк.
  const ROW = 32
  const OVERSCAN = 6

  type Row =
    | { kind: 'cth'; node: CthNode; open: boolean; shown: number }
    | { kind: 'frag'; node: CthNode; frag: FragmentRef }

  let query = $state('')
  const open = new SvelteSet<number>()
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
          [f.label, f.lang, f.corpus, [f.editor, ...f.editorAliases].join(' '), f.year]
            .map((v) => v ?? '')
            .join('\n'),
        ),
      ),
    })),
  )

  const rows = $derived.by<Row[]>(() => {
    const q = fold(query.trim())
    const language = q.startsWith('lang:') ? q.slice(5).trim() : ''
    const out: Row[] = []
    for (const { node, head, texts, languages } of index) {
      const headHit = !language && q !== '' && head.includes(q)
      const frags = language
        ? node.fragments.filter((_, i) => languages[i]?.includes(language))
        : node.fragments.filter((_, i) => q === '' || headHit || texts[i].includes(q))
      if (q !== '' && !headHit && frags.length === 0) continue
      const isOpen = q !== '' || open.has(node.cth)
      out.push({ kind: 'cth', node, open: isOpen, shown: frags.length })
      if (isOpen) for (const frag of frags) out.push({ kind: 'frag', node, frag })
    }
    return out
  })

  const moreBelow = $derived(height > 0 && rows.length * ROW > scrollTop + height + 0.5)
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN))
  const last = $derived(Math.min(rows.length, Math.ceil((scrollTop + height) / ROW) + OVERSCAN))
  const visible = $derived(rows.slice(first, last))
  const active = $derived(Math.min(cursor, Math.max(0, rows.length - 1)))

  function toggle(cth: number) {
    if (open.has(cth)) open.delete(cth)
    else open.add(cth)
  }

  function isSelected(row: Row): boolean {
    return (
      row.kind === 'frag' &&
      selected !== null &&
      selected.cth === row.node.cth &&
      selected.id === row.frag.id
    )
  }

  function resetScroll() {
    cursor = 0
    scrollTop = 0
    if (viewport) viewport.scrollTop = 0
  }

  async function move(to: number) {
    if (!viewport || rows.length === 0) return
    cursor = Math.min(rows.length - 1, Math.max(0, to))
    const top = cursor * ROW
    if (top < viewport.scrollTop) viewport.scrollTop = top
    else if (top + ROW > viewport.scrollTop + height) viewport.scrollTop = top + ROW - height
    scrollTop = viewport.scrollTop
    await tick()
    viewport.querySelector<HTMLElement>(`[data-index="${cursor}"]`)?.focus()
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
      case 'Home':
        e.preventDefault()
        void move(0)
        break
      case 'End':
        e.preventDefault()
        void move(rows.length - 1)
        break
      case 'ArrowRight':
        if (row?.kind === 'cth' && !row.open) open.add(row.node.cth)
        break
      case 'ArrowLeft':
        if (row?.kind === 'cth' && row.open && query === '') open.delete(row.node.cth)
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
      bind:value={query}
      oninput={resetScroll}
      onkeydown={(e) => {
        if (e.key === 'ArrowDown') {
          e.preventDefault()
          void move(0)
        }
      }}
    />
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
      onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
      {onkeydown}
    >
      <div class="spacer" style:height="{rows.length * ROW}px">
        {#each visible as row, i (row.kind === 'cth' ? `c${row.node.cth}` : `f${row.node.cth}/${row.frag.id}`)}
          {@const index = first + i}
          <button
            type="button"
            role="treeitem"
            class="row"
            class:cth={row.kind === 'cth'}
            class:frag={row.kind === 'frag'}
            aria-level={row.kind === 'cth' ? 1 : 2}
            aria-expanded={row.kind === 'cth' ? row.open : undefined}
            aria-selected={row.kind === 'frag' ? isSelected(row) : undefined}
            tabindex={index === active ? 0 : -1}
            data-index={index}
            title={row.kind === 'cth' ? row.node.name : undefined}
            style:transform="translateY({index * ROW}px)"
            onfocus={() => (cursor = index)}
            onclick={() =>
              row.kind === 'cth'
                ? toggle(row.node.cth)
                : onselect({ cth: row.node.cth, id: row.frag.id })}
          >
            {#if row.kind === 'cth'}
              <i class:down={row.open}></i>
              <span class="label">CTH {row.node.cth}</span>
              <small>{row.shown}</small>
            {:else}
              <span class="label">{row.frag.label}</span>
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
    margin: 1.05rem 1.5rem 1rem;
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
    .cth i {
      transition: none;
    }
  }
</style>
