<script lang="ts">
  /* A card that is a slider as a whole. The value follows the finger's move, and does not jump to where it went down. */
  import type { Snippet } from "svelte";
  import { TAP, dragged, noClick, noGliding, type Range } from "./touch";

  let { label, value = $bindable(), min, max, rest, step = 5, scrolls = false, ontap, children }: Range & {
    label: string;
    value: number;
    step?: number;
    /** It is in a list that moves up and down under a finger. */
    scrolls?: boolean;
    /** A finger that did not move, and where. */
    ontap?: (x: number) => void;
    /** What stands on it, instead of the label and the percent. */
    children?: Snippet;
  } = $props();

  let card: HTMLDivElement;
  /** One finger at a time: a second one on the same card changes nothing. `moves`: it is more than a tap. */
  let drag = $state<{ pointer: number; x: number; y: number; from: number; width: number; moves: boolean } | null>(null);
  let strayed = false;

  function down(event: PointerEvent) {
    if (drag || event.button !== 0) return;
    card.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, from: value, width: card.clientWidth, moves: !ontap };
    strayed = false;
  }
  function move(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    strayed ||= Math.abs(event.clientY - drag.y) >= TAP;
    if (!drag.moves) {
      if (Math.abs(event.clientX - drag.x) < TAP) return;
      // Counted from here, so the value does not jump.
      drag = { ...drag, moves: true, x: event.clientX };
    }
    value = dragged(drag.from, event.clientX - drag.x, drag.width, { min, max, rest });
  }
  // Lifted, or taken away by Windows or the list: it ends either way, and the value stays.
  function end(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }
  function lift(event: PointerEvent) {
    const tapped = drag?.pointer === event.pointerId && !drag.moves && !strayed;
    end(event);
    if (tapped) ontap?.(event.clientX);
  }
  function key(event: KeyboardEvent) {
    if (event.key === "Enter") ontap?.(Infinity);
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
  class:held={drag?.moves}
  class:scrolls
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
  onpointerup={lift}
  onpointercancel={end}
  onlostpointercapture={end}
  onkeydown={key}
  {@attach (element: HTMLElement) => noGliding(element, () => !scrolls || !!drag?.moves)}
  {@attach noClick}
>
  {#if children}{@render children()}{:else}<span>{label}</span><strong>{value}%</strong>{/if}
</div>

<style>
  .slide { position: relative; display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: var(--touch); padding: 0 24px; overflow: hidden; touch-action: none; cursor: ew-resize; font-size: var(--fs-xl); font-weight: 700; }

  /* The level fills the card behind its words. */
  .slide::before { content: ""; position: absolute; inset: 0; background: var(--selected); transform: scaleX(var(--at)); transform-origin: left; }

  .held { border-color: var(--accent); }

  .scrolls { touch-action: pan-y; }

  .slide > :global(*) { position: relative; pointer-events: none; }

  strong { font-size: var(--fs-2xl); line-height: 1; }
</style>
