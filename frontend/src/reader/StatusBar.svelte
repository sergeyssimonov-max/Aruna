<script lang="ts">
  import ThemeToggle from './ThemeToggle.svelte'
  import type { FragmentMeta } from './types'

  const { meta, secondary = false }: { meta: FragmentMeta | null; secondary?: boolean } = $props()

  const dash = '–'
  const items = $derived<readonly (readonly [string, string | null])[]>(
    meta
      ? [
          ['Lang', meta.lang],
          ['Corpus', meta.corpus],
          ['Editor', meta.editor],
          ['Year', meta.year],
        ]
      : [],
  )
</script>

<!-- Нижняя строка: реквизиты документа слева, переключатель темы в правом углу.
     Размер текста тот же, что у верхней строки (единый размер окна, `app.css`). -->
<footer class="status">
  {#if meta}
    <dl aria-label="Реквизиты документа">
      {#each items as [label, value] (label)}
        <div>
          <dt>{label}</dt>
          <dd>{value || dash}</dd>
        </div>
      {/each}
    </dl>
  {/if}
  {#if !secondary}<div class="corner"><ThemeToggle /></div>{/if}
</footer>

<style>
  .status {
    display: flex;
    align-items: center;
    gap: 1rem;
    border-top: 1px solid var(--r-line);
    padding: 0.75rem 1.5rem;
    color: var(--r-mute);
  }
  dl {
    display: flex;
    flex-wrap: wrap;
    flex: 1;
    min-width: 0;
    gap: 0.15rem 1.75rem;
    margin: 0;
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
  dl > div:first-child dd {
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .corner {
    margin-left: auto;
  }
  @media (max-width: 760px) {
    .status {
      padding: 0.75rem 1rem;
    }
  }
</style>
