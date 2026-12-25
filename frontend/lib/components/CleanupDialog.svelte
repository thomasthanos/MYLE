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
  const DETAIL_LABELS: Record<CleanupDetail["status"], string> = {
    cleaned: "Removed", alreadyGone: "Was gone already", kept: "Kept", failed: "Not removed",
    scheduled: "After a restart", waiting: "Waits for its files",
  };
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import BrushCleaning from "@lucide/svelte/icons/brush-cleaning";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Check from "@lucide/svelte/icons/check";
  import Radar from "@lucide/svelte/icons/radar";
  import Banner from "./Banner.svelte";
  import Dialog from "./Dialog.svelte";
  import Disclosure from "./Disclosure.svelte";
  import Facts from "./Facts.svelte";
  import ProgressBar from "./ProgressBar.svelte";

  let { run, onClose, actions: more, returnFocus }: {
    run: CleanupRun;
    onClose: () => void;
    actions?: Snippet;
    /** Where the keyboard goes when the pop-up closes, if what opened it is gone. */
    returnFocus?: () => HTMLElement | null | undefined;
  } = $props();
  const finished = $derived(run.phase === "finished");
  const needsAttention = $derived(!!run.issues?.length || !!run.counts?.some((count) => count.tone === "warning" && count.value));
  const Icon = $derived(finished ? (needsAttention ? CircleAlert : Check) : run.phase === "scanning" ? Radar : BrushCleaning);
  const details = $derived(run.details ?? []);
  let doneButton = $state<HTMLButtonElement>();

  $effect(() => {
    if (!finished) return;
    const frame = requestAnimationFrame(() => doneButton?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  // The window returns focus to what opened it while that is still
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

<Dialog title={run.title} icon={Icon} width={500} busy={!finished} onclose={onClose}>
  <p role="status" {@attach restoreFocus}>{run.message}</p>
  {#if !finished}
    <ProgressBar value={run.progress ?? null} label={run.phase === "scanning" ? "Looking" : "Cleaning"} />
  {:else}
    {#if run.counts?.length}
      <Facts label="What happened" facts={run.counts.map(({ label, value, tone }) => ({ label, value: value.toLocaleString("en-US"), tone: value && tone ? (tone === "success" ? "good" : "warn") : undefined }))} />
    {/if}
    {#if run.issues?.length}
      <Banner tone="warn">{#each run.issues as issue}<p>{issue}</p>{/each}</Banner>
    {/if}
    {#if details.length}
      <Disclosure title="Everything it went through" note={details.length.toLocaleString("en-US")}>
        <ul>
          {#each details as detail, index (index)}
            <li>
              <span class="head"><strong>{detail.item}</strong><span class={detail.status}>{DETAIL_LABELS[detail.status]}</span></span>
              {#if detail.app}<small>{detail.app}</small>{/if}
              {#if detail.reason}<small>{detail.reason}</small>{/if}
            </li>
          {/each}
        </ul>
      </Disclosure>
    {/if}
  {/if}
  {#snippet actions()}
    {#if finished}
      {@render more?.()}
      <button class="btn primary" type="button" bind:this={doneButton} onclick={onClose}>Done</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  ul { display: grid; max-height: 15rem; margin: 0; padding: 4px 14px; overflow-y: auto; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: grid; min-width: 0; padding: 8px 0; overflow-wrap: anywhere; }

  li + li { border-top: 1px solid var(--line); }

  .head { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }

  strong { min-width: 0; font-size: var(--fs-md); }

  .head span { flex: none; color: var(--text-3); font-size: var(--fs-sm); }

  .head .cleaned { color: var(--ok); }

  .head .failed { color: var(--warn); }

  small { color: var(--text-3); font-size: var(--fs-sm); }
</style>
