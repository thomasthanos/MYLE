<script lang="ts">
  /* A number that goes up and down a step at a time. */
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";

  let { label, value, text, step, least, most, onchange }: { label: string; value: number; text: string; step: number; least: number; most: number; onchange: (value: number) => void } = $props();

  const to = (next: number) => Math.min(most, Math.max(least, next));
</script>

<div role="group" aria-label={label}>
  <button class="btn" aria-label={`${label}: less`} disabled={value <= least} onclick={() => onchange(to(value - step))}><Minus size={22} /></button>
  <b>{text}</b>
  <button class="btn" aria-label={`${label}: more`} disabled={value >= most} onclick={() => onchange(to(value + step))}><Plus size={22} /></button>
</div>

<style>
  div { display: grid; flex: 1; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 6px; min-width: 0; }

  .btn { width: var(--touch); padding: 0; }

  b { overflow: hidden; font-size: var(--fs-lg); font-variant-numeric: tabular-nums; text-align: center; white-space: nowrap; }
</style>
