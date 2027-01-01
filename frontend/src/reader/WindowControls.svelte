<script lang="ts">
  import type { WindowApi } from './types'

  interface Props {
    api: WindowApi
    onfail?: (message: string) => void
  }

  const { api, onfail }: Props = $props()

  async function run(action: () => Promise<void>) {
    try {
      await action()
    } catch (e) {
      onfail?.(e instanceof Error ? e.message : String(e))
    }
  }
</script>

<div class="win">
  <button
    type="button"
    aria-label="Свернуть окно"
    title="Свернуть окно"
    onclick={() => run(() => api.minimize())}
  >
    –
  </button>
  <button
    type="button"
    aria-label="Развернуть окно"
    title="Развернуть окно"
    onclick={() => run(() => api.toggleMaximize())}
  >
    □
  </button>
  <button
    type="button"
    aria-label="Во весь экран"
    title="Во весь экран"
    onclick={() => run(() => api.toggleFullscreen())}
  >
    ⤢
  </button>
</div>

<style>
  .win {
    display: flex;
    gap: 0.25rem;
  }
  button {
    display: grid;
    place-items: center;
    width: 1.9rem;
    height: 1.9rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--r-ink);
    font: inherit;
    font-size: 1.05rem;
    cursor: pointer;
  }
  button:hover {
    background: var(--r-sel);
  }
  button:focus-visible {
    outline: 1.5px solid var(--r-ink);
    outline-offset: 2px;
  }
</style>
