<script lang="ts">
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { tick } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import Download from "@lucide/svelte/icons/download";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import CloudLogo from "../../../lib/components/CloudLogo.svelte";
  import { BACKUP_CLOUD_CLIENTS, type BackupSchedule, type DetectedFolder } from "./api";
  import { gameSavesState as gs } from "./state.svelte";

  let { onfinish }: { onfinish: () => void } = $props();
  let step = $state<1 | 2 | 3>(1);
  let heading: HTMLHeadingElement | undefined = $state();
  const installers = ["googleDrive", "mega"] as const;
  const onlyOneDrive = $derived(gs.page.cloudFolders.length > 0 && gs.page.cloudFolders.every((folder) => folder.provider === "oneDrive"));
  const needsCloudChoice = $derived(!gs.page.cloudFolders.length || onlyOneDrive);
  const pending = $derived(gs.cloudSetupProvider);
  const awaitingFolder = $derived(pending !== null && !gs.page.cloudFolders.some((folder) => folder.provider === pending));
  const stageLabels = { resolving: "Finding the installer", downloading: "Downloading", verifying: "Verifying", extracting: "Preparing", installing: "Installing" };
  const locked = $derived(gs.locked || !!gs.cloudInstall);

  async function go(next: 1 | 2 | 3) {
    step = next;
    await tick();
    heading?.focus();
  }
  async function choose(folder?: DetectedFolder) {
    const selected = folder ? await gs.useCloudFolder(folder.provider, folder) : await gs.chooseBackupFolder();
    if (selected) await go(2);
  }
  async function schedule(value: BackupSchedule) {
    const current = gs.page.settings;
    if (current.schedule !== value) await gs.setSchedule(value, current.scheduleTime, current.scheduleWeekday);
    if (gs.page.settings.schedule === value) await go(3);
  }
</script>

