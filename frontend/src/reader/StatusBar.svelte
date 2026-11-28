<script lang="ts">
  import type { FragmentMeta } from './types'

  const { meta }: { meta: FragmentMeta } = $props()

  const dash = '–'
  const items = $derived([
    ['Lang', meta.lang],
    ['Corpus', meta.corpus],
    ['Editor', meta.editor],
    ['Year', meta.year],
  ] as const)
</script>

<footer class="status" aria-label="Реквизиты документа">
  <dl>
    {#each items as [label, value] (label)}
      <div>
        <dt>{label}</dt>
        <dd>{value || dash}</dd>
      </div>
    {/each}
  </dl>
</footer>

<style>
  .status {
    border-top: 1px solid var(--r-line);
    padding: 0.55rem 1.5rem;
    color: var(--r-mute);
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    gap: 0.15rem 1.75rem;
    margin: 0;
    font-size: 0.8667em;
  }
  div {
    display: flex;
    gap: 0.45rem;
    min-width: 0;
  }
  dt {
    color: var(--r-mute);
  }
  dd {
    margin: 0;
    min-width: 0;
    color: var(--r-ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    user-select: text;
  }
  @media (max-width: 760px) {
    .status {
      padding: 0.5rem 1rem;
    }
  }
</style>
