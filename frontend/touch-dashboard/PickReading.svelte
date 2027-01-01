<script lang="ts">
  /* Every reading there is, to pick one of them. They go on meanwhile, so that it is easy to see which one is which. */
  import type { Device } from "./api";
  import { panels, type Units } from "./readings";
  import { sameSensor, type Sensor } from "./widgets";

  let { devices, units, picked, onpick, onclose }: { devices: Device[]; units: Units; picked?: Sensor; onpick: (sensor: Sensor) => void; onclose: () => void } = $props();

  const groups = $derived(panels(devices, units).map((panel) => ({ ...panel, rows: panel.rows.filter(({ sensor }) => sensor) })).filter(({ rows }) => rows.length));
</script>

<section class="glass" data-over aria-label="Pick a reading">
  <header><h2>What does it show?</h2><button class="btn" onclick={onclose}>Back</button></header>
  <div class="groups" data-scrolls>
    {#each groups as { id, title, detail, rows } (id)}
      <h3>{title} <small>{detail}</small></h3>
      <div class="rows">
        {#each rows as { label, text, sensor }, index (index)}
          <button class="btn" class:primary={picked && sameSensor(picked, sensor!)} onclick={() => onpick(sensor!)}><span>{label}</span> <b>{text}</b></button>
        {/each}
      </div>
    {/each}
  </div>
</section>

<style>
  /* Its shadow hides what would look out at its corners. */
  section { position: absolute; inset: 0; z-index: 3; display: grid; grid-template-rows: auto minmax(0, 1fr); gap: 10px; padding: 12px 16px; box-shadow: 0 0 0 var(--gap) var(--bg-0); }

  header { display: flex; align-items: center; justify-content: space-between; gap: var(--gap); }

  h2 { font-size: var(--fs-xl); }

  .groups { min-height: 0; overflow-y: auto; overscroll-behavior: contain; }

  h3 { margin: 10px 0 6px; font-size: var(--fs-md); }

  h3:first-child { margin-top: 0; }

  small { color: var(--text-2); font-size: var(--fs-sm); font-weight: 400; }

  .rows { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 15em), 1fr)); gap: 10px; font-size: var(--fs-md); }

  .rows .btn { justify-content: space-between; gap: 12px; min-width: 0; font-size: var(--fs-md); }

  .rows span { overflow: hidden; font-weight: 400; text-overflow: ellipsis; }

  .rows b { flex: none; font-variant-numeric: tabular-nums; }
</style>
