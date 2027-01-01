<script lang="ts">
  /* Every reading there is, device by device. The only view that scrolls. */
  import type { Device } from "./api";
  import type { Approval } from "./approval.svelte";
  import { panels, type Units } from "./readings";

  let { devices, units, approval }: { devices: Device[]; units: Units; approval: Approval } = $props();
</script>

<section data-scrolls aria-label="Sensors">
  {#if approval.why === "needsApproval"}
    <article class="glass ask">
      <p role="status">{approval.asking ? "Windows is asking on your main screen. The question may be waiting in the taskbar." : approval.problem || "Windows tells only an administrator how hot the processor is and how fast the fans turn. One approval turns them on."}</p>
      <button class="btn primary" disabled={approval.asking} onclick={approval.approve}>{approval.asking ? "Waiting for you…" : "Turn on all temperatures"}</button>
    </article>
  {/if}
  {#each panels(devices, units) as { id, title, detail, rows, cores } (id)}
    <article class="glass">
      <h2>{title} <small>{detail}</small></h2>
      <dl>
        {#each rows as { label, text, word, old }, index (index)}
          <div class:old>
            <dt>{label}</dt>
            <dd>{text} {#if word}<span class={word.toLowerCase()}>{word}</span>{/if}</dd>
          </div>
        {/each}
      </dl>
      {#if cores.length}
        <div class="cores" role="img" aria-label="The load of each core">
          {#each cores as load, index (index)}<i style:transform={`scaleY(${Math.max(load, 2) / 100})`}></i>{/each}
        </div>
      {/if}
    </article>
  {/each}
</section>

<style>
  section { display: grid; height: 100%; grid-template-columns: repeat(auto-fill, minmax(min(100%, 23em), 1fr)); font-size: var(--fs-md); align-content: start; gap: var(--gap); min-height: 0; overflow-y: auto; }

  article { min-width: 0; padding: 14px 18px; }

  .ask { display: flex; grid-column: 1 / -1; flex-wrap: wrap; align-items: center; gap: 10px 18px; }

  .ask p { flex: 1 1 16em; color: var(--text-2); font-size: var(--fs-md); line-height: 1.35; }

  .ask .btn { flex: none; font-size: var(--fs-md); }

  h2 { overflow: hidden; font-size: var(--fs-lg); text-overflow: ellipsis; white-space: nowrap; }

  small { color: var(--text-2); font-size: var(--fs-sm); font-weight: 400; }

  dl { display: grid; gap: 4px; margin: 8px 0 0; }

  dl div { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }

  dt { min-width: 0; overflow: hidden; color: var(--text-2); font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  dd { flex: none; margin: 0; font-size: var(--fs-lg); font-variant-numeric: tabular-nums; font-weight: 700; }

  dd span { color: var(--text-2); font-size: var(--fs-md); font-weight: 400; }

  .warm { color: var(--warn); }

  .hot { color: var(--danger); }

  .old { opacity: 0.55; }

  .cores { display: flex; gap: 4px; height: 44px; margin-top: 12px; }

  .cores i { flex: 1; border-radius: 3px; background: var(--accent); transform-origin: bottom; }
</style>
