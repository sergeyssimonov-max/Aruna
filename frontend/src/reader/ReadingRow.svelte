<script lang="ts">
  import { canCopyLine, labelOf, lineText, signRuns, signsOf, wordRuns } from './reading-text'
  import type { Mode as ReadingMode } from './session'
  import type { Line, Part } from './types'
  import Note from './Note.svelte'
  const {
    line,
    mode,
    expanded,
    allNumbers,
    address,
    copy,
  }: {
    line: Line
    mode: ReadingMode
    expanded: Set<Part>
    allNumbers: boolean
    address: string
    copy: (text: string) => void
  } = $props()
  const number = $derived(labelOf(line))
  const showNumber = $derived(allNumbers || line.n === null || line.n === 1 || line.n % 5 === 0)
  const cuneiform = $derived(signsOf(line))
  const showSigns = $derived(mode === 'signs' || (mode === 'both' && cuneiform.length > 0))
  const text = $derived(wordRuns(line.words))
  const copyLabel = $derived('Копировать цитату ' + address)
</script>

{#snippet signs(value: string)}
  {const runs = $derived(signRuns(value))}
  {#if runs.length > 1}
    {#each runs as run, i (i)}<span>{run}</span>{/each}
  {:else}
    {value}
  {/if}
{/snippet}

{#snippet rich(parts: Part[], isCuneiform = false)}
  {#each parts as part, j (j)}
    {#if part.k === 'note'}
      <Note {part} {expanded} />
    {:else if isCuneiform}
      <span data-k={part.k}>{@render signs(part.t)}</span>
    {:else}
      <span data-k={part.k}>{part.t}</span>
    {/if}
  {/each}
{/snippet}

<div class="pair">
  {#if showSigns}
    <div class="ln cu-row">
      <span class="n">{mode === 'signs' && showNumber ? number : ''}</span>
      {#if cuneiform.length}
        <span class="cu">
          <span class="ink" lang="hit-Xsux">
            {#if typeof cuneiform === 'string'}
              {@render signs(cuneiform)}
            {:else}
              {@render rich(cuneiform, true)}
            {/if}
          </span>
        </span>
      {:else}
        <span class="missing" aria-label="Клинопись отсутствует" title="Клинопись отсутствует">
          –
        </span>
      {/if}
    </div>
  {/if}
  {#if mode !== 'signs'}
    <div class="ln">
      <span class="n">{showNumber ? number : ''}</span>
      <span class="t"><span class="ink">{@render rich(text)}</span></span>
    </div>
  {/if}
  <button
    type="button"
    class="cite"
    aria-label={copyLabel}
    title={copyLabel}
    onclick={() => copy(lineText(line, mode, expanded) + '\n' + address)}
    disabled={!canCopyLine(line, mode, expanded)}
  >
    ❞
  </button>
</div>

<style>
  .pair {
    position: relative;
    border-radius: 5px;
  }
  .pair:hover,
  .pair:focus-within {
    background: var(--r-panel);
  }
  .pair:has(.cu-row):not(:first-child) {
    margin-top: 1.25em;
  }
  .ln {
    display: grid;
    grid-template-columns: 2.6em minmax(0, 1fr) 2.6em;
    align-items: baseline;
  }
  .n {
    padding-right: 0.85em;
    color: var(--r-mute);
    font-family: var(--sans);
    font-size: 0.7em;
    line-height: 1.2;
    font-variant-numeric: tabular-nums;
    text-align: right;
    overflow-wrap: anywhere;
  }
  .cu {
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
  .missing {
    color: var(--r-mute);
  }
  button {
    cursor: pointer;
    background: none;
    color: var(--r-mute);
    border: 0;
  }
  .cite {
    position: absolute;
    right: 0;
    top: 0;
    opacity: 0;
    padding: 0;
    width: 1.55rem;
    height: 1.55rem;
    font: 1rem var(--sans);
  }
  .pair:hover .cite:enabled,
  .cite:focus-visible {
    opacity: 1;
  }
  button:hover {
    color: var(--r-ink);
  }
</style>
