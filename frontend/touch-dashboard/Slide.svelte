<script lang="ts">
  /* A card that is a slider as a whole. The value follows the finger's move, and does not jump to where it went down. */
  import type { Snippet } from "svelte";
  import { dragged, noGliding, type Range } from "./touch";

  let { label, value = $bindable(), min, max, rest, step = 5, children }: Range & {
    label: string;
    value: number;
    step?: number;
    /** What stands on it, instead of the label and the percent. */
    children?: Snippet;
  } = $props();

  let card: HTMLDivElement;
  /** One finger at a time: a second one on the same card changes nothing. */
  let drag = $state<{ pointer: number; x: number; from: number; width: number } | null>(null);

  function down(event: PointerEvent) {
    if (drag || event.button !== 0) return;
    card.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, x: event.clientX, from: value, width: card.clientWidth };
  }
  function move(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) value = dragged(drag.from, event.clientX - drag.x, drag.width, { min, max, rest });
  }
  // Lifted, or taken away by Windows: it ends either way, and the value stays.
  function end(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }
  function key(event: KeyboardEvent) {
    const to = {
      ArrowLeft: value - step, ArrowDown: value - step, ArrowRight: value + step, ArrowUp: value + step, Home: min, End: max,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    value = Math.min(max, Math.max(min, to));
  }
</script>

<div
  bind:this={card}
  class="slide surface"
  class:held={drag !== null}
  role="slider"
  tabindex="0"
  aria-label={label}
  aria-valuemin={min}
  aria-valuemax={max}
  aria-valuenow={value}
  aria-valuetext={`${value}%`}
  style:--at={(value - min) / (max - min)}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={end}
  onpointercancel={end}
  onlostpointercapture={end}
  onkeydown={key}
  {@attach noGliding}
>
  {#if children}{@render children()}{:else}<span>{label}</span><strong>{value}%</strong>{/if}
</div>

<style>
  .slide { position: relative; display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: var(--touch); padding: 0 24px; overflow: hidden; touch-action: none; cursor: ew-resize; font-size: var(--fs-xl); font-weight: 700; }

  /* The level fills the card behind its words. */
  .slide::before { content: ""; position: absolute; inset: 0; background: var(--selected); transform: scaleX(var(--at)); transform-origin: left; }

  .held { border-color: var(--accent); }

  .slide > :global(*) { position: relative; pointer-events: none; }

  strong { font-size: var(--fs-2xl); line-height: 1; }
</style>