<section class="setup surface" aria-labelledby="game-saves-setup-title">
  <header>
    <div>
      <h2 id="game-saves-setup-title">Set up Game Saves</h2>
      <p>Step {step} of 3</p>
    </div>
    <button class="btn small ghost" type="button" disabled={locked} onclick={onfinish}>Close guide</button>
  </header>

  {#if step === 1}
    <div class="step">
      <h3 tabindex="-1" bind:this={heading}>Choose a backup folder</h3>
      <p>Save a copy to this PC or choose a folder that your cloud app syncs.</p>
      {#if gs.page.settings.backupFolder && !gs.scanResult?.backupUnreachable}
        <p class="destination selectable">{gs.page.settings.backupFolder}</p>
      {/if}
      <div class="actions">
        {#if gs.page.settings.backupFolder && !gs.scanResult?.backupUnreachable}
          <button class="btn primary" type="button" disabled={locked} onclick={() => go(2)}>
            <FolderOpen size={15} /> Use current folder
          </button>
        {/if}
        <button class="btn" type="button" disabled={locked} onclick={() => choose()}>Browse for a folder</button>
        {#each gs.page.cloudFolders as folder (folder.provider + folder.path)}
          <button class="btn" type="button" disabled={locked} title={folder.backupPath} onclick={() => choose(folder)}>
            <CloudLogo provider={folder.provider} size={16} /> Use {folder.label}
          </button>
        {/each}
      </div>
      {#if gs.cloudInstall || awaitingFolder || needsCloudChoice}
        <div class="cloud-options">
          {#if gs.cloudInstall}
            {@const install = gs.cloudInstall}
            <p role="status">{stageLabels[install.stage]} {BACKUP_CLOUD_CLIENTS[install.provider].name}…</p>
            <div class="bar"><ProgressBar value={install.progress} label="Cloud app installation" /></div>
          {:else if awaitingFolder && pending}
            <p role="status">Open {BACKUP_CLOUD_CLIENTS[pending].name}, sign in and set up sync. Its folder will appear here when it is ready.</p>
            <div class="actions">
              <button type="button" class="btn small" disabled={locked} onclick={() => gs.detectCloudFolders()}>
                <RefreshCw size={13} /> Check again
              </button>
              <button type="button" class="btn small ghost" disabled={locked}
                onclick={() => (gs.cloudSetupProvider = null)}>Choose another option</button>
            </div>
          {:else if needsCloudChoice}
            <p>{onlyOneDrive ? "OneDrive is the only cloud folder detected. You can also install Google Drive or MEGA." : "For cloud backups, install Google Drive or MEGA and set up a sync folder."}</p>
            <div class="actions">
              {#each installers as provider}
                <button class="btn" type="button" disabled={locked || !isTauri()} onclick={() => gs.installCloudClient(provider)}>
                  <Download size={14} /> Install {BACKUP_CLOUD_CLIENTS[provider].name}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  {:else if step === 2}
    <div class="step">
      <h3 tabindex="-1" bind:this={heading}>Choose when to back up</h3>
      <p>Start with manual backups or let MYLE back up changed saves on a schedule. You can adjust the day and time in Backup settings.</p>
      <div class="actions">
        <button class="btn" type="button" disabled={locked} onclick={() => schedule("off")}>Manual</button>
        <button class="btn" type="button" disabled={locked} onclick={() => schedule("daily")}>Daily</button>
        <button class="btn" type="button" disabled={locked} onclick={() => schedule("weekly")}>Weekly</button>
      </div>
      <button type="button" class="btn small ghost back" disabled={locked} onclick={() => go(1)}><ChevronLeft size={14} /> Back</button>
    </div>
  {:else}
    {@const count = gs.scheduledPendingGames.length}
    <div class="step">
      <h3 tabindex="-1" bind:this={heading}>Make your first backup</h3>
      <p>{count ? `${count} ${count === 1 ? "scheduled game has" : "scheduled games have"} saves ready to back up.`
        : gs.pendingGames.length ? "Select games on the On this PC tab to back up their saves manually."
        : gs.localGames ? "No new or changed saves need a backup." : "No saves have been found yet. Try scanning again after you play a game."}</p>
      <div class="actions">
        {#if count}
          <button class="btn primary" type="button" disabled={locked || !!gs.scanResult?.backupUnreachable}
            onclick={() => gs.backupPending("both")}><Archive size={15} /> Back up {count} {count === 1 ? "game" : "games"}</button>
        {:else if !gs.localGames}
          <button class="btn" type="button" disabled={locked} onclick={() => gs.scan(false)}><RefreshCw size={14} /> Scan again</button>
        {/if}
        <button class="btn" class:primary={!count} type="button" disabled={locked} onclick={onfinish}>Finish setup</button>
      </div>
      <button type="button" class="btn small ghost back" disabled={locked} onclick={() => go(2)}><ChevronLeft size={14} /> Back</button>
    </div>
  {/if}
</section>

<style>
  .setup {
    display: grid;
    gap: 14px;
    padding: clamp(14px, 2vw, 24px);
    border-color: rgb(var(--accent-rgb) / 0.32);
  }

  header { display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
  h2 { margin: 0; font-size: var(--fs-xl); }
  h3 { margin: 0; font-size: var(--fs-lg); }
  h3:focus { outline: none; }
  p { margin: 0; font-size: var(--fs-md); line-height: 1.5; color: var(--text-2); }
  header p { color: var(--text-3); font-size: var(--fs-sm); }
  .step { display: grid; gap: 9px; min-width: 0; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .destination {
    padding: 8px 10px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-sm);
    background: var(--input-fill);
    font-family: var(--font-mono);
    overflow-wrap: anywhere;
  }

  .cloud-options {
    display: grid;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-sm);
    background: rgb(var(--accent-rgb) / 0.05);
  }

  .bar { width: min(320px, 100%); }
  .back { justify-self: start; }
</style>
