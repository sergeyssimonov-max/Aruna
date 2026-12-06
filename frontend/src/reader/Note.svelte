<script lang="ts">
  import type { Part } from './types'
  const { part, title = false }: { part: Part; title?: boolean } = $props()
  const label = $derived(title ? 'Примечание к рукописи' : 'Примечание')
  let opened = $state(false)
</script>

<button
  class={['note', { title }]}
  type="button"
  title={label}
  aria-label={label}
  aria-expanded={opened}
  onclick={() => (opened = !opened)}>{title ? label : '⁎'}</button
>{#if opened}<span class="annotation"
    >({#if part.note?.length}{#each part.note as paragraph, i (i)}{i
          ? '\n'
          : ''}{#each paragraph as run, n (n)}<span data-k={run.k}>{run.t}</span
          >{/each}{/each}{:else}{part.t}{/if})</span
  >{/if}

<style>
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
