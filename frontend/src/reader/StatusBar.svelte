<script lang="ts">
  import type { FragmentMeta } from './types'

  const { meta }: { meta: FragmentMeta | null } = $props()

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
</footer>

<style>
  .status {
    display: flex;
    align-items: center;
    flex: none;
    box-sizing: content-box;
    height: 1.9rem;
    border-top: 1px solid var(--r-line);
    padding: 0.75rem var(--theme-space, 1.5rem) 0.75rem 1.5rem;
    color: var(--r-mute);
  }
  dl {
    display: flex;
    white-space: nowrap;
    overflow-x: auto;
    align-items: center;
    height: 100%;
    flex: 1;
    min-width: 0;
    gap: 0.15rem 1.75rem;
    margin: 0;
  }
  div {
    display: flex;
    flex: none;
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
      padding-left: 1rem;
    }
  }
</style>
