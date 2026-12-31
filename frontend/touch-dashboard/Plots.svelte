<script lang="ts">
  /* Graphs one below the other, on the same five minutes. Each has its own scale: degrees and watts on one would say nothing. A finger that moves over them reads any moment. */
  import type { Series } from "./cards";
  import { SPAN, ago, extremes, nearest } from "./graph";
  import type { History } from "./history.svelte";
  import Plot from "./Plot.svelte";
  import { say, scale, type Units } from "./readings";

  let { series, history, units, at = null }: { series: Series[]; history: History; units: Units; /** A moment, as a part of the width. */ at?: number | null } = $props();

  const MINUTES = [5, 4, 3, 2, 1, 0];
  /** "49 to 178 W": the unit once. */
  const between = (low: string, high: string) => {
    const unit = /[^\d.]+$/.exec(high)?.[0] ?? "";
    return `${unit && low.endsWith(unit) ? low.slice(0, -unit.length) : low} to ${high}`;
  };
  const rows = $derived(series.map((one) => {
    const points = history.of(one), seen = extremes(points);
    const text = (value: number) => say(one.metric, value, units);
    const range = scale(one.device, one.metric, seen ?? { lowest: 0, highest: 0 }, units);
    const moment = at === null ? points.at(-1) : nearest(points, history.at - (1 - at) * SPAN, history.gap);
    return { one, now: moment ? text(moment[1]) : "–", low: text(range.low), top: text(range.top), seen: seen ? between(text(seen.lowest), text(seen.highest)) : "" };
  }));
</script>

<div class="plots">
  {#each rows as { one, now, low, top, seen } (`${one.device.id} ${one.metric}`)}
    <div class="row">
      <div class="words">
        <span>{one.label}</span>
        <strong>{now}</strong>
        <small>{at !== null ? ago((1 - at) * SPAN) : seen}</small>
      </div>
      <div class="ends" aria-hidden="true"><span>{top}</span><span>{low}</span></div>
      <div class="plot">
        <Plot series={one} {history} {units} />
        {#if at !== null}<i style:left={`${at * 100}%`}></i>{/if}
      </div>
    </div>
  {/each}
  <div class="time" aria-hidden="true">
    {#each MINUTES as minute (minute)}<span>{minute ? `${minute} min` : "now"}</span>{/each}
  </div>
</div>

<style>
  .plots { display: grid; grid-auto-rows: minmax(0, 1fr); grid-template-rows: none; gap: 12px; min-height: 0; height: 100%; --words: 8em; --ends: 4.8em; font-size: var(--fs-sm); }

  .row { display: grid; grid-template-columns: var(--words) var(--ends) minmax(0, 1fr); gap: 0 12px; min-height: 0; }

  .words { display: grid; align-content: center; min-width: 0; text-align: start; }

  .words span { color: var(--text-2); font-size: var(--fs-md); }

  .words strong { font-size: var(--fs-2xl); line-height: 1.1; white-space: nowrap; }

  .words small { color: var(--text-2); font-size: var(--fs-sm); white-space: nowrap; }

  .ends { display: flex; flex-direction: column; justify-content: space-between; color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; line-height: 1; text-align: end; white-space: nowrap; }

  /* Hairlines at the ends of the scale, in the middle of it, and at every minute. */
  .plot { position: relative; min-width: 0; min-height: 0; border-block: 1px solid var(--line); background: linear-gradient(var(--line), var(--line)) 0 50% / 100% 1px no-repeat, repeating-linear-gradient(90deg, transparent 0 calc(20% - 1px), var(--line) calc(20% - 1px) 20%); }

  .plot i { position: absolute; inset-block: 0; width: 2px; margin-left: -1px; background: var(--text-1); }

  .time { container: time / inline-size; display: flex; align-self: start; justify-content: space-between; grid-row: auto; height: 1.2em; margin-left: calc(var(--words) + var(--ends) + 24px); color: var(--text-3); font-size: var(--fs-xs); line-height: 1.2; }

  .time span { width: 0; white-space: nowrap; }

  .time span:last-child { direction: rtl; }

  .plots { grid-template-rows: repeat(var(--count, 1), minmax(0, 1fr)) auto; }

  @container time (width < 26em) {
    .time span:not(:first-child, :last-child) { display: none; }
  }
</style>
