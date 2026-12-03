<script lang="ts">
  import { theme } from './theme.svelte'

  const options = [
    { value: 'light', label: 'Дневная тема' },
    { value: 'dark', label: 'Ночная тема' },
  ] as const
</script>

<div class="theme" role="radiogroup" aria-label="Тема оформления">
  {#each options as option (option.value)}
    <button
      type="button"
      role="radio"
      aria-checked={theme.current === option.value}
      aria-label={option.label}
      title={option.label}
      onclick={() => theme.set(option.value)}
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        {#if option.value === 'light'}
          <circle cx="12" cy="12" r="4" />
          <path
            d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M18.7 5.3l-1.6 1.6M6.9 17.1l-1.6 1.6"
          />
        {:else}
          <path d="M20 14.2A8 8 0 0 1 9.8 4 8 8 0 1 0 20 14.2z" />
        {/if}
      </svg>
    </button>
  {/each}
</div>

<style>
  .theme {
    display: flex;
    gap: 0.25rem;
  }
  button {
    display: grid;
    place-items: center;
    width: 1.9rem;
    height: 1.9rem;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--r-mute, var(--text));
    cursor: pointer;
  }
  button:hover {
    background: var(--r-sel, var(--control));
  }
  button[aria-checked='true'] {
    background: var(--r-sel, var(--control));
    color: var(--r-ink, var(--text-h));
  }
  button:focus-visible {
    outline: 1.5px solid var(--r-ink, var(--text-h));
    outline-offset: 2px;
  }
  svg {
    width: 1.2rem;
    height: 1.2rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
