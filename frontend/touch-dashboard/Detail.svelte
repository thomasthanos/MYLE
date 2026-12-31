<script lang="ts">
  /* An opened card: all of its graphs, over the whole view. A tap closes it, and a finger that moves over it reads any moment. */
  import type { Card } from "./cards";
  import type { History } from "./history.svelte";
  import Plots from "./Plots.svelte";
  import type { Units } from "./readings";
  import { noGliding } from "./touch";

  let { card, history, units, onclose }: { card: Card; history: History; units: Units; onclose: () => void } = $props();

  /** A finger that moved less than this was a tap. */
  const TAP = 10;
  let box: HTMLButtonElement;
  let down: { pointer: number; x: number } | undefined;
  let at = $state<number | null>(null);
  let read = false;

  function moved(event: PointerEvent) {
    if (down?.pointer !== event.pointerId || (at === null && Math.abs(event.clientX - down.x) < TAP)) return;
    const plot = box.querySelector(".plot")?.getBoundingClientRect();
    if (!plot) return;
    at = Math.min(1, Math.max(0, (event.clientX - plot.left) / plot.width));
    read = true;
  }
  function pressed(event: PointerEvent) {
    if (event.button !== 0) return;
    box.setPointerCapture(event.pointerId);
    down = { pointer: event.pointerId, x: event.clientX };
    read = false;
  }
  function lifted() {
    down = undefined;
    at = null;
  }
</script>

<button bind:this={box} class="glass" data-over onpointerdown={pressed} onpointermove={moved} onpointerup={lifted} onpointercancel={lifted} onlostpointercapture={lifted} onclick={() => { if (!read) onclose(); }} {@attach noGliding}>
  <span class="head"><b>{card.title}</b> <span>{card.detail}</span> <small>Tap to close</small></span>
  <span class="graphs" style:--count={card.graphs.length}><Plots series={card.graphs} {history} {units} {at} /></span>
</button>

<style>
  button { position: absolute; inset: 0; z-index: 1; display: grid; grid-template-rows: auto minmax(0, 1fr); gap: 12px; width: 100%; padding: 14px 20px 12px; color: var(--text-1); font: inherit; text-align: start; touch-action: none; cursor: pointer; container-type: size; }

  .head { display: flex; align-items: baseline; gap: 10px; }

  b { font-size: var(--fs-xl); }

  .head span { overflow: hidden; color: var(--text-2); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  small { flex: none; margin-left: auto; color: var(--text-3); font-size: var(--fs-sm); }

  .graphs { min-height: 0; }
</style>
