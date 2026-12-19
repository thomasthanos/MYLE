<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import BrushCleaning from "@lucide/svelte/icons/brush-cleaning";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import HistoryIcon from "@lucide/svelte/icons/history";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Search from "@lucide/svelte/icons/search";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import type { Change, Job, Status } from "./api";
  import { checkUninstallLabel, cleanupOutcomeCopy, uninstallOutcomeCopy } from "./result-copy";
  import { recheckableStatuses as recheckable, uninstallState as feature } from "./state.svelte";
  import "./activity.css";

  let { onBrowse, onClean, onCleanAll }: {
    onBrowse: () => void;
    onClean: (job: Job, trigger: HTMLButtonElement) => void;
    onCleanAll: (trigger: HTMLButtonElement) => void;
  } = $props();
  const changeStatuses: Record<string, string> = {
    pending: "Pending",
    removed: "Removed",
    recycled: "In Recycle Bin",
    backedUp: "In MYLE backup",
    alreadyGone: "Already gone",
    waitingForFiles: "Waiting for files",
    protected: "Protected",
    changed: "Changed since scan",
    scheduled: "Pending restart",
    kept: "Kept",
    restored: "Restored",
    conflict: "Couldn't restore",
    failed: "Couldn't remove",
  };
  const unfinishedStatuses = new Set<Status>([...recheckable, "failed"]);
  const unfinishedChanges = new Set(["changed", "conflict", "failed", "pending", "waitingForFiles"]);
  const dayFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "long" });
  const timeFormat = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });
  const jobsPerPage = 24;
  let query = $state("");
  let unfinishedOnly = $state(false);
  let visibleLimit = $state(jobsPerPage);
  let searchInput = $state<HTMLInputElement>();

  const entries = $derived.by(() => {
    const changesByJob = new Map<string, Change[]>();
    for (const change of feature.history.changes) {
      const displayed = { ...change, ...cleanupOutcomeCopy(change) };
      const current = changesByJob.get(change.jobId);
      if (current) current.push(displayed);
      else changesByJob.set(change.jobId, [displayed]);
    }
    return feature.history.jobs.map(job => {
      const changes = changesByJob.get(job.id) ?? [];
      const unfinishedCleanup = changes.filter(change => unfinishedChanges.has(change.status)).length;
      const unfinished = unfinishedStatuses.has(job.status) || unfinishedCleanup > 0;
      return { job, changes, unfinished, unfinishedCleanup };
    });
  });
  const unfinishedCount = $derived(entries.filter(entry => entry.unfinished).length);
  const matching = $derived.by(() => {
    const search = query.trim().toLocaleLowerCase();
    return entries.filter(({ job, unfinished }) =>
      (!unfinishedOnly || unfinished) && `${job.name} ${job.version}`.toLocaleLowerCase().includes(search));
  });
  const groups = $derived.by(() => {
    const days = new Map<string, typeof matching>();
    for (const entry of matching.slice(0, visibleLimit)) {
      const day = dayFormat.format(entry.job.at);
      const existing = days.get(day);
      if (existing) existing.push(entry);
      else days.set(day, [entry]);
    }
    return days;
  });

  function clearSearch() {
    query = "";
    visibleLimit = jobsPerPage;
    searchInput?.focus();
  }

  function statusTone(job: Job) {
    if (job.status === "removed") return "success";
    if (job.status === "failed") return "danger";
    if (unfinishedStatuses.has(job.status)) return "warning";
    if (job.status === "running") return "accent";
    return "neutral";
  }
</script>

