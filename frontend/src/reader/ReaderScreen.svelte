<script lang="ts">
  import { onMount } from 'svelte'
  import { watchSystemTheme } from '../theme.svelte'
  import Reader from './Reader.svelte'
  import Tree from './Tree.svelte'
  import type { CthNode, FragmentDoc, FragmentKey, ReaderApi, WindowApi } from './types'

  interface Props {
    /** Путь к собранному пакету: тот же, что отдает `corpus_location`. */
    pkg: string
    api: ReaderApi
    /** Управление окном. Без него кнопки окна не рисуются. */
    windowApi?: WindowApi
  }

  const { pkg, api, windowApi }: Props = $props()

  onMount(watchSystemTheme)

  // Дерево на 24 тысячи фрагментов и документ с сотнями строк не должны становиться глубокими прокси.
  let tree = $state.raw<CthNode[]>([])
  let doc = $state.raw<FragmentDoc | null>(null)
  let selected = $state<FragmentKey | null>(null)
  let message = $state('Читаю корпус…')
  let notice = $state('')
  let collapsed = $state(false)
  let drawer = $state(false)

  let ticket = 0
  let disposed = false
  let noticeTimer: ReturnType<typeof setTimeout> | undefined

  let width = $state(window.innerWidth)
  const narrow = $derived(width <= 760)
  const treeShown = $derived(narrow ? drawer : !collapsed)
  const describe = (e: unknown) => (e instanceof Error ? e.message : String(e))

  function say(text: string) {
    if (disposed) return
    notice = text
    clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => (notice = ''), 3200)
  }

  function toggleTree() {
    if (narrow) drawer = !drawer
    else collapsed = !collapsed
  }

  onMount(() => {
    api
      .tree(pkg)
      .then((t) => {
        if (disposed) return
        tree = t
        message = 'Выберите фрагмент слева.'
      })
      .catch((e: unknown) => {
        if (!disposed) message = describe(e)
      })
    return () => {
      disposed = true
      ticket++
      clearTimeout(noticeTimer)
    }
  })

  async function select(key: FragmentKey) {
    selected = key
    drawer = false
    const mine = ++ticket // при быстром переборе отвечает только последний запрос
    if (!doc) message = 'Открываю…'
    try {
      const d = await api.fragment(pkg, key)
      if (mine !== ticket) return
      doc = d
      message = ''
    } catch (e) {
      if (mine !== ticket) return
      doc = null
      message = describe(e)
    }
  }

  async function pdf() {
    if (!doc) return
    try {
      await api.savePdf(pkg, doc.key)
    } catch (e) {
      say(describe(e))
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 'b') {
      e.preventDefault()
      toggleTree()
    } else if (e.key === 'Escape' && drawer) {
      drawer = false
    }
  }
</script>

<svelte:window {onkeydown} bind:innerWidth={width} />

<div class="screen" class:collapsed class:open={drawer}>
  <aside inert={!treeShown}>
    <Tree {tree} {selected} onselect={select} />
  </aside>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="scrim" onclick={() => (drawer = false)}></div>
  <main>
    <Reader {doc} {message} {treeShown} ontree={toggleTree} onpdf={pdf} {windowApi} onfail={say} />
  </main>
  {#if notice}
    <div class="toast" role="status">{notice}</div>
  {/if}
</div>

<style>
  /*
   * Токены экрана выведены из палитры `app.css`: текст, заголовок, фон и рамка контрола.
   * Без явного выбора экран наследует системную тему.
   * Интерфейс набран `--sans`; шрифт с засечками объявлен здесь один раз и нужен только листу
   * с хеттским текстом. `--corpus` стоит перед общим serif, как в остальных стеках проекта.
   */
  .screen {
    --r-ink: var(--text-h);
    --r-mute: var(--text);
    --r-line: var(--control);
    --r-paper: var(--bg);
    --r-panel: rgb(127 127 140 / 0.07);
    --r-sel: rgb(127 127 140 / 0.15);
    --r-lac: rgb(127 127 140 / 0.75);
    --r-serif: 'Noto Serif', ui-serif, 'Iowan Old Style', Palatino, Georgia, var(--corpus), serif;

    position: relative;
    display: grid;
    flex: 1;
    min-width: 0;
    grid-template-columns: 21rem 1fr;
    height: 100svh;
    min-height: 0;
    color: var(--r-ink);
    background: var(--r-paper);
    font-family: var(--sans);
  }
  aside,
  main {
    min-width: 0;
    min-height: 0;
  }
  .scrim {
    display: none;
  }
  .toast {
    position: fixed;
    left: 50%;
    bottom: 1.5rem;
    transform: translateX(-50%);
    max-width: 90vw;
    padding: 0.55rem 0.95rem;
    border-radius: 8px;
    background: var(--r-ink);
    color: var(--r-paper);
  }

  @media (min-width: 761px) {
    .collapsed {
      grid-template-columns: 1fr;
    }
    .collapsed aside {
      display: none;
    }
  }
  @media (max-width: 760px) {
    .screen {
      grid-template-columns: 1fr;
    }
    aside {
      position: fixed;
      inset: 0 auto 0 0;
      width: min(100%, max(21rem, 80%));
      z-index: 5;
      background: var(--r-paper);
      transform: translateX(-102%);
      transition: transform 0.2s;
    }
    .open aside {
      transform: none;
    }
    .open .scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 4;
      background: rgb(0 0 0 / 0.28);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    aside {
      transition: none;
    }
  }
</style>
