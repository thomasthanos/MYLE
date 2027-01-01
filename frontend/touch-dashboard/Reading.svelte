<script lang="ts">
  /* What the user has picked to see by itself: a number, a bar, or up to three graphs. A tap opens its graphs. */
  import type { Card } from "./cards";
  import { extremes } from "./graph";
  import type { History } from "./history.svelte";
  import Plot from "./Plot.svelte";
  import { scale, type Units } from "./readings";
  import type { Widget } from "./widgets";

  let { widget, card, history, units, onopen }: { widget: Widget; card: Card; history: History; units: Units; onopen: () => void } = $props();

  const look = $derived(widget.look ?? "number");
  const spoken = $derived(card.rows.map(({ label, text, word }) => [label, text, word].filter(Boolean).join(" ")).join(", "));
  /** How full the bar is: from where the scale of the reading begins to where it ends. */
  const full = $derived.by(() => {
    const [graph] = card.graphs, value = graph?.device.readings[graph.metric]?.value;
    if (!graph || value === undefined) return 0;
    const { low, top } = scale(graph.device, graph.metric, extremes(history.of(graph)) ?? { lowest: 0, highest: value }, units);
    return Math.min(1, Math.max(0, (value - low) / (top - low)));
  });
</script>

<button class="glass" class:graphs={look === "graph"} aria-label={spoken || "Reading"} onclick={onopen}>
  {#if look === "graph"}
    {#each card.rows as { label, text, old }, index (index)}
      <span class="one">
        <span class="line" class:old><span>{label}</span> <b>{text}</b></span>
        <span class="plot">{#if card.graphs[index]}<Plot series={card.graphs[index]} {history} {units} minutes={widget.minutes} />{/if}</span>
      </span>
    {/each}
  {:else if card.big}
    <span class="label">{card.big.label}</span>
    <!-- As large as its letters leave room for. -->
    <strong class="figure" class:old={card.big.old} style:--letters={Math.max(3, card.big.text.length)}>{card.big.text}</strong>
    {#if card.big.word}<small class={card.big.word.toLowerCase()}>{card.big.word}</small>{/if}
    {#if look === "bar"}<span class="bar"><i style:transform={`scaleX(${full})`}></i></span>{/if}
  {/if}
</button>

<style>
  button { display: flex; flex-direction: column; justify-content: center; gap: 1px; width: 100%; height: 100%; padding: 4px 8px; overflow: hidden; border-radius: var(--radius-md); color: var(--text-1); font: inherit; text-align: start; cursor: pointer; }

  button:active { filter: brightness(1.12); }

  .label { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; color: var(--text-2); font-size: clamp(16px, (100cqi - 18px) / 5.8, var(--fs-sm)); line-height: 1.15; }

  .figure { font-size: clamp(16px, (100cqi - 28px) / var(--letters) / 0.57, var(--largest)); font-variant-numeric: tabular-nums; line-height: 1.1; white-space: nowrap; --largest: calc(32px * var(--larger, 1)); }

  small { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.15; white-space: nowrap; }

  .warm { color: var(--warn); font-weight: 700; }

  .hot { color: var(--danger); font-weight: 700; }

  .old { opacity: 0.55; }

  .bar { flex: none; height: 8px; margin-top: 4px; overflow: hidden; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); }

  .bar i { display: block; height: 100%; background: var(--accent); transform-origin: left; }

  .graphs { justify-content: stretch; gap: 8px; padding: 10px 12px; }

  .one { display: grid; flex: 1; grid-template-rows: auto minmax(0, 1fr); gap: 4px; min-height: 0; }

  .line { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; min-width: 0; font-size: var(--fs-sm); line-height: 1.15; }

  .line span { overflow: hidden; color: var(--text-2); text-overflow: ellipsis; white-space: nowrap; }

  .line b { flex: none; font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .plot { min-height: 0; }

  @container (height < 180px) {
    .one:nth-child(n + 2) { display: none; }

    /* There is no room for both. */
    small:has(+ .bar) { display: none; }
  }

  @container (width >= 200px) {
    button { padding: 6px 14px; }

    .figure { --largest: var(--fs-3xl); }
  }

  @container (width >= 200px) and (height >= 180px) {
    .label { font-size: var(--fs-md); }

    .figure { --largest: calc(var(--fs-3xl) * 1.5); }

    .bar { height: 14px; margin-top: 10px; }
  }
</style>