<section class="uninstall-activity" aria-labelledby="uninstall-history-heading" aria-busy={feature.historyLoading}>
  <div class="surface activity-panel">
    <header class="activity-header">
      <div class="activity-title">
        <span class="activity-icon"><HistoryIcon size={20} /></span>
        <div>
          <h2 id="uninstall-history-heading">Uninstall history</h2>
          <p>See what was removed, clean leftovers, and restore items from backup.</p>
        </div>
      </div>
      <div class="activity-actions">
        {#if feature.history.jobs.some(job => job.status === "removed" || (job.code === 0 && (job.status === "stillInstalled" || job.status === "verificationUnavailable" || job.status === "awaitingLauncher")))}
          <button class="activity-button is-primary" disabled={feature.locked} onclick={(event) => onCleanAll(event.currentTarget)}>
            <BrushCleaning size={16} /> Clean leftovers
          </button>
        {/if}
        <button class="activity-button" onclick={() => feature.open("recycle")}><Trash2 size={16} /> Recycle Bin</button>
        <button class="activity-button is-icon" title="Refresh history" aria-label="Refresh history" disabled={feature.historyLoading}
          onclick={() => feature.refreshHistory()}><RefreshCw size={16} /></button>
      </div>
    </header>

    {#if feature.historyReadError}
      <div class="activity-alert" data-tone="danger" role="alert">
        <TriangleAlert size={18} />
        <div><strong>Couldn't load history</strong><p>{feature.historyReadError}</p></div>
      </div>
    {/if}

    {#if entries.length}
      <div class="activity-toolbar">
        <div class="activity-search">
          <Search size={16} />
          <input bind:this={searchInput} bind:value={query} oninput={() => visibleLimit = jobsPerPage}
            aria-label="Search uninstall history" placeholder="Search by app name or version" />
          {#if query}<button class="activity-icon-button" aria-label="Clear history search" title="Clear search" onclick={clearSearch}><X size={15} /></button>{/if}
        </div>
        <div class="activity-switch" role="group" aria-label="Filter uninstall history">
          <button aria-pressed={!unfinishedOnly} onclick={() => { unfinishedOnly = false; visibleLimit = jobsPerPage; }}>All activity <span>{entries.length}</span></button>
          <button aria-pressed={unfinishedOnly} onclick={() => { unfinishedOnly = true; visibleLimit = jobsPerPage; }}>Unfinished <span>{unfinishedCount}</span></button>
        </div>
      </div>
    {/if}

    {#if matching.length}
      <div class="history-days">
        {#each groups as [day, dayEntries] (day)}
          <div class="history-day">
            <h3>{day}</h3>
            <ul class="history-list">
              {#each dayEntries as { job, changes, unfinishedCleanup } (job.id)}
                {@const outcome = uninstallOutcomeCopy(job)}
                <li class="history-job">
                  <div class="job-overview">
                    <span class="activity-icon job-icon" data-tone={statusTone(job)}>
                      {#if job.status === "removed"}<CircleCheck size={18} />
                      {:else if unfinishedStatuses.has(job.status)}<TriangleAlert size={18} />
                      {:else}<Clock3 size={18} />{/if}
                    </span>
                    <div class="job-info">
                      <div class="title-line">
                        <strong>{job.name}</strong>
                        <span class="activity-status" data-tone={statusTone(job)}>{outcome.label}</span>
                      </div>
                      <div class="job-meta">
                        <time datetime={new Date(job.at).toISOString()}>{timeFormat.format(job.at)}</time>
                        {#if job.version}<span>Version {job.version}</span>{/if}
                      </div>
                      {#if outcome.message}<p class="activity-copy">{outcome.message}</p>{/if}
                    </div>
                    {#if job.status === "failed" || job.status === "removed" || recheckable.has(job.status)}
                      <div class="activity-actions job-actions">
                        {#if job.canBackUpFolder}
                          <button class="activity-button" disabled={feature.locked} onclick={() => feature.backUpFolder(job)}>Move to backup</button>
                        {/if}
                        {#if job.status === "failed"}
                          <button class="activity-button" aria-label={`Check ${job.name} for leftovers`}
                            disabled={feature.locked} onclick={(event) => onClean(job, event.currentTarget)}>
                            <FileSearch size={15} /> Check for leftovers
                          </button>
                        {:else if job.status === "removed"}
                          <button class="activity-button" aria-label={"Clean leftovers for " + job.name}
                            disabled={feature.locked} onclick={(event) => onClean(job, event.currentTarget)}>
                            <BrushCleaning size={15} /> Clean leftovers
                          </button>
                        {:else}
                          {@const checkLabel = checkUninstallLabel(job.status)}
                          <button class="activity-button" aria-label={`${checkLabel} for ${job.name}`}
                            disabled={feature.locked} onclick={() => feature.verify(job)}>
                            <RefreshCw size={15} /> {checkLabel}
                          </button>
                        {/if}
                      </div>
                    {/if}
                  </div>
                  {#if changes.length}
                    <details class="history-changes">
                      <summary>
                        <span><span class="show-changes">Show cleanup details</span><span class="hide-changes">Hide cleanup details</span> <span class="activity-count">{changes.length}</span></span>
                        {#if unfinishedCleanup}
                          <span class="activity-status" data-tone="warning">{unfinishedCleanup} {unfinishedCleanup === 1 ? "item" : "items"} unfinished</span>
                        {/if}
                      </summary>
                      <ul class="changes-list">
                        {#each changes as change (change.id)}
                          <li>
                            <div>
                              <p class="selectable">{change.label}</p>
                              {#if change.message}<p class="activity-copy">{change.message}</p>{/if}
                            </div>
                            <span class="activity-status" data-tone={unfinishedChanges.has(change.status) ? "warning" : change.status === "restored" ? "success" : "neutral"}>
                              {changeStatuses[change.status] ?? change.status}
                            </span>
                            {#if change.canRestore}
                              <button class="activity-button" aria-label={"Restore backup of " + change.label} disabled={feature.locked} onclick={() => feature.restore(change.id)}>
                                <RotateCcw size={14} /> Restore backup
                              </button>
                            {/if}
                          </li>
                        {/each}
                      </ul>
                    </details>
                  {/if}
                </li>
              {/each}
            </ul>
          </div>
        {/each}
        {#if matching.length > visibleLimit}
          <div class="activity-more">
            <span>Showing {visibleLimit} of {matching.length}</span>
            <button class="activity-button" onclick={() => visibleLimit += jobsPerPage}>Show older activity</button>
          </div>
        {/if}
      </div>
    {:else if !feature.historyReadError}
      <div class="activity-empty">
        <span class="activity-icon"><Archive size={22} /></span>
        {#if feature.historyLoading}
          <strong role="status">Loading uninstall history…</strong>
        {:else if entries.length}
          <strong>{query.trim() ? "No matching activity" : "No unfinished uninstalls or cleanups"}</strong>
          {#if query.trim()}
            <button class="activity-button" onclick={clearSearch}>Clear search</button>
          {:else}
            <button class="activity-button" onclick={() => { unfinishedOnly = false; visibleLimit = jobsPerPage; }}>Show all activity</button>
          {/if}
        {:else}
          <strong>No uninstall activity yet</strong>
          <p>Uninstall an app through MYLE to see its result here.</p>
          <button class="activity-button" onclick={onBrowse}>Browse installed apps</button>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .history-days { display: grid; gap: 22px; padding: 20px var(--activity-pad); }
  .history-day h3 { margin: 0 0 9px; color: var(--text-2); font-size: .96rem; }
  .history-list, .changes-list { list-style: none; padding: 0; margin: 0; }
  .history-list { border: 1px solid var(--glass-border); border-radius: 11px; background: var(--solid-fill-bottom); }
  .history-job + .history-job { border-block-start: 1px solid var(--glass-border); }
  .job-overview {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: 13px;
    padding: 16px;
  }
  .activity-icon.job-icon { width: 42px; height: 42px; }
  .job-info { min-width: 0; overflow-wrap: anywhere; }
  .title-line { display: flex; align-items: baseline; flex-wrap: wrap; gap: 5px 8px; }
  .title-line > strong { font-size: 1.05rem; }
  .job-meta { display: flex; gap: 5px 12px; flex-wrap: wrap; color: var(--text-3); font-size: .85rem; }
  .job-info > p { margin-top: 5px; }
  .history-changes { margin: -4px 16px 13px 67px; }
  .history-changes summary {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 9px;
    width: fit-content;
    min-height: 32px;
    padding: 3px 7px;
    border-radius: 6px;
    color: var(--text-2);
    font-weight: 700;
    font-size: .84rem;
  }
  .history-changes summary:hover { background: var(--hover); }
  .history-changes summary::-webkit-details-marker { display: none; }
  .history-changes:not([open]) .hide-changes, .history-changes[open] .show-changes { display: none; }
  .history-changes .activity-count { margin-inline-start: 5px; }
  .changes-list { margin-top: 5px; border: 1px solid var(--glass-border); border-radius: 8px; background: var(--input-fill); }
  .changes-list li { display: flex; align-items: center; flex-wrap: wrap; gap: 7px 10px; padding: 10px; }
  .changes-list li + li { border-block-start: 1px solid var(--glass-border); }
  .changes-list li > div { flex: 1 1 150px; min-width: 0; overflow-wrap: anywhere; font-size: .85rem; }
  .changes-list li > div p { margin: 0; }
  .activity-panel { container: history-content / inline-size; }
  @container history-content (width < 625px) {
    .job-overview { grid-template-columns: auto minmax(0, 1fr); }
    .job-actions { grid-column: 2; }
  }
  @container history-content (width < 430px) {
    .history-changes { margin-inline-start: 16px; }
  }
</style>
