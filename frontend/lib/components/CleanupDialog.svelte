<script module lang="ts">
  export interface CleanupRun {
    title: string;
    phase: "scanning" | "cleaning" | "finished";
    message: string;
    progress?: number | null;
    counts?: { label: string; value: number; tone?: "success" | "warning" }[];
    issues?: string[];
  }
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import BrushCleaning from "@lucide/svelte/icons/brush-cleaning";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Check from "@lucide/svelte/icons/check";
  import Radar from "@lucide/svelte/icons/radar";
  import { portal } from "../portal";
  import { dialogFocus } from "../dialog-focus";
  import ProgressBar from "./ProgressBar.svelte";

  let { run, onClose, actions }: { run: CleanupRun; onClose: () => void; actions?: Snippet } = $props();
  const titleId = $props.id();
  const finished = $derived(run.phase === "finished");
  const needsAttention = $derived(!!run.issues?.length || !!run.counts?.some((count) => count.tone === "warning" && count.value));
  const Icon = $derived(finished ? (needsAttention ? CircleAlert : Check) : run.phase === "scanning" ? Radar : BrushCleaning);
  let dialog = $state<HTMLDivElement>();
  let doneButton = $state<HTMLButtonElement>();

  $effect(() => {
    const target = finished ? doneButton : dialog;
    if (!target) return;
    const frame = requestAnimationFrame(() => target.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });
</script>

<svelte:window onkeydown={(event) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  if (finished) onClose();
}} />

<div class="backdrop" role="presentation" {@attach portal} in:fade={{ duration: 140 }}>
  <div class="dialog glass glass--3" role="dialog" aria-modal="true" aria-labelledby={titleId} tabindex="-1"
    bind:this={dialog} {@attach dialogFocus} in:scale={{ start: 0.96, duration: 180, easing: cubicOut }}>
    <header>
      <span class="icon" class:success={finished && !needsAttention} class:warning={finished && needsAttention} aria-hidden="true">
        <Icon size={22} />
      </span>
      <div>
        <h2 id={titleId}>{run.title}</h2>
        <p role="status">{run.message}</p>
      </div>
    </header>
    {#if !finished}
      <ProgressBar value={run.progress ?? null} label={run.phase === "scanning" ? "Scan progress" : "Cleanup progress"} />
    {:else}
      {#if run.counts?.length}
        <dl class="counts">
          {#each run.counts as count (count.label)}
            <div class="count surface" data-tone={count.tone}>
              <dt>{count.label}</dt>
              <dd>{count.value.toLocaleString()}</dd>
            </div>
          {/each}
        </dl>
      {/if}
      {#if run.issues?.length}
        <ul class="issues" aria-label="Cleanup details">
          {#each run.issues as issue}<li>{issue}</li>{/each}
        </ul>
      {/if}
      <footer>
        {@render actions?.()}
        <button class="btn primary" type="button" bind:this={doneButton} onclick={onClose}>Done</button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 91; display: grid; place-items: center; padding: 20px; background: var(--scrim); }
  .dialog {
    display: grid;
    gap: 16px;
    width: min(460px, 100%);
    max-height: calc(var(--modal-viewport-height, 100vh) - 40px);
    padding: 20px;
    border-radius: 18px;
    overflow: auto;
  }
  header { display: flex; align-items: flex-start; gap: 12px; }
  header div { min-width: 0; overflow-wrap: anywhere; }
  h2 { margin: 0; font-size: 1.15rem; }
  p { margin: 3px 0 0; color: var(--text-2); font-size: .9rem; }
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 42px;
    height: 42px;
    border-radius: 12px;
    color: var(--accent);
    background: rgb(var(--accent-rgb) / .16);
  }
  .success { color: var(--ok); background: color-mix(in srgb, var(--ok) 13%, transparent); }
  .warning { color: var(--warn); background: color-mix(in srgb, var(--warn) 13%, transparent); }
  .counts { display: flex; flex-wrap: wrap; gap: 8px; margin: 0; }
  .count { flex: 1 1 88px; display: grid; gap: 3px; margin: 0; padding: 9px 11px; border-radius: 10px; }
  dt, .issues { color: var(--text-2); font-size: .82rem; }
  dd { grid-row: 1; margin: 0; font-variant-numeric: tabular-nums; font-size: 1.2rem; font-weight: 650; }
  [data-tone="success"] dd { color: var(--ok); }
  [data-tone="warning"] dd { color: var(--warn); }
  .issues { display: grid; gap: 6px; margin: 0; padding: 0 0 0 19px; overflow-wrap: anywhere; }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
</style>
