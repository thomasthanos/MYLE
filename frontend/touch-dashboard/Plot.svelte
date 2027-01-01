<script lang="ts">
  /* The last five minutes of one reading, or fewer: a line for the mean of each moment, and a wash up to the highest in it. */
  import type { Series } from "./cards";
  import { BOX, draw, extremes, recent } from "./graph";
  import type { History } from "./history.svelte";
  import { scale, type Units } from "./readings";

  let { series, history, units, minutes = 5 }: { series: Series; history: History; units: Units; minutes?: number } = $props();

  const paths = $derived.by(() => {
    const span = minutes * 60_000, points = recent(history.of(series), history.at, span);
    const seen = extremes(points) ?? { lowest: 0, highest: 0 };
    return draw(points, history.at, scale(series.device, series.metric, seen, units), history.gap, span);
  });
</script>

<svg viewBox={`0 0 ${BOX.width} ${BOX.height}`} preserveAspectRatio="none" aria-hidden="true">
  <path class="area" d={paths.area} />
  <path class="peaks" d={paths.peaks} />
  <path class="line" d={paths.line} />
</svg>

<style>
  svg { display: block; width: 100%; height: 100%; overflow: hidden; }

  .area { fill: rgb(var(--accent-rgb) / 0.12); }

  .peaks { fill: rgb(var(--accent-rgb) / 0.22); }

  .line { fill: none; stroke: var(--accent); stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; vector-effect: non-scaling-stroke; }
</style>
