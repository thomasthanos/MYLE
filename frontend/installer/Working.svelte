<script module lang="ts">
  export interface Step {
    label: string;
    state: "done" | "active" | "pending";
  }
</script>

<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ProgressBar from "../lib/components/ProgressBar.svelte";

  let {
    title,
    percent,
    action,
    detail,
    steps,
  }: { title: string; percent: number; action: string; detail: string; steps: Step[] } = $props();

  const shown = $derived(Math.floor(Math.min(100, Math.max(0, percent))));
</script>

<section class="working">
  <div class="head">
    <h2>{title}</h2>
    <span class="pct" aria-live="polite">{shown}<small>%</small></span>
  </div>

  <ProgressBar value={percent / 100} label={title} />

  <div class="now">
    <span class="action">{action}</span>
    <span class="detail" title={detail}>{detail || " "}</span>
  </div>

  <ol class="steps">
    {#each steps as step (step.label)}
      <li class={step.state}>
        <span class="mark" aria-hidden="true">
          {#if step.state === "done"}
            <Check size={13} strokeWidth={2.6} />
          {:else if step.state === "active"}
            <LoaderCircle size={18} class="spin" />
          {/if}
        </span>
        {step.label}
      </li>
    {/each}
  </ol>
</section>

<style>
  .working { display: flex; flex-direction: column; height: 100%; }

  .head { display: flex; align-items: baseline; justify-content: space-between; margin-bottom: 12px; }

  h2 { font-size: var(--fs-2xl); }

  .pct { font-size: var(--fs-3xl); font-weight: 700; font-variant-numeric: tabular-nums; }

  .pct small { margin-left: 1px; font-size: var(--fs-xl); }

  .now { display: grid; gap: 2px; min-width: 0; margin-top: 12px; }

  .action { color: var(--text-2); font-size: var(--fs-md); }

  .detail { overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .steps { display: grid; gap: 10px; margin: auto 0 0; padding: 16px 18px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: flex; align-items: center; gap: 12px; color: var(--text-3); font-size: var(--fs-md); transition: color var(--dur-med); }

  li.active { color: var(--text-1); font-weight: 700; }

  li.done { color: var(--text-2); }

  .mark { display: grid; flex: none; place-items: center; width: 20px; height: 20px; border-radius: 50%; }

  li:not(.done, .active) .mark { box-shadow: inset 0 0 0 1.5px var(--btn-border); }

  .done .mark { background: color-mix(in srgb, var(--ok) 18%, transparent); color: var(--ok); }
</style>
