<script lang="ts">
  /* In the title bar, only while there is something to decide: a newer version that is ready, or one that is not downloaded by itself. */
  import { fly } from "svelte/transition";
  import CircleArrowUp from "@lucide/svelte/icons/circle-arrow-up";
  import { headline } from "../../lib/update-text";
  import { updater } from "../../lib/updater.svelte";
  import { whatsNew } from "../../lib/whats-new.svelte";

  const update = $derived(updater.state);
  const label = $derived.by(() => {
    if (!update.release) return "";
    if (update.waitingFor.length) return "Updates when done";
    if (update.later) return "";
    if (update.step === "ready") return "Update ready";
    if (update.step === "installed") return "Restart MYLE";
    return update.step === "available" ? "Update available" : "";
  });
</script>

{#if label}
  <button class="update" class:ready={update.step !== "available"} title={headline(update)} transition:fly={{ y: -8, duration: 220 }} onclick={() => whatsNew.showUpcoming()}>
    <CircleArrowUp size={15} strokeWidth={2.1} />
    {label}
  </button>
{/if}

<style>
  .update { display: inline-flex; align-items: center; gap: 6px; height: 28px; margin-right: 10px; padding: 0 11px 0 8px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); background: var(--btn-fill); box-shadow: var(--btn-sheen); color: var(--text-1); font-size: var(--fs-sm); font-weight: 700; white-space: nowrap; }

  .update:hover { background: var(--btn-fill-hover); }

  .ready :global(svg) { color: var(--ok); }
</style>
