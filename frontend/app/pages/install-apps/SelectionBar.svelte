<script lang="ts">
  import CircleStop from "@lucide/svelte/icons/circle-stop";
  import Download from "@lucide/svelte/icons/download";
  import CheckAllUpdates from "./CheckAllUpdates.svelte";
  import InstallQueue from "./InstallQueue.svelte";
  import { appsState } from "./state.svelte";

  const n = $derived(appsState.selected.size);
  const ready = $derived(appsState.readyToQueue.length);
  const running = $derived(appsState.activeInstall !== null);
  // On the Updates view the batch can only ever upgrade, never install.
  const updating = $derived(appsState.filter === "updates");
</script>

<div class="selection-bar">
  {#if appsState.busy}
    <div class="queue-actions">
      <InstallQueue />
      <button class="btn ghost small cancel" onclick={() => appsState.cancelAll()}>
        <CircleStop size={13} aria-hidden="true" />
        Cancel all
      </button>
    </div>
  {/if}

  <div class="summary">
    <span class="count" aria-live="polite">
      <span class="selection-dot" class:active={n > 0} aria-hidden="true"></span>
      Selected <strong>{n}</strong>
    </span>
    {#if updating && appsState.selectableVisible.length > 0 && !appsState.allVisibleChecked}
      <CheckAllUpdates />
    {/if}
    {#if n}
      <button
        class="btn ghost small clear"
        disabled={running}
        title={running ? "Wait for the queue to finish before clearing the selection" : undefined}
        onclick={() => appsState.uncheckAll()}
      >
        Uncheck all
      </button>
    {/if}
  </div>

  {#if ready || !appsState.busy}
    <button class="btn small primary install" disabled={!ready || appsState.externallyLocked} onclick={() => appsState.installSelected()}>
      <Download size={15} />
      {updating ? "Update" : "Install"} ({ready})
    </button>
  {/if}
</div>

<style>
  /* Give short lists the full scrollport height, while long lists can still grow. */
  :global(.page):has(> .selection-bar) {
    display: flex;
    flex-direction: column;
    min-block-size: 100%;
  }

  .selection-bar {
    position: sticky;
    inset-block-end: 0;
    z-index: 20;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 5px 8px;
    width: fit-content;
    max-width: 100%;
    margin: auto auto 0;
    padding: 5px 6px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-md);
    background: var(--bar-fill);
    box-shadow: var(--panel-edge), 0 10px 24px -10px rgb(0 0 0 / 0.6);
  }
  .queue-actions, .summary {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 0;
  }
  .queue-actions { max-width: 100%; }
  .summary {
    padding: 2px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--text-1) 4%, var(--bar-fill));
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 26px;
    padding-inline: 7px;
    color: var(--text-2);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .selection-dot { width: 6px; height: 6px; flex: none; border-radius: 50%; background: var(--idle); transition: background var(--dur-med); }
  .selection-dot.active { background: var(--accent); }
  .count strong { color: var(--text-1); }
  .clear { padding-inline: 7px; color: var(--text-2); }
  .btn.cancel {
    padding-inline: 7px;
    border-color: color-mix(in srgb, var(--danger) 24%, transparent);
    background: color-mix(in srgb, var(--danger) 10%, transparent);
    color: color-mix(in srgb, var(--danger) 65%, var(--text-1));
  }
  .btn.cancel:hover {
    border-color: color-mix(in srgb, var(--danger) 40%, transparent);
    background: color-mix(in srgb, var(--danger) 17%, transparent);
  }
  .install { min-width: 94px; }
  .btn.primary.install:disabled {
    border-color: var(--glass-border);
    background: color-mix(in srgb, var(--text-1) 5%, var(--bar-fill));
    box-shadow: none;
    color: var(--text-3);
    opacity: 1;
  }
</style>
