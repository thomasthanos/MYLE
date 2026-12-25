<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { slide } from "svelte/transition";
  import Archive from "@lucide/svelte/icons/archive";
  import Plus from "@lucide/svelte/icons/plus";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import SearchX from "@lucide/svelte/icons/search-x";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Facts, { type Fact } from "../../../lib/components/Facts.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import CustomGameModal from "./CustomGameModal.svelte";
  import GameSaveRow from "./GameSaveRow.svelte";
  import GameSavesToolbar from "./GameSavesToolbar.svelte";
  import SettingsPanel from "./SettingsPanel.svelte";
  import SetupGuide from "./SetupGuide.svelte";
  import { readFlag, writeFlag } from "../../../lib/storage";
  import SnapshotPicker from "./SnapshotPicker.svelte";
  import type { GameFailure, GameSavesTab } from "./api";
  import { formatBytes, formatDate } from "../../../lib/format";
  import { gameSavesState as state } from "./state.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  onMount(() => {
    void state.init();
  });
  const SETUP_SEEN = "myle.gameSaves.setupSeen";
  const CLOUD_REFRESH_MS = 5_000;
  let checkedSetup = false;
  $effect(() => {
    if (checkedSetup || state.loading || !state.scanResult || !state.page.engineAvailable) return;
    checkedSetup = true;
    if (!readFlag(SETUP_SEEN, false) && !state.page.settings.backupFolderChosen &&
        state.page.settings.schedule === "off" && state.backupGames === 0 && !state.scanResult.backupUnreachable) {
      state.setupOpen = true;
    }
  });
  $effect(() => {
    if ((!state.setupOpen && !state.settingsOpen) || !isTauri()) return;
    const refresh = () => {
      if (document.visibilityState === "visible") void state.refreshCloudFolders().catch(() => {});
    };
    refresh();
    const timer = setInterval(refresh, CLOUD_REFRESH_MS);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  });
  function finishSetup() {
    state.setupOpen = false;
    writeFlag(SETUP_SEEN, true);
  }
  /** Games that failed for the same reason share it: said once, not per game. */
  function byReason(items: GameFailure[]) {
    const groups = new Map<string, GameFailure[]>();
    for (const item of items) {
      const group = groups.get(item.reason);
      if (group) group.push(item);
      else groups.set(item.reason, [item]);
    }
    return [...groups].map(([reason, games]) => ({ reason, games }));
  }
  // Each new scan result may list games whose covers are not known yet.
  $effect(() => {
    if (state.scanResult) void state.loadCovers();
  });
  const tabs = $derived([
    { id: "pc" as GameSavesTab, label: "On this PC", icon: HardDrive, count: state.localGames },
    { id: "backup" as GameSavesTab, label: "Your backups", icon: Archive, count: state.backupGames },
  ]);
  const settings = $derived(state.page.settings);
  const facts = $derived.by((): Fact[] => {
    const offline = !!state.scanResult?.backupUnreachable;
    return [
      { label: "On this PC", value: `${state.localGames} ${state.localGames === 1 ? "game" : "games"}, ${formatBytes(state.totalBytes)}`, title: `Found with a database of ${state.databaseGames.toLocaleString("en-US")} games${state.page.engineVersion ? ` (engine ${state.page.engineVersion})` : ""}` },
      { label: "Need a backup", value: String(state.pendingGames.length), tone: state.pendingGames.length ? "warn" : "good" },
      offline ? { label: "Backed up", value: "Out of reach", tone: "bad" } : { label: "Backed up", value: String(state.protectedGames), tone: state.protectedGames ? "good" : "off" },
      { label: "Automatic backup", value: { off: "Off", daily: "Every day", weekly: "Every week" }[settings.schedule], tone: settings.schedule === "off" ? "off" : "good" },
      { label: "Backup folder", value: settings.backupFolder ?? "Not chosen yet", title: settings.backupFolder ?? undefined, mono: true },
    ];
  });
