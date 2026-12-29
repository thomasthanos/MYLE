<script lang="ts">
  /* The four steps of making a video Greek: what is done, what runs and what comes. */
  import Captions from "@lucide/svelte/icons/captions";
  import Check from "@lucide/svelte/icons/check";
  import Film from "@lucide/svelte/icons/film";
  import Image from "@lucide/svelte/icons/image";
  import Languages from "@lucide/svelte/icons/languages";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import type { Step } from "./model";

  let { steps }: { steps: Step[] } = $props();
  const ICONS = [Captions, Image, Languages, Film];
  const STATES = { done: "Done", running: "Running", next: "Comes next", off: "Not needed" };
</script>

<ol class="steps" aria-label="The four steps">
  {#each steps as step, at (step.name)}
    {@const Icon = ICONS[at]}
    <li class={step.state} aria-current={step.state === "running" ? "step" : undefined}>
      <span class="mark" aria-hidden="true">{#if step.state === "done"}<Check size={15} strokeWidth={2.6} />{:else}<Icon size={15} strokeWidth={2} />{/if}</span>
      <span class="words">
        <strong>{step.name}<span class="sr-only">: {STATES[step.state]}</span></strong>
        <small title={step.note}>{step.note}</small>
      </span>
      {#if step.state === "running"}<span class="bar"><ProgressBar value={step.value} label={step.name} thin /></span>{/if}
    </li>
  {/each}
</ol>

<style>
  .steps { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; margin: 0; padding: 0; list-style: none; }

  li { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; align-content: start; gap: 8px 10px; min-width: 0; min-height: 58px; padding: 10px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); transition: background var(--dur-med); }

  li.running { background: var(--selected); }

  .mark { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: var(--hover); color: var(--text-3); }

  .done .mark { background: color-mix(in srgb, var(--ok) 18%, transparent); color: var(--ok); }

  .running .mark { background: var(--btn-primary); color: var(--btn-primary-text); }

  .off { opacity: 0.62; }

  .words { display: grid; min-width: 0; line-height: 1.3; }

  strong { font-size: var(--fs-md); }

  small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; text-overflow: ellipsis; white-space: nowrap; }

  .running small { color: var(--text-2); }

  .bar { grid-column: 1 / -1; }

  @container (max-width: 640px) {
    .steps { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
</style>
