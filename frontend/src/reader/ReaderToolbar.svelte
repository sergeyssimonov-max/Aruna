<script lang="ts">
  import ReaderModes from './ReaderModes.svelte'
  import WindowControls from './WindowControls.svelte'
  import { MAX_ZOOM, MIN_ZOOM, type Mode } from './session'
  import type { FragmentDoc, PageNavigation, WindowApi } from './types'

  interface Props {
    doc: FragmentDoc | null
    siglum: string
    treeShown: boolean
    ontree: () => void
    onpdf: () => void
    savingPdf: boolean
    windowApi?: WindowApi
    onfail?: (message: string) => void
    secondary: boolean
    oncompare?: () => void
    comparing: boolean
    mode: Mode
    onmode: (value: Mode) => void
    navigation?: PageNavigation
  }

  const {
    doc,
    siglum,
    treeShown,
    ontree,
    onpdf,
    savingPdf,
    windowApi,
    onfail,
    secondary,
    oncompare,
    comparing,
    mode,
    onmode,
    navigation,
  }: Props = $props()
  const index = $derived(navigation?.index ?? 0)
  const zoom = $derived(navigation?.zoom ?? 1)
  const page = $derived(doc?.pages[index])
  const description = $derived(
    doc ? 'CTH ' + doc.cth + (doc.cthName ? ' · ' + doc.cthName : '') : '',
  )
  const pageInfo = $derived(
    doc && page ? `${page.side ? page.side + ' · ' : ''}${index + 1} / ${doc.pages.length}` : '',
  )
</script>

<header>
  {#if !secondary}
    <button
      type="button"
      class="tree-toggle"
      aria-label={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
      title={treeShown ? 'Свернуть дерево' : 'Показать дерево'}
      aria-pressed={treeShown}
      onclick={ontree}
    >
      ☰
    </button>
  {/if}
  <h1 class="title" title={doc ? siglum + ' | ' + description : undefined}>
    {#if doc}
      <span>{siglum}</span><span class="divider">|</span><span>
        CTH {doc.cth}
      </span>{#if doc.cthName}&nbsp;·&nbsp;<span>{doc.cthName}</span>{/if}
    {/if}
  </h1>

  <div class="ctl">
    {#if !secondary && oncompare}
      <button
        type="button"
        class="compare"
        aria-label="Сравнение рукописей"
        aria-pressed={comparing}
        title={comparing ? 'Закрыть вторую панель' : 'Сравнить две рукописи'}
        onclick={oncompare}
      >
        <svg
          width="20"
          height="20"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.8"
          aria-hidden="true"
        >
          <rect x="2" y="4" width="20" height="16" rx="2" />
          <path d="M12 4v16" />
        </svg>
      </button>
      <span class="sep"></span>
    {/if}
    <ReaderModes {mode} {onmode} />
    <span class="sep"></span>
    <button
      type="button"
      aria-label="Предыдущая страница"
      title="Предыдущая страница"
      disabled={!doc || index === 0}
      onclick={() => navigation?.go(-1)}
    >
      ‹
    </button>
    <output aria-live="polite" class="pg" title={pageInfo}>{pageInfo}</output>
    <button
      type="button"
      aria-label="Следующая страница"
      title="Следующая страница"
      disabled={!doc || index >= doc.pages.length - 1}
      onclick={() => navigation?.go(1)}
    >
      ›
    </button>

    <span class="sep"></span>

    <button
      type="button"
      class="zb"
      aria-label="Уменьшить"
      title="Уменьшить"
      disabled={zoom <= MIN_ZOOM}
      onclick={() => navigation?.setZoom(zoom - 0.1)}
    >
      −
    </button>
    <button
      type="button"
      class="z"
      aria-label="Вернуть масштаб 100%"
      title="Вернуть 100%"
      disabled={zoom === 1}
      onclick={() => navigation?.setZoom(1)}
    >
      {Math.round(zoom * 100)}%
    </button>
    <button
      type="button"
      class="zb"
      aria-label="Увеличить"
      title="Увеличить"
      disabled={zoom >= MAX_ZOOM}
      onclick={() => navigation?.setZoom(zoom + 0.1)}
    >
      +
    </button>

    <span class="sep"></span>

    <button
      type="button"
      class="pdf"
      aria-label="Скачать PDF"
      title={doc && !doc.pdf ? 'PDF для этого документа не построен' : 'Скачать PDF'}
      disabled={!doc?.pdf || savingPdf}
      onclick={onpdf}
    >
      ↓<span>PDF</span>
    </button>

    {#if windowApi}
      <span class="sep"></span>
      <WindowControls api={windowApi} {onfail} />
    {/if}
  </div>
</header>

<style>
  header {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.75rem 1.5rem;
    border-bottom: 1px solid var(--r-line);
  }
  /* Интерфейсный шрифт без засечек, тот же, что у дерева и кнопок. Засечки – только в листе. */
  .title {
    flex: 1;
    min-width: 0;
    margin: 0;
    font: inherit;
    color: var(--r-ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .divider {
    margin: 0 0.5em;
    color: var(--r-lac);
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  .tree-toggle {
    margin-left: -0.4rem;
    color: var(--r-mute);
  }
  .ctl .z {
    width: auto;
    min-width: 3.4rem;
    padding: 0 0.4rem;
    font-size: 1em;
    font-variant-numeric: tabular-nums;
  }
  .ctl .z:disabled {
    color: var(--r-mute);
  }
  .ctl .pdf {
    display: flex;
    align-items: center;
    gap: 0.4rem;
    width: auto;
    padding: 0 0.6rem;
    font-size: 1em;
  }
  .pg {
    min-width: 5.2rem;
    color: var(--r-mute);
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  .sep {
    width: 1px;
    height: 1rem;
    margin: 0 0.4rem;
    background: var(--r-line);
  }

  .compare {
    padding: 0;
    color: var(--r-mute);
    margin-right: 0.5rem;
  }
  .compare[aria-pressed='true'] {
    background: var(--r-sel);
    color: var(--r-ink);
  }
  @container (max-width: 730px) {
    header {
      flex-wrap: wrap;
      gap: 0.4rem;
      padding: 0.6rem 0.8rem;
    }
    .title {
      flex-basis: calc(100% - 2.5rem);
      min-height: 1.9rem;
      line-height: 1.9rem;
    }
    .ctl {
      flex-wrap: wrap;
      flex: 1 0 100%;
      justify-content: space-between;
    }
    .pg {
      min-width: 3.6rem;
    }
    .sep {
      display: none;
    }
    .ctl .pdf {
      padding: 0 0.25rem;
    }
  }
  @container (max-width: 450px) {
    .pdf span {
      display: none;
    }
    .ctl {
      gap: 0;
    }
    header button {
      width: 1.6rem;
      padding: 0;
    }
    .ctl .z {
      min-width: 3rem;
      padding: 0;
    }
  }
</style>
