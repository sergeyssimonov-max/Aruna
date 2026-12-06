<script lang="ts">
  import type { Mode as ReadingMode } from './session'
  const { mode, onmode }: { mode: ReadingMode; onmode: (mode: ReadingMode) => void } = $props()
  const options = [
    ['both', 'Клинопись и транслитерация'],
    ['text', 'Транслитерация'],
    ['signs', 'Клинопись'],
  ] as const
</script>

<div class="modes" role="group" aria-label="Режим чтения">
  {#each options as [value, label] (value)}
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={mode === value}
      onclick={() => onmode(value)}
    >
      <svg width="21" height="21" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
        {#if value !== 'text'}
          <g transform={value === 'both' ? 'translate(0 -5)' : ''}>
            <path d="M2 7h8l-3 3v9H5v-9zM11 6l4 3h7v2h-7l-4 3zM12 14l4 2h5v1.5h-5l-4 2z" />
          </g>
        {/if}
        {#if value !== 'signs'}
          <path
            d={value === 'both' ? 'M3 17h18M3 21h13' : 'M3 6h18M3 12h18M3 18h13'}
            fill="none"
            stroke="currentColor"
            stroke-width="1.65"
            stroke-linecap="round"
          />
        {/if}
      </svg>
    </button>
  {/each}
</div>

<style>
  .modes {
    display: flex;
    border-radius: 7px;
    padding: 2px;
    background: var(--r-panel);
  }
  button {
    display: grid;
    place-items: center;
    cursor: pointer;
    border: none;
    background: transparent;
    color: var(--r-mute);
    width: 1.95rem;
    height: 1.9rem;
    border-radius: 5px;
    padding: 0;
  }
  button:hover {
    color: var(--r-ink);
  }
  button[aria-pressed='true'] {
    background: var(--r-sel);
    color: var(--r-ink);
  }
</style>
