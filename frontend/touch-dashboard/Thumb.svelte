<script lang="ts">
  /* A small picture of a page: where its cards are. Discord is the light one. */
  import { size, type Grid } from "./grid";
  import type { Widget } from "./widgets";

  let { widgets, grid }: { widgets: Widget[]; grid: Grid } = $props();

  const { columns, rows } = $derived(size(grid));
</script>

<span class="picture" aria-hidden="true" style:grid-template={`repeat(${rows}, 1fr) / repeat(${columns}, 1fr)`} style:aspect-ratio={`${columns * 1.1} / ${rows}`}>
  {#each widgets as { id, kind, x, y, w, h } (id)}<i class:voice={kind === "voice"} style:grid-area={`${y + 1} / ${x + 1} / span ${h} / span ${w}`}></i>{/each}
</span>

<style>
  .picture { display: grid; flex: 0 1 auto; gap: 3px; min-height: 0; height: 100%; max-width: 100%; }

  i { border-radius: 4px; background: currentColor; opacity: 0.3; }

  .voice { opacity: 0.75; }
</style>