</script>
<div class="page-root" inert={state.customDialogOpen || state.restoreDialogOpen}>
  <PageHeader title="Game Saves" subtitle="Back up your progress and restore it when you need.">
    <button class="btn" aria-expanded={state.settingsOpen} aria-controls="game-saves-settings" onclick={() => state.toggleSettings()}>
      <Settings2 size={15} /> {state.settingsOpen ? "Close settings" : "Backup settings"}
    </button>
  </PageHeader>
  {#if state.scanResult && state.page.engineAvailable}
    <Facts {facts} label="Backup overview" />
  {/if}
  {#if state.setupOpen}
    <SetupGuide onfinish={finishSetup} />
  {/if}
  {#if state.settingsOpen}
    <div transition:slide={{ duration: 190 }}><SettingsPanel onguide={() => (state.setupOpen = true)} /></div>
  {/if}
  <div class="messages">
    {#if !state.page.engineAvailable && !state.loading}
      <Banner tone="warn" title="The backup engine is missing">Install MYLE again to put it back, then open this page.</Banner>
    {/if}
    {#if state.scanResult?.backupUnreachable && !state.error}
      <Banner tone="warn" title="Your backups are out of reach">
        <code class="selectable">{state.scanResult.backupUnreachable}</code> is on a drive that is not connected. If it is in Google
        Drive, OneDrive or another cloud app, start that app. The saves on this PC are shown; their backups show again once the folder is back.
        {#snippet actions()}<button class="btn small" disabled={state.locked} onclick={() => state.refresh()}>Try again</button>{/snippet}
      </Banner>
    {/if}
    {#if state.error}
      <Banner tone="bad">
        {state.error}
        {#snippet actions()}<button class="btn small" disabled={state.locked} onclick={() => state.scanResult ? state.refresh() : state.scan(false)}>Try again</button>{/snippet}
      </Banner>
    {/if}
    {#if state.failures}
      {@const failures = state.failures}
      <Banner tone="warn" title="{failures.items.length} {failures.items.length === 1 ? "game" : "games"} could not be {failures.kind === "backup" ? "backed up" : "restored"}" ondismiss={() => state.dismissFailures()}>
        <div class="failure-groups">
          {#each byReason(failures.items) as group (group.reason)}
            <section>
              <p class="selectable">{group.reason}</p>
              <ul>
                {#each group.games as failure (failure.game)}
                  <li>
                    <b>{failure.game}</b>
                    {#if failure.file}<span class="selectable file">{failure.file}</span>{/if}
                  </li>
                {/each}
              </ul>
            </section>
          {/each}
        </div>
      </Banner>
    {/if}
    {#if state.page.undoRestore}
      {@const undo = state.page.undoRestore}
      <Banner tone="good" title="Your saves from before the last restore are kept">
        {undo.games.length} {undo.games.length === 1 ? "game" : "games"}, copied {formatDate(undo.createdAt)}. They stay until {formatDate(undo.expiresAt)}.
        {#snippet actions()}<button class="btn small" disabled={state.locked} onclick={() => state.undoLastRestore()}><Undo2 size={14} /> Undo the restore</button>{/snippet}
      </Banner>
    {/if}
  </div>
  <div class="tabs-row">
    <Tabs {tabs} value={state.tab} label="Game save location" group="game-saves" disabled={state.selectionLocked} onchange={(tab) => state.setTab(tab)} />
    <p>{state.tab === "pc" ? "Saves found on this computer." : "Everything in your backup folder, also of games that are not installed any more."}</p>
  </div>
  {#if state.loading && !state.scanResult}
    <Skeleton shape="list" count={6} label="Loading Game Saves" />
  {:else if state.page.engineAvailable}
    <div
      id="game-saves-{state.tab}-panel"
      role="tabpanel"
      aria-labelledby="game-saves-{state.tab}-tab"
      tabindex="0"
    >
      <GameSavesToolbar />
      <div
        class="game-list"
        class:locked={state.listLocked}
        class:quietly={state.operation?.background && !state.discovering}
        inert={state.listLocked}
        aria-busy={state.listLocked}
      >
        {#each state.visibleGames as game (game.id)}
          <div class="game-row"><GameSaveRow {game} tab={state.tab} /></div>
        {:else}
          <div class="empty surface">
            {#if state.query || state.filter !== "all"}
              <EmptyState icon={SearchX} title="No games match these filters">
                {#snippet actions()}<button class="btn" onclick={() => { state.setQuery(""); state.setFilter("all"); }}>Show all games</button>{/snippet}
              </EmptyState>
            {:else if state.tab === "pc"}
              <EmptyState icon={Gamepad2} title="No saves found yet">
                Games installed in an unusual place are found once their folder is added in Backup settings.
                {#snippet actions()}
                  <button class="btn primary" disabled={state.locked} onclick={() => state.scan()}><RefreshCw size={14} /> Look for games</button>
                  <button class="btn" disabled={state.locked} onclick={() => state.openCustomDialog()}><Plus size={14} /> Add a game</button>
                {/snippet}
              </EmptyState>
            {:else}
              <EmptyState icon={Archive} title="There are no backups yet">
                Choose games on the first tab and make the first one.
                {#snippet actions()}<button class="btn primary" disabled={state.locked} onclick={() => state.setTab("pc")}><Gamepad2 size={14} /> Choose games</button>{/snippet}
              </EmptyState>
            {/if}
          </div>
        {/each}
      </div>
    </div>
  {/if}
</div>
{#if state.customDialogOpen}<CustomGameModal />{/if}
{#if state.restoreDialogOpen}<SnapshotPicker />{/if}
<style>
  .page-root { container-type: inline-size; }

  .messages { display: grid; gap: 10px; margin-bottom: 14px; }

  .messages:not(:has(*)) { display: none; }

  code { color: var(--text-1); font-family: var(--font-mono); font-size: var(--fs-sm); word-break: break-all; }

  .failure-groups { display: grid; gap: 10px; max-height: 184px; margin-top: 4px; overflow: auto; }

  .failure-groups section { display: grid; gap: 4px; }

  ul { display: grid; gap: 2px; margin: 0; padding: 0 0 0 10px; border-left: 2px solid var(--line); list-style: none; }

  li { display: flex; gap: 8px; min-width: 0; font-size: var(--fs-sm); }

  li b { flex: none; color: var(--text-1); }

  .file { overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .tabs-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; margin-bottom: 12px; }

  .tabs-row p { color: var(--text-3); font-size: var(--fs-sm); }

  [role="tabpanel"]:focus { outline: none; }

  .game-list { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 700px), 1fr)); gap: 6px 10px; transition: opacity var(--dur-med) var(--ease-out); }

  .game-list.locked { opacity: 0.55; cursor: progress; }

  /* The app's own check: a couple of seconds, barely seen. */
  .game-list.locked.quietly { opacity: 0.85; }

  .game-row { container: game-save-row / inline-size; content-visibility: auto; contain-intrinsic-size: auto 60px; }

  .game-row:focus-within { content-visibility: visible; }

  .empty { grid-column: 1 / -1; }
</style>
