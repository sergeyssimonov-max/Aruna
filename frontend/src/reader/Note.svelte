<script lang="ts">
  import { onDestroy } from 'svelte'
  import type { Part } from './types'
  const {
    part,
    expanded,
    title = false,
  }: { part: Part; expanded: Set<Part>; title?: boolean } = $props()
  const label = $derived(title ? 'Примечание к рукописи' : 'Примечание')
  const opened = $derived(expanded.has(part))

  function toggle() {
    if (opened) expanded.delete(part)
    else expanded.add(part)
  }

  // При смене стороны или скрытии слоя сноска закрывается и для копирования.
  onDestroy(() => {
    expanded.delete(part)
  })
</script>

<button
  class={['note', { title }]}
  type="button"
  title={label}
  aria-label={label}
  aria-expanded={opened}
  onclick={toggle}
>
  {title ? label : '⁎'}
</button>{#if opened}<span class="annotation">
    ({#if part.note?.length}{#each part.note as paragraph, i (i)}{i
          ? '\n'
          : ''}{#each paragraph as run, n (n)}<span data-k={run.k}>
            {run.t}
          </span>{/each}{/each}{:else}{part.t}{/if})
  </span>{/if}

<style>
  .annotation {
    white-space: pre-wrap;
    color: var(--r-mute);
    font-size: 0.92em;
  }
  button {
    cursor: pointer;
    background: none;
    color: var(--r-mute);
    border: 0;
  }
  .note {
    font: inherit;
    vertical-align: super;
    line-height: 0;
    padding: 0 0.1em;
  }

  button:hover {
    color: var(--r-ink);
  }
  .title {
    font: 1rem var(--sans);
    text-decoration: underline;
    text-underline-offset: 0.2em;
    vertical-align: baseline;
    padding-right: 0.5rem;
  }
</style>
