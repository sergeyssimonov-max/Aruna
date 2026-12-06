<script lang="ts">
  import { labelOf, runs, visibleText, type Hit } from './reading-text'
  import type { Mode as ReadingMode } from './session'
  import type { Line } from './types'
  import Note from './Note.svelte'
  const {
    line,
    mode,
    hit,
    allNumbers,
    address,
    copy,
  }: {
    line: Line
    mode: ReadingMode
    hit?: Hit
    allNumbers: boolean
    address: string
    copy: (text: string) => void
  } = $props()
  const number = $derived(labelOf(line))
  const show = $derived(allNumbers || line.n === null || line.n === 1 || line.n % 5 === 0)
  const signs = $derived(runs(line, 'signs'))
  const text = $derived(runs(line, 'text'))
</script>

{#snippet rich(parts: ReturnType<typeof runs>, match?: Hit)}
  {#each parts as { part, start }, j (j)}
    {#if part.k === 'note'}
      <Note {part} />
    {:else}
      {@const from = match ? Math.max(0, match.start - start) : 0}
      {@const until = match ? Math.min(part.t.length, match.end - start) : 0}
      <span data-k={part.k}
        >{#if until > from}{part.t.slice(0, from)}<mark>{part.t.slice(from, until)}</mark
          >{part.t.slice(until)}{:else}{part.t}{/if}</span
      >
    {/if}
  {/each}
{/snippet}

<div class="pair">
  {#if mode !== 'text' && (signs.length || mode === 'signs')}
    <div class="ln cu-row">
      <span class="n">{mode === 'signs' && show ? number : ''}</span>
      {#if signs.length}<span class="cu" lang="hit-Xsux"
          >{#if !line.cuParts?.length && hit?.layer !== 'signs'}{line.cuneiform}{:else}{@render rich(
              signs,
              hit?.layer === 'signs' ? hit : undefined,
            )}{/if}</span
        >
      {:else}<span class="missing" aria-label="Клинопись отсутствует" title="Клинопись отсутствует"
          >–</span
        >{/if}
    </div>
  {/if}
  {#if mode !== 'signs'}
    <div class="ln">
      <span class="n">{show ? number : ''}</span>
      <span class="t">{@render rich(text, hit?.layer === 'text' ? hit : undefined)}</span>
    </div>
  {/if}
  <button
    type="button"
    class="cite"
    aria-label={'Копировать цитату ' + address}
    title={'Копировать цитату ' + address}
    onclick={(e) => {
      const row = e.currentTarget.parentElement
      if (row) copy(visibleText(row) + '\n' + address)
    }}
    disabled={mode === 'signs'
      ? !signs.length
      : mode === 'text'
        ? !text.length
        : !text.length && !signs.length}>❞</button
  >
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
  [data-k='sum'] {
    font-size: 0.92em;
    letter-spacing: 0.05em;
  }
  [data-k='det'],
  [data-k='sup'],
  [data-k='sub'] {
    font-size: 0.7em;
    line-height: 0;
    vertical-align: super;
  }
  [data-k='det'] {
    margin-right: 0.05em;
    color: var(--r-mute);
  }
  [data-k='sub'] {
    vertical-align: sub;
  }
  [data-k='lac'] {
    color: var(--r-mute);
  }
  button {
    cursor: pointer;
    background: none;
    color: var(--r-mute);
    border: 0;
  }
  mark {
    background: var(--r-sel);
    color: inherit;
    text-decoration: underline;
    text-underline-offset: 0.16em;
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
