<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import DatabaseZap from "@lucide/svelte/icons/database-zap";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import ScanSearch from "@lucide/svelte/icons/scan-search";
  import X from "@lucide/svelte/icons/x";
  import Popover from "../../../lib/components/Popover.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import type { OperationStage } from "./api";
  import { formatBytes, formatDuration } from "../../../lib/format";
  import { gameSavesState as gameSaves, type GameSavesFilter } from "./state.svelte";

  const filterOptions: { value: GameSavesFilter; label: string }[] = [
    { value: "all", label: "All games" },
    { value: "notBackedUp", label: "First backup needed" },
    { value: "changed", label: "New progress" },
    { value: "backedUp", label: "Backed up" },
    { value: "problems", label: "Needs attention" },
  ];
  const shownFilters = $derived(
    filterOptions
      .filter((option) => option.value === "all" || option.value === gameSaves.filter || gameSaves.statusCounts[option.value] > 0)
      .map((option) => ({
        ...option,
        label: `${option.label} (${gameSaves.statusCounts[option.value]})`,
      })),
  );
  const onPc = $derived(gameSaves.tab === "pc");
  const scheduledCount = $derived(gameSaves.scheduledPendingGames.length);
  const selectableCount = $derived(gameSaves.selectableGames.length);
  const selectedCount = $derived(gameSaves.selectedGames.length);
  /** A restore or undo is writing saves: Cancel stops only between games. */
  const writingSaves = $derived(
    gameSaves.operation?.kind === "restore" &&
      (gameSaves.operation.stage === "creatingSafetyBackup" || gameSaves.operation.stage === "restoring"),
  );
  const stageLabels: Record<OperationStage, string> = {
    preparing: "Preparing…",
    scanning: "Scanning save locations…",
    updatingDatabase: "Updating the game database…",
    creatingSafetyBackup: "Creating a safety backup…",
    backingUp: "Backing up saves…",
    waitingForOneDrive: "Starting OneDrive to download online-only saves…",
    restoring: "Restoring saves…",
    finishing: "Finishing…",
  };
  const progress = $derived(
    gameSaves.operation?.total
      ? gameSaves.operation.done / gameSaves.operation.total
      : null,
  );

  /** After this long the engine is still at it: say why that can happen. */
  const SLOW_AFTER_S = 20;

  // The engine reports nothing while it scans or copies, so show that time passes: seconds so far, and a hint once it gets slow.
  let now = $state(0);
  $effect(() => {
    const operation = gameSaves.operation;
    if (!operation) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  const elapsed = $derived(Math.max(0, Math.round((now - (gameSaves.operation?.startedAt ?? now)) / 1000)));
</script>

<div class="toolbar surface">
  <div class="main-row">
    <SearchField main label="Search games" bind:value={() => gameSaves.query, (query) => gameSaves.setQuery(query)} />

    <div class="filter">
      <Select
        value={gameSaves.filter}
        options={shownFilters}
        ariaLabel="Filter games by backup status"
        fullWidth
        onchange={(value) => gameSaves.setFilter(value)}
      />
    </div>
    <Popover align="end">
      {#snippet trigger({ toggle, open })}
        <button class="btn" aria-label="More Game Saves actions" aria-expanded={open} disabled={gameSaves.locked && !gameSaves.discovering} onclick={toggle}><Ellipsis size={16} /> More</button>
      {/snippet}
      {#snippet children({ close })}
        <div class="menu more-menu">
          {#if gameSaves.discovering}
            <button class="menu-item" onclick={() => { close(); void gameSaves.stopDiscovery(); }}><X size={15} /> Stop looking for new games</button>
          {:else}
            <button class="menu-item" disabled={gameSaves.locked} onclick={() => { close(); void (gameSaves.scanResult ? gameSaves.refresh() : gameSaves.scan()); }}><RefreshCw size={15} /> Refresh the list</button>
          {/if}
          <button class="menu-item" disabled={gameSaves.locked} onclick={() => { close(); void gameSaves.scan(); }}><ScanSearch size={15} /> Look for new games</button>
          <button class="menu-item" disabled={gameSaves.locked} onclick={() => { close(); void gameSaves.updateDatabase(); }}><DatabaseZap size={15} /> Update the game database</button>
          {#if onPc && scheduledCount}
            <div class="menu-section" role="group" aria-label="Backup options">
              {#if gameSaves.newGames.length && gameSaves.changedGames.length}
                <button class="menu-item" disabled={gameSaves.locked} onclick={() => { close(); void gameSaves.backupPending("new"); }}><Archive size={15} /> Only first backups <span class="hint">{gameSaves.newGames.length}</span></button>
                <button class="menu-item" disabled={gameSaves.locked} onclick={() => { close(); void gameSaves.backupPending("changed"); }}><Archive size={15} /> Only new progress <span class="hint">{gameSaves.changedGames.length}</span></button>
              {/if}
              <button class="menu-item" disabled={gameSaves.selectionLocked} onclick={() => { close(); gameSaves.selectPending(); }}><ListChecks size={15} /> Select what the schedule would back up</button>
            </div>
          {/if}
          <div class="menu-section">
            <label class="menu-item">
              Covers from Steam
              <input type="checkbox" class="switch hint" role="switch" checked={gameSaves.steamCovers} onchange={(event) => gameSaves.setSteamCovers(event.currentTarget.checked)} />
            </label>
            <p>Covers that are not on this PC come from Steam, which then sees which games you have.</p>
          </div>
        </div>
      {/snippet}
    </Popover>
  </div>

  {#if selectableCount || selectedCount || (onPc && scheduledCount) || gameSaves.discovering || gameSaves.operation?.background}
    <div class="action-row">
      {#if selectableCount}
        <label class="select-all" title={gameSaves.allVisibleSelected ? "Untick every game in the list" : "Tick every game in the list, to back up or restore them together"}>
          <input
            type="checkbox"
            class="check"
            checked={gameSaves.allVisibleSelected}
            {@attach (box) => { box.indeterminate = gameSaves.someVisibleSelected; }}
            disabled={gameSaves.selectionLocked}
            onchange={(event) => {
              event.currentTarget.checked = gameSaves.allVisibleSelected;
              gameSaves.toggleAllVisible();
            }}
          />
          <span>
            {#if selectedCount}
              <strong>{selectedCount} selected</strong>
            {:else}
              Select all {selectableCount} {selectableCount === 1 ? "game" : "games"}
            {/if}
          </span>
        </label>
      {:else if selectedCount}
        <span class="selection">{selectedCount} selected</span>
      {/if}
      {#if selectedCount}
        <span class="selection">{formatBytes(gameSaves.selectedBytes)}</span>
        <button class="btn small ghost" aria-label="Clear the selection" disabled={gameSaves.selectionLocked} onclick={() => gameSaves.clearSelection()}>Clear</button>
      {/if}
      {#if gameSaves.discovering}
        <span class="discovering" title="Looking for newly installed games. Your current list stays usable.">
          <LoaderCircle size={12} class="spin" /> Looking for new games…
        </span>
      {:else if gameSaves.operation?.background}
        <span class="discovering"><LoaderCircle size={12} class="spin" /> Checking for changed saves…</span>
      {/if}
      {#if onPc && selectedCount}
        <button class="btn primary action" disabled={gameSaves.locked} onclick={() => gameSaves.backupSelected()}>
          <Archive size={15} /> Back up {selectedCount} {selectedCount === 1 ? "game" : "games"}
        </button>
      {:else if onPc && scheduledCount}
        <button class="btn primary action" disabled={gameSaves.locked} title="Back up new or changed saves for games marked Scheduled" onclick={() => gameSaves.backupPending("both")}>
          <Archive size={15} /> Back up what's new ({scheduledCount})
        </button>
      {:else if selectedCount}
        <button class="btn primary action" disabled={gameSaves.locked} onclick={() => gameSaves.openRestorePicker()}>
          <RotateCcw size={15} /> Restore {selectedCount} {selectedCount === 1 ? "game" : "games"}…
        </button>
      {:else if selectableCount}
        {#if !onPc}
          <span class="action-hint">Select games to restore</span>
        {:else if gameSaves.pendingGames.length}
          <span class="action-hint">Select games to back them up manually</span>
        {:else}
          <span class="action-hint all-done"><CircleCheck size={14} /> No new saves to back up</span>
        {/if}
      {/if}
    </div>
  {/if}

  {#if gameSaves.operation && !gameSaves.operation.background}
    <div class="operation" aria-live="polite">
      <LoaderCircle size={14} class="spin" />
      <span class="operation-text">
        <strong>{stageLabels[gameSaves.operation.stage]}</strong>
        {#if gameSaves.operation.current}<small>{gameSaves.operation.current}</small>{/if}
        {#if gameSaves.operation.note}<small>{gameSaves.operation.note}</small>{/if}
        {#if elapsed >= SLOW_AFTER_S && !gameSaves.operation.total}
          <small class="slow">
            Still working. Many games, or saves in OneDrive that are online-only (they download first), make this take
            longer.
          </small>
        {/if}
      </span>
      {#if gameSaves.operation.total}
        <span class="numbers">{gameSaves.operation.done}/{gameSaves.operation.total}</span>
      {/if}
      {#if elapsed >= 2}
        <span class="numbers">{formatDuration(elapsed)}</span>
      {/if}
      <!-- While saves are written, a game is never cut off half-way: Cancel
           then stops before the next game. The scheduled backup is a process
           of its own, and goes on until it is done. -->
      {#if gameSaves.operation.kind !== "scheduledBackup"}
        <button
          class="btn small"
          disabled={gameSaves.cancelling}
          title={writingSaves ? "Saves are never cut off half-written: the game being restored finishes first." : undefined}
          onclick={() => gameSaves.cancel()}
        >
          {gameSaves.cancelling ? (writingSaves ? "Stopping after this game…" : "Cancelling…") : writingSaves ? "Stop after this game" : "Cancel"}
        </button>
      {/if}
      <div class="progress"><ProgressBar thin value={progress} label={stageLabels[gameSaves.operation.stage]} /></div>
    </div>
  {/if}
</div>

<style>
  .toolbar { position: sticky; top: -18px; z-index: 18; display: grid; gap: 10px; margin-bottom: 10px; padding: 12px; background: var(--bar-fill); }

  .main-row,
  .action-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .action-row { min-height: var(--btn-h); }

  .filter { flex: 0 1 190px; min-width: 155px; }

  .more-menu { width: 290px; max-height: min(60vh, 420px); overflow-y: auto; }

  .menu-section { margin-top: 5px; padding-top: 5px; border-top: 1px solid var(--line); }

  .more-menu p { margin: 0 10px 8px; color: var(--text-3); font-size: var(--fs-xs); line-height: 1.45; }

  .select-all { display: inline-flex; align-items: center; gap: 10px; padding: 4px 8px 4px 4px; color: var(--text-2); font-size: var(--fs-md); }

  .select-all:has(input:disabled) { opacity: 0.55; }

  .select-all strong { color: var(--text-1); }

  .selection { color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .action,
  .action-hint { margin-left: auto; }

  .action-hint,
  .discovering { display: inline-flex; align-items: center; gap: 6px; color: var(--text-3); font-size: var(--fs-sm); }

  .all-done { color: var(--ok); }

  .operation { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; min-width: 0; padding-top: 10px; border-top: 1px solid var(--line); }

  .operation-text { display: flex; flex: 1 1 300px; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; min-width: 0; }

  .operation-text strong { font-size: var(--fs-md); }

  .operation-text small { min-width: 0; color: var(--text-3); font-size: var(--fs-sm); overflow-wrap: anywhere; }

  .operation-text .slow { color: var(--warn); }

  .numbers { color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .progress { flex: 1 0 100%; }

  @container (max-width: 720px) {
    .toolbar { position: relative; top: auto; }
  }

  @container (max-width: 420px) {
    .filter { flex-grow: 1; }
    .action { width: 100%; }
  }
</style>
