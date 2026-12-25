<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import Check from "@lucide/svelte/icons/check";
  import Cloud from "@lucide/svelte/icons/cloud";
  import CloudOff from "@lucide/svelte/icons/cloud-off";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { CLOUD_PROVIDERS, type BackupSchedule, type CloudProvider, type DetectedFolder, type RootStore, type ScheduleWeekday } from "./api";
  import Badge from "../../../lib/components/Badge.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import CloudLogo from "../../../lib/components/CloudLogo.svelte";
  import { formatDate } from "../../../lib/format";
  import { gameSavesState as gs, samePath } from "./state.svelte";
  let { onguide }: { onguide: () => void } = $props();
  const scheduleOptions: SelectOption<BackupSchedule>[] = [{ value: "off", label: "Off" }, { value: "daily", label: "Daily" }, { value: "weekly", label: "Weekly" }];
  const storeOptions: SelectOption<RootStore>[] = [
    { value: "steam", label: "Steam" }, { value: "epic", label: "Epic Games" }, { value: "gog", label: "GOG" }, { value: "gogGalaxy", label: "GOG Galaxy" },
    { value: "uplay", label: "Ubisoft Connect" }, { value: "origin", label: "EA app / Origin" }, { value: "otherWindows", label: "Other folder" },
  ];
  const weekdays: SelectOption<ScheduleWeekday>[] = [
    { value: "monday", label: "Monday" }, { value: "tuesday", label: "Tuesday" }, { value: "wednesday", label: "Wednesday" }, { value: "thursday", label: "Thursday" },
    { value: "friday", label: "Friday" }, { value: "saturday", label: "Saturday" }, { value: "sunday", label: "Sunday" },
  ];
  const BASE_TIMES = Array.from({ length: 48 }, (_, i) => `${String(Math.floor(i / 2)).padStart(2, "0")}:${i % 2 ? "30" : "00"}`);
  const timeOptions = $derived.by((): SelectOption<string>[] => {
    const current = gs.page.settings.scheduleTime;
    const times = current && !BASE_TIMES.includes(current) ? [...BASE_TIMES, current].sort() : BASE_TIMES;
    return times.map((time) => ({ value: time, label: time }));
  });
  /* One tile per detected folder (a provider can have several accounts), and one for each provider not found, which asks where its folder is. */
  interface CloudTile { key: string; provider: CloudProvider; name: string; folder: DetectedFolder | null }
  const cloudTiles = $derived.by(() =>
    CLOUD_PROVIDERS.flatMap(({ id, name }): CloudTile[] => {
      const found = gs.page.cloudFolders.filter((folder) => folder.provider === id);
      return found.length ? found.map((folder) => ({ key: folder.path, provider: id, name: folder.label, folder })) : [{ key: id, provider: id, name, folder: null }];
    }),
  );
  const storeLabel = (store: RootStore) => storeOptions.find((item) => item.value === store)?.label ?? store;
  let newRootStore = $state<RootStore>("steam");
  const scheduledFailure = $derived(
    gs.page.settings.lastScheduledResult?.error ?? (gs.page.settings.lastScheduledResult?.failedGames.length ? `Failed: ${gs.page.settings.lastScheduledResult.failedGames.join(", ")}` : null),
  );
  const lastAttemptFailed = $derived(
    scheduledFailure !== null ||
      (gs.page.settings.lastScheduledAttempt !== null && (gs.page.settings.lastScheduledSuccess === null || gs.page.settings.lastScheduledAttempt > gs.page.settings.lastScheduledSuccess)),
  );
  const settingsLocked = $derived(gs.locked);
  const scheduleEnabled = $derived(gs.page.settings.schedule !== "off");
  const scheduleSummary = $derived(
    gs.page.settings.schedule === "weekly"
      ? "Every " + (weekdays.find((day) => day.value === gs.page.settings.scheduleWeekday)?.label ?? gs.page.settings.scheduleWeekday) + " at " + gs.page.settings.scheduleTime
      : "Every day at " + gs.page.settings.scheduleTime,
  );
