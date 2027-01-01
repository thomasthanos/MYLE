<script lang="ts">
  /* One card of readings. It shows as much as its place has room for, and a tap opens its graphs. */
  import type { Card } from "./cards";
  import type { History } from "./history.svelte";
  import Plot from "./Plot.svelte";
  import type { Fact, Units } from "./readings";

  let { card, history, units, onopen }: { card: Card; history: History; units: Units; onopen: () => void } = $props();

  const said = ({ label, text, word }: Fact) => [label, text, word].filter(Boolean).join(" ");
  const spoken = $derived([card.title, ...[card.big, card.beside, ...card.rows].filter((one) => one !== undefined).map(said)].join(", "));
</script>

{#snippet word(one: Fact)}<small class={one.word.toLowerCase()}>{one.word}</small>{/snippet}

<button class="glass" class:list={!card.big} aria-label={spoken} onclick={onopen}>
  <span class="title">{card.title}</span>
  {#if card.big && card.beside}
    <strong class:old={card.big.old}>{card.big.text}</strong>
    <b class="beside" class:old={card.beside.old}>{card.beside.text}</b>
    <span class="more">{card.rows.map(({ text }) => text).join(" · ")}</span>
    {@render word(card.beside)}
  {:else}
    <span class="rows">
      <!-- Not by their names: the user may call two fans the same. -->
      {#each card.rows as one, index (index)}
        <span class="row" class:old={one.old}>
          <span class="label">{one.label}</span>
          <span class="value"><b>{one.text}</b> {@render word(one)}</span>
          {#if one.level !== undefined}<span class="bar"><i style:transform={`scaleX(${one.level / 100})`}></i></span>{/if}
        </span>
      {/each}
    </span>
  {/if}
  {#if card.graphs[0]}
    <span class="caption">{card.graphs[0].label}</span>
    <span class="plot"><Plot series={card.graphs[0]} {history} {units} /></span>
  {/if}
</button>

<style>
  button { position: relative; display: grid; grid-template: "title title" auto "big beside" auto "more word" auto "plot plot" minmax(0, 1fr) / minmax(0, 1fr) auto; column-gap: 10px; width: 100%; height: 100%; padding: 10px 16px; overflow: hidden; border-radius: var(--radius-md); color: var(--text-1); font: inherit; text-align: start; cursor: pointer; }

  button:active { filter: brightness(1.12); }

  .title { grid-area: title; color: var(--text-2); font-size: var(--fs-sm); font-weight: 700; line-height: 1.3; }

  strong { grid-area: big; align-self: baseline; font-size: var(--fs-3xl); line-height: 1; }

  button > b { grid-area: beside; align-self: baseline; font-size: var(--fs-2xl); line-height: 1; text-align: end; }

  .more { grid-area: more; overflow: hidden; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.35; text-overflow: ellipsis; white-space: nowrap; }

  small { color: var(--text-2); font-size: var(--fs-sm); font-weight: 400; }

  button > small { grid-area: word; line-height: 1.35; text-align: end; }

  .warm { color: var(--warn); font-weight: 700; }

  .hot { color: var(--danger); font-weight: 700; }

  .old { opacity: 0.55; }

  .plot { grid-area: plot; min-height: 0; margin-top: 10px; }

  /* Beside a big number there is no question what the graph is of. */
  .caption { display: none; grid-area: caption; margin-top: 12px; color: var(--text-3); font-size: var(--fs-xs); line-height: 1; }

  .list { grid-template: "title" auto "rows" auto "caption" auto "plot" minmax(0, 1fr) / minmax(0, 1fr); }

  .list .title { margin-bottom: 6px; }

  .list .caption { display: block; }

  .list .plot { margin-top: 6px; }

  .rows { grid-area: rows; display: grid; gap: 10px; }

  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: baseline; gap: 4px 10px; }

  .label { overflow: hidden; color: var(--text-2); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .value { text-align: end; white-space: nowrap; }

  .value b { font-size: var(--fs-lg); }

  .bar { grid-column: 1 / -1; height: 6px; overflow: hidden; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); }

  .bar i { display: block; height: 100%; background: var(--accent); transform-origin: left; }

  /* One cell high: the graph stands behind the numbers, and a list needs no title. */
  @container (height < 180px) {
    button:not(.list) { grid-template-rows: auto 1fr auto; grid-template-areas: "title title" "big beside" "more word"; }

    .plot { position: absolute; inset: 30% 0 0; z-index: -1; margin: 0; opacity: 0.6; }

    .plot :global(.line) { display: none; }

    .list { grid-template: "rows" 1fr / minmax(0, 1fr); }

    .list .title, .list .caption { display: none; }

    .list .rows { align-content: space-evenly; gap: 0; }

    .list .row:nth-child(n + 3) { display: none; }

    .list .plot { display: none; }
  }

  @container (180px <= height < 300px) {
    .list:has(.row:nth-child(3)) :is(.plot, .caption) { display: none; }
  }

  /* The first of them count the most. All of them are in the view of the sensors. */
  @container (180px <= height < 400px) {
    .list .row:nth-child(n + 5) { display: none; }
  }

  @container (height >= 400px) {
    .list .row:nth-child(n + 7) { display: none; }
  }
</style>
