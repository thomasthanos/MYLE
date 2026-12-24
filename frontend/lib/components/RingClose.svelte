<script lang="ts">
  // The × of a message that goes by itself: the ring around it runs out as its time does. Without a `life` it is a plain ×.
  import X from "@lucide/svelte/icons/x";

  let { label, life = null, paused = false, onclick }: { label: string; life?: number | null; paused?: boolean; onclick: () => void } = $props();
</script>

<button class="ring-close" type="button" aria-label={label} data-no-tooltip {onclick}>
  {#if life}
    <svg viewBox="0 0 26 26" aria-hidden="true">
      <circle cx="13" cy="13" r="12" />
      <circle class="left" cx="13" cy="13" r="12" pathLength="1" style:animation-duration="{life}ms" style:animation-play-state={paused ? "paused" : "running"} />
    </svg>
  {/if}
  <X size={13} strokeWidth={2.4} />
</button>

<style>
  .ring-close { position: relative; flex: none; display: grid; place-items: center; width: 26px; height: 26px; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text-3); cursor: pointer; transition: background 140ms, color 140ms; }
  .ring-close:hover { background: var(--press); color: var(--text-1); }
  .ring-close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .ring-close > :global(*) { grid-area: 1 / 1; }
  svg { width: 26px; height: 26px; transform: rotate(-90deg); fill: none; stroke: var(--line); stroke-width: 1.6; }
  .left { stroke: var(--tone, var(--text-2)); stroke-dasharray: 1; stroke-linecap: round; animation: run-out linear forwards; }
  @keyframes run-out { to { stroke-dashoffset: 1; } }
  /* With motion off the ring would be empty at once. */
  @media (prefers-reduced-motion: reduce) { .left { animation: none; } }
</style>