</script>
<div class="settings-frame">
  <section id="game-saves-settings" class="settings" aria-label="Backup settings">
    <article class="setting-card surface" aria-labelledby="backup-folder-heading">
      <div class="card-head">
        <span class="card-icon"><Cloud size={19} /></span>
        <div class="card-title">
          <h2 id="backup-folder-heading">Backup folder</h2>
          <p>Choose where backups go.</p>
        </div>
        <button type="button" class="btn small" onclick={onguide}>Setup guide</button>
      </div>
      <div class="folder-setting">
        <div class="section-meta">
          <span class="sub-label">Save backups to</span>
          {#if gs.scanResult?.backupUnreachable}<Badge tone="warn">Out of reach</Badge>{:else if !gs.page.settings.backupFolder}<Badge>Not chosen yet</Badge>{/if}
        </div>
        <div class="path" class:empty={!gs.page.settings.backupFolder}>
          <FolderOpen size={17} />
          <span class="selectable" title={gs.page.settings.backupFolder ?? ""}>
            {gs.page.settings.backupFolder ?? "Choose a folder to start backing up"}
          </span>
        </div>
        {#if gs.scanResult?.backupUnreachable}
          <small class="unreachable"><CloudOff size={13} /> Connect its drive to resume backups.</small>
        {/if}
        <div class="button-row">
          <button class="btn folder-choose" disabled={settingsLocked} onclick={() => gs.chooseBackupFolder()}>
            <FolderSearch size={15} /> {gs.page.settings.backupFolder ? "Change folder" : "Choose folder"}
          </button>
          <button class="btn" disabled={!gs.page.settings.backupFolder} onclick={() => gs.openBackupFolder()}>
            <FolderOpen size={15} /> Open
          </button>
        </div>
      </div>
      <div class="clouds">
        <div class="clouds-head">
          <span class="sub-label">Use a cloud folder</span>
          <button class="icon-btn" title="Look for cloud folders again" aria-label="Look for cloud folders again"
            disabled={settingsLocked} onclick={() => gs.detectCloudFolders()}>
            <RefreshCw size={14} class={gs.settingsBusy === "cloudFolders" ? "spin" : ""} />
          </button>
        </div>
        <div class="cloud-list">
          {#each cloudTiles as tile (tile.key)}
            {@const inUse = !!tile.folder && !!gs.page.settings.backupFolder && samePath(tile.folder.backupPath, gs.page.settings.backupFolder)}
            <button class="cloud-tile" class:found={!!tile.folder} class:in-use={inUse} aria-pressed={inUse}
              title={tile.folder
                ? "Backups go to " + tile.folder.backupPath
                : tile.name + " was not found on this PC. Choose its folder and a backup folder is made inside it."}
              disabled={settingsLocked} onclick={() => gs.useCloudFolder(tile.provider, tile.folder)}>
              <span class="cloud-logo"><CloudLogo provider={tile.provider} size={20} /></span>
              <span class="cloud-text">
                <strong>{tile.name}</strong>
                <small>{inUse ? "Selected" : tile.folder ? "Detected" : "Browse…"}</small>
              </span>
              {#if inUse}<Check size={14} class="cloud-check" />{/if}
            </button>
          {/each}
        </div>
        <p class="helper">Your cloud app syncs these backups across devices.</p>
      </div>
    </article>
    <article class="setting-card surface" aria-labelledby="automatic-backup-heading">
      <div class="card-head">
        <span class="card-icon"><CalendarClock size={19} /></span>
        <div class="card-title">
          <h2 id="automatic-backup-heading">Automatic backup</h2>
          <p>Keep new and changed saves protected.</p>
        </div>
      </div>
      <div class="schedule-setting">
        <div class="section-meta">
          <span class="sub-label">Backup frequency</span>
        </div>
        <div class="frequency" role="radiogroup" aria-label="Backup frequency">
          {#each scheduleOptions as option (option.value)}
            <button type="button" class="chip" role="radio" class:active={gs.page.settings.schedule === option.value}
              aria-checked={gs.page.settings.schedule === option.value} disabled={settingsLocked}
              onclick={() => void gs.setSchedule(option.value, gs.page.settings.scheduleTime, gs.page.settings.scheduleWeekday)}
            >{option.label}</button>
          {/each}
        </div>
        {#if scheduleEnabled}
          <div class="schedule-fields">
            {#if gs.page.settings.schedule === "weekly"}
              <div class="field">
                <span>Day</span>
                <Select value={gs.page.settings.scheduleWeekday} options={weekdays} ariaLabel="Backup day"
                  fullWidth minWidth="0" disabled={settingsLocked}
                  onchange={(weekday) => void gs.setSchedule(gs.page.settings.schedule, gs.page.settings.scheduleTime, weekday)} />
              </div>
            {/if}
            <div class="field">
              <span>Time</span>
              <Select value={gs.page.settings.scheduleTime} options={timeOptions} ariaLabel="Backup time"
                fullWidth minWidth="0" disabled={settingsLocked}
                onchange={(time) => void gs.setSchedule(gs.page.settings.schedule, time, gs.page.settings.scheduleWeekday)} />
            </div>
          </div>
        {/if}
        <p class="helper">{scheduleEnabled ? scheduleSummary : "Choose Daily or Weekly to back up automatically."}</p>
      </div>
      <div class="last-run" class:failed={lastAttemptFailed}>
        <span class="run-icon"><Clock3 size={17} /></span>
        <div class="run-details">
          <span class="sub-label">{lastAttemptFailed ? "Last attempt failed" : "Last automatic backup"}</span>
          <strong>{formatDate(lastAttemptFailed ? gs.page.settings.lastScheduledAttempt : gs.page.settings.lastScheduledSuccess)}</strong>
          {#if scheduledFailure}<small class="selectable">{scheduledFailure}</small>{/if}
        </div>
      </div>
      <div class="schedule-footer">
        <button class="btn wrap" disabled={settingsLocked || !gs.page.settings.backupFolder} onclick={() => gs.backupChanged()}>
          <Archive size={16} /> Back up changed saves now
        </button>
        <p class="helper">{gs.page.settings.backupFolder ? "Copies new and changed saves for games marked Scheduled." : "Choose a backup folder first."}</p>
      </div>
    </article>
    <article class="setting-card surface folders-card" aria-labelledby="game-folders-heading">
      <div class="card-head">
        <span class="card-icon"><FolderSearch size={19} /></span>
        <div class="card-title">
          <h2 id="game-folders-heading">Game install folders</h2>
          <p>Help find games outside the usual locations.</p>
        </div>
        <button class="icon-btn refresh" title="Detect launcher folders again" aria-label="Detect launcher folders again"
          disabled={settingsLocked} onclick={() => gs.refreshRoots()}>
          <RefreshCw size={15} class={gs.settingsBusy === "roots" ? "spin" : ""} />
        </button>
      </div>
      <div class="section-meta roots-meta">
        <span class="sub-label">Search locations</span>
        <span class="folder-count">{gs.page.settings.roots.length} {gs.page.settings.roots.length === 1 ? "folder" : "folders"}</span>
      </div>
      <ul class="root-list" aria-label="Game search folders">
        {#each gs.page.settings.roots as root (root.id)}
          <li class="root">
            <div class="root-info">
              <div class="root-title">
                <span class="root-store">{storeLabel(root.store)}</span>
                <Badge>{root.source === "manual" ? "Added by you" : "Detected"}</Badge>
              </div>
              <span class="root-path selectable" title={root.path}>{root.path}</span>
            </div>
            {#if root.source === "manual"}
              <button class="icon-btn" title="Remove folder" aria-label={"Remove " + root.path}
                disabled={settingsLocked} onclick={() => gs.removeRoot(root.id)}><Trash2 size={14} /></button>
            {/if}
          </li>
        {:else}
          <li class="empty">None yet. Look for your launchers with the button above, or add a folder.</li>
        {/each}
      </ul>
      <div class="folders-footer">
        <div class="add-root">
          <Select bind:value={newRootStore} options={storeOptions} ariaLabel="Launcher for new folder"
            minWidth="0" fullWidth disabled={settingsLocked} />
          <button class="btn" disabled={settingsLocked} onclick={() => gs.addRoot(newRootStore)}>
            <Plus size={15} /> Add folder
          </button>
        </div>
        <button class="btn" disabled={settingsLocked} onclick={() => gs.openCustomDialog()}>
          <Plus size={15} /> Add custom game
        </button>
      </div>
      {#if gs.page.settings.customGames.length}
        <div class="custom-games">
          <span class="sub-label">Custom games</span>
          {#each gs.page.settings.customGames as game (game.id)}
            <div class="custom-game">
              <span>
                <strong>{game.name}{#if !game.paths.length}<em>not on this PC</em>{/if}</strong>
                <small class="selectable" title={[...game.paths, ...(game.elsewhere ?? [])].join("\n")}>{(game.paths.length ? game.paths : game.elsewhere ?? []).join(" · ")}</small>
              </span>
              <button class="icon-btn" title="Edit custom game" aria-label={"Edit " + game.name}
                disabled={settingsLocked} onclick={() => gs.openCustomDialog(game)}><Pencil size={14} /></button>
              <button class="icon-btn" title="Remove custom game" aria-label={"Remove " + game.name}
                disabled={settingsLocked} onclick={() => gs.removeCustomGame(game.id)}><Trash2 size={14} /></button>
            </div>
          {/each}
        </div>
      {/if}
    </article>
  </section>
</div>
<style>
  .settings-frame { container: game-save-settings / inline-size; margin-bottom: 14px; }

  .settings { display: grid; grid-template-columns: minmax(0, 1fr); align-items: stretch; gap: 12px; }

  @container game-save-settings (min-width: 630px) {
    .settings { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .folders-card { grid-column: 1 / -1; }
  }

  @container game-save-settings (min-width: 930px) {
    .settings { grid-template-columns: repeat(3, minmax(0, 1fr)); }
    .folders-card { grid-column: auto; }
  }

  .setting-card { display: flex; flex-direction: column; gap: 14px; min-width: 0; padding: 16px; container-type: inline-size; }

  .card-head { display: flex; align-items: center; gap: 12px; min-width: 0; }

  .card-title { flex: 1; min-width: 0; }

  .card-icon { display: grid; flex: none; place-items: center; width: 40px; height: 40px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  h2 { font-size: var(--fs-lg); }

  p,
  small,
  .sub-label,
  .field > span,
  .folder-count { color: var(--text-3); font-size: var(--fs-sm); }

  .folder-setting,
  .schedule-setting { display: grid; gap: 9px; }

  .section-meta,
  .clouds-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px; }

  .path,
  .last-run { display: flex; align-items: center; gap: 11px; min-height: 38px; padding: 8px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  .path > :global(svg),
  .run-icon { flex: none; color: var(--text-3); }

  .path > span { min-width: 0; overflow-wrap: anywhere; font-family: var(--font-mono); font-size: var(--fs-sm); }

  .path.empty > span { color: var(--text-3); font-family: inherit; }

  .unreachable { display: flex; align-items: center; gap: 7px; color: var(--warn); }

  .button-row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .folder-choose { flex: 1; }

  /* The last part of a card stands at its foot. */
  .clouds,
  .schedule-footer { display: grid; gap: 9px; margin-top: auto; padding-top: 12px; border-top: 1px solid var(--line); }

  .cloud-list { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }

  .cloud-tile { display: flex; align-items: center; gap: 10px; min-width: 0; min-height: 46px; padding: 5px 11px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); text-align: left; transition: background var(--dur-fast); }

  .cloud-tile.found { border-color: transparent; background: var(--btn-fill); box-shadow: var(--btn-sheen); }

  .cloud-tile:hover:not(:disabled) { background: var(--hover); }

  .cloud-tile.found:hover:not(:disabled) { background: var(--btn-fill-hover); }

  .cloud-tile.in-use { border-color: color-mix(in srgb, var(--ok) 34%, transparent); background: var(--well); box-shadow: var(--sunk); }

  .cloud-logo { display: grid; flex: none; place-items: center; }

  .cloud-tile:not(.found) .cloud-logo { opacity: 0.65; }

  .cloud-text { display: grid; min-width: 0; }

  .cloud-text strong { overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .cloud-tile :global(.cloud-check) { flex: none; margin-left: auto; color: var(--ok); }

  .frequency { display: flex; flex-wrap: wrap; gap: 6px; }

  .schedule-fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 120px), 1fr)); gap: 8px; }

  .field { display: grid; gap: 6px; min-width: 0; }

  .run-details { display: grid; min-width: 0; }

  .run-details strong { font-size: var(--fs-md); }

  .run-details small { color: var(--warn); overflow-wrap: anywhere; }

  .failed .run-icon,
  .failed strong { color: var(--warn); }

  .roots-meta { margin-bottom: -5px; }

  .root-list { display: grid; align-content: start; max-height: 230px; margin: 0; padding: 0 6px 0 14px; overflow: auto; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; overscroll-behavior: contain; }

  .root,
  .custom-game { display: flex; align-items: center; gap: 6px; min-width: 0; padding: 9px 0; }

  .root + .root,
  .custom-game + .custom-game { border-top: 1px solid var(--line); }

  .root:not(:has(.icon-btn)) { padding-right: 8px; }

  .root-info,
  .custom-game > span { display: grid; flex: 1; gap: 2px; min-width: 0; }

  .root-title { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 4px 8px; }

  .root-store,
  .custom-game strong { font-size: var(--fs-md); font-weight: 700; }

  .root-path,
  .custom-game small { overflow-wrap: anywhere; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); }

  .custom-game em { margin-left: 8px; color: var(--warn); font-size: var(--fs-sm); font-style: normal; font-weight: 400; }

  .empty { padding: 14px 8px 14px 0; color: var(--text-3); font-size: var(--fs-sm); }

  .folders-footer { display: grid; gap: 8px; margin-top: auto; }

  .add-root { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 8px; }

  .custom-games { display: grid; max-height: 190px; padding-top: 12px; overflow: auto; border-top: 1px solid var(--line); }

  @container (min-width: 570px) {
    .cloud-list { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  }

  @container (max-width: 270px) {
    .cloud-list { grid-template-columns: minmax(0, 1fr); }
  }
</style>
