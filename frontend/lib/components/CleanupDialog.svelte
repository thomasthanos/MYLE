<script module lang="ts">
  /** What happened to one item, as the backend reported it. */
  export interface CleanupDetail {
    app: string | null;
    item: string;
    status: "cleaned" | "alreadyGone" | "kept" | "failed" | "scheduled" | "waiting";
    reason: string | null;
  }
  export interface CleanupRun {
    title: string;
    phase: "scanning" | "cleaning" | "finished";
    message: string;
    progress?: number | null;
    counts?: { label: string; value: number; tone?: "success" | "warning" }[];
    issues?: string[];
    /** Per-item outcomes, shown on request. */
    details?: CleanupDetail[];
  }
  export const DETAIL_LABELS: Record<CleanupDetail["status"], string> = {
    cleaned: "Cleaned", alreadyGone: "Already gone", kept: "Kept", failed: "Couldn't clean",
    scheduled: "Pending restart", waiting: "Waiting for files",
  };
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

  let { run, onClose, actions, returnFocus }: {
    run: CleanupRun;
    onClose: () => void;
    actions?: Snippet;
    /** Where the keyboard goes when the pop-up closes, if what opened it is gone. */
    returnFocus?: () => HTMLElement | null | undefined;
  } = $props();
  const titleId = $props.id();
  const finished = $derived(run.phase === "finished");
  const needsAttention = $derived(!!run.issues?.length || !!run.counts?.some((count) => count.tone === "warning" && count.value));
  const Icon = $derived(finished ? (needsAttention ? CircleAlert : Check) : run.phase === "scanning" ? Radar : BrushCleaning);
  const details = $derived(run.details ?? []);
  let dialog = $state<HTMLDivElement>();
  let doneButton = $state<HTMLButtonElement>();

  $effect(() => {
    const target = finished ? doneButton : dialog;
    if (!target) return;
    const frame = requestAnimationFrame(() => target.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  // `dialogFocus` returns focus to what opened the pop-up while it is still
  // there; a menu item that closed meanwhile falls back to `returnFocus`.
  function restoreFocus(_: HTMLElement) {
    const opener = document.activeElement;
    return () => {
      const fallback = returnFocus?.();
      requestAnimationFrame(() => {
        const current = document.activeElement;
        const lost = !current || current === document.body;
        if (!lost) return;
        if (opener instanceof HTMLElement && opener.isConnected && !opener.matches(":disabled")) opener.focus({ preventScroll: true });
        else fallback?.focus({ preventScroll: true });
      });
    };
  }
</script>

<svelte:window onkeydown={(event) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  if (finished) onClose();
}} />

<div class="backdrop" role="presentation" {@attach portal} {@attach restoreFocus} in:fade={{ duration: 140 }}>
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
        <ul class="issues" aria-label="Cleanup issues">
          {#each run.issues as issue}<li>{issue}</li>{/each}
        </ul>
      {/if}
      {#if details.length}
        <details class="details">
          <summary>Details ({details.length.toLocaleString()})</summary>
          <ul aria-label="Cleanup details">
            {#each details as detail, index (index)}
              <li data-status={detail.status}>
                <span class="detail-head">
                  <strong>{detail.item}</strong>
                  <span class="status">{DETAIL_LABELS[detail.status]}</span>
                </span>
                {#if detail.app}<span class="app">{detail.app}</span>{/if}
                {#if detail.reason}<span class="reason">{detail.reason}</span>{/if}
              </li>
            {/each}
          </ul>
        </details>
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
    width: min(500px, 100%);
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
    background: var(--tile-fill); box-shadow: var(--tile-shadow);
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
  .details summary { cursor: pointer; color: var(--text-1); font-size: .86rem; font-weight: 600; }
  .details summary:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; border-radius: 4px; }
  .details ul { display: grid; gap: 0; max-height: 15rem; overflow-y: auto; margin: 8px 0 0; padding: 0 4px 0 0; list-style: none; }
  .details li { display: grid; gap: 2px; padding: 7px 0; font-size: .8rem; min-width: 0; overflow-wrap: anywhere; }
  .details li + li { border-top: 1px solid var(--glass-border); }
  .detail-head { display: flex; justify-content: space-between; gap: 8px; align-items: baseline; }
  .detail-head strong { min-width: 0; font-weight: 600; }
  .status { flex: none; color: var(--text-2); font-size: .74rem; }
  [data-status="cleaned"] .status { color: var(--ok); }
  [data-status="failed"] .status { color: var(--warn); }
  .app, .reason { color: var(--text-2); }
  .app { font-size: .74rem; }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
</style>
