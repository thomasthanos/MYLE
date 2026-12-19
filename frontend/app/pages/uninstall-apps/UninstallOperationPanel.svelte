<script lang="ts">
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import History from "@lucide/svelte/icons/history";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import { formatBytes } from "../../../lib/format";
  import type { Job, LiveCategory, LiveStatus } from "./api";
  import { checkUninstallLabel, uninstallOutcomeCopy, uninstallStatuses } from "./result-copy";
  import { uninstallState as feature, type UninstallOperation } from "./state.svelte";
  import { savedUninstallOptions } from "./options";

  let { operation, onClose, onHistory }: {
    operation: UninstallOperation;
    onClose: () => void;
    onHistory: () => void;
  } = $props();
  const categories = { cache: "Cache", files: "Files", appData: "App data", registry: "Registry", drivers: "Drivers", system: "System" } satisfies Record<LiveCategory, string>;
  const statuses = { found: "Found", review: "For review", removed: "Removed", recycled: "In Recycle Bin", backedUp: "In MYLE backup",
    alreadyGone: "Already gone", scheduled: "Pending restart", waitingForFiles: "Waiting for files", kept: "Kept" } satisfies Record<LiveStatus, string>;
  let category = $state<LiveCategory | "all">("all");
  let progressMessage = $state<HTMLParagraphElement>();
  $effect(() => {
    if (operation.phase === "running" && document.activeElement === document.body) {
      progressMessage?.focus({ preventScroll: true });
    }
  });
  let previousJob: string | null = null;
  $effect(() => {
    if (previousJob !== operation.jobId) {
      previousJob = operation.jobId;
      category = "all";
    }
  });
  const running = $derived(operation.phase === "running");
  const cancelled = $derived(feature.resultStatus === "cancelled");
  const queued = $derived(operation.request?.queued === true);
  const total = $derived(operation.request?.apps.length ?? 1);
  const finished = $derived(operation.phase === "finished");
  const results = $derived(finished ? operation.queueResults : []);
  const singlePreviewReady = $derived(!!operation.review && results.length === 1);
  const queueReviewIds = $derived(operation.queueResults.filter(job => job.status === "removed" && job.id && (job.cleanup?.remaining || job.cleanup?.error)).map(job => job.id));
  const queueIncomplete = $derived(finished && queued && operation.queueResults.filter(job => job.status === "removed").length < total);
  const needsAttention = $derived(!!feature.error || queueIncomplete || (feature.resultStatus !== null && feature.resultStatus !== "removed" && !cancelled));
  const findings = $derived(operation.findings.filter(item => category === "all" || item.category === category));
  const visibleCategories = $derived(new Set(operation.findings.map(item => item.category)));
  // Before the first app starts (restore point, checks) the bar sweeps.
  const progress = $derived(operation.currentApp > 0 ? (Math.min(operation.currentApp, total) - 1 + operation.progress) / total : null);

  function cleanupLine(job: Job) {
    const cleanup = job.cleanup;
    if (!cleanup || job.status !== "removed") return "";
    const freed = cleanup.freedBytes ?? 0;
    return [`${cleanup.removed} ${cleanup.removed === 1 ? "item" : "items"} removed`, freed ? `${formatBytes(freed)} freed` : ""].filter(Boolean).join(" · ");
  }

  /** A removed app with leftovers waiting for the user (or a cleanup that could not finish). */
  function reviewable(job: Job) {
    return job.status === "removed" && !!job.id && !!(job.cleanup?.remaining || job.cleanup?.error);
  }

  function reviewJob(job: Job) {
    // A single uninstall already holds its remaining findings; a queue's are read per app.
    if (singlePreviewReady) feature.reviewOperation();
    else void feature.cleanLeftovers([job.id]);
  }
</script>

<section class="uninstall-operation" aria-labelledby="uninstall-operation-title">
  <header class="panel-head">
    <span class="panel-icon" data-tone={operation.phase === "restoreIssue" || needsAttention ? "attention" : cancelled ? "neutral" : finished ? "complete" : "active"} aria-hidden="true">
      {#if running}<span class="spinner"><LoaderCircle size={20} /></span>
      {:else if operation.phase === "restoreIssue" || needsAttention}<CircleAlert size={20} />
      {:else if cancelled}<CircleMinus size={20} />
      {:else if finished}<CircleCheck size={20} />
      {:else}<Trash2 size={20} />{/if}
    </span>
    <div class="head-copy">
      <h2 id="uninstall-operation-title">{operation.phase === "restoreIssue" ? "Restore point failed" : feature.work?.title ?? operation.title}</h2>
      {#if queued && operation.currentApp > 0 && running}
        <p>{Math.min(operation.currentApp, total)} of {total}</p>
      {:else if finished && feature.resultStatus && !queued}
        <p>{results[0] ? uninstallOutcomeCopy(results[0]).label : uninstallStatuses[feature.resultStatus]}</p>
      {/if}
    </div>
    {#if !running}
      <button class="panel-close" type="button" title="Close uninstall panel" aria-label="Close uninstall panel" onclick={onClose}><X size={17} /></button>
    {/if}
  </header>

  {#if operation.phase === "restoreIssue"}
    <!-- MYLE's confirmation asks whether to continue without it. -->
    <div class="panel-body"><p role="alert">{operation.restoreIssue}</p></div>
  {:else}
    <div class="panel-body">
      {#if feature.error}<p class="operation-error" role="alert">{feature.error}</p>{/if}
      {#if running}
        <div class="run-progress">
          <ProgressBar value={progress} label={queued ? `Uninstalling ${Math.max(operation.currentApp, 1)} of ${total}` : "Uninstall progress"} />
        </div>
      {/if}
      {#if feature.work?.message || feature.result}
        <p class="operation-message" role="status" tabindex="-1" bind:this={progressMessage}>{feature.work?.message ?? feature.result}</p>
      {/if}
      {#if results.length}
        <ul class="queue-results" aria-label="Uninstall results by app">
          {#each results as job (job.appId || job.id)}
            {@const line = cleanupLine(job)}
            {@const outcome = uninstallOutcomeCopy(job)}
            {@const retryApp = queued && (job.status === "stillInstalled" || job.status === "failed")
              ? feature.apps.find(app => app.id === job.appId && app.canUninstall) : undefined}
            <li>
              <div class="finding-title"><strong>{job.name}</strong><span data-status={job.status}>{outcome.label}</span></div>
              {#if queued && outcome.message}<p>{outcome.message}</p>{/if}
              {#if line}<small>{line}</small>{/if}
              {#if job.cleanup?.error}<small class="result-error">{job.cleanup.error}</small>{/if}
              {#if job.canBackUpFolder}
                <button type="button" class="btn small result-review" disabled={feature.locked} onclick={() => feature.backUpFolder(job)}>Move to backup</button>
              {:else if retryApp}
                <button type="button" class="btn small result-review" disabled={feature.locked} onclick={() => feature.start(retryApp, savedUninstallOptions())}>
                  <RefreshCw size={13} /> Retry this app
                </button>
              {:else if reviewable(job)}
                <button type="button" class="btn small result-review" disabled={feature.locked} onclick={() => reviewJob(job)}>
                  <FileSearch size={13} /> {singlePreviewReady ? "See leftovers" : "Clean leftovers"}
                </button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if !(queued && finished)}
      <section class="activity" aria-label="Leftover activity">
        <div class="activity-head"><h3>Leftovers</h3><span>{operation.totalFound} found</span></div>
        {#if operation.findings.length}
          <div class="categories" role="group" aria-label="Filter leftovers">
            <button type="button" aria-pressed={category === "all"} onclick={() => category = "all"}>All</button>
            {#each Object.entries(categories) as [id, label]}
              {#if visibleCategories.has(id as LiveCategory) || category === id}
                <button type="button" aria-pressed={category === id} onclick={() => category = id as LiveCategory}>{label}</button>
              {/if}
            {/each}
          </div>
          <ul class="found-items" aria-label="Detected leftovers">
            {#each findings as item (item.key)}
              <li>
                <div class="finding-title"><span>{categories[item.category]}</span><span data-status={item.status}>{statuses[item.status]}</span></div>
                <p title={item.label}>{item.label}</p>
                {#if item.detail}<small>{item.detail}</small>{/if}
                {#if item.sizeBytes !== null}<small>{formatBytes(item.sizeBytes)}</small>{/if}
              </li>
            {:else}<li class="activity-empty">No {categories[category as LiveCategory]?.toLowerCase() ?? "matching"} in this view.</li>{/each}
          </ul>
          {#if operation.totalFound > operation.findings.length}<p class="activity-footnote">Showing {operation.findings.length} of {operation.totalFound} findings.</p>{/if}
        {:else}
          <p class="activity-empty">{operation.scanComplete ? "No leftovers found." : running ? "Findings will appear here during the scan." : "No scan results for this action."}</p>
        {/if}
      </section>
      {/if}
    </div>
    {#if feature.queueRunning || finished}
      <footer class="panel-actions">
        {#if feature.queueRunning}
          <button type="button" class="btn" disabled={feature.stopping} onclick={() => feature.cancelQueue()}>{feature.stopping ? "Stopping after this app…" : "Cancel queue"}</button>
        {:else}
          <button type="button" class="btn" onclick={onHistory}><History size={15} /> History</button>
          {#if queueReviewIds.length > 1}
            <button type="button" class="btn primary" disabled={feature.locked} onclick={() => feature.cleanLeftovers(queueReviewIds)}><FileSearch size={15} /> Clean leftovers</button>
          {:else if operation.review && !results.some(reviewable)}
            <button type="button" class="btn primary" disabled={feature.locked} onclick={() => feature.reviewOperation()}><FileSearch size={15} /> See leftovers</button>
          {:else if feature.canRecheckOperation}
            <button type="button" class="btn primary" disabled={feature.locked} onclick={() => feature.verifyOperation()}><RefreshCw size={15} /> {checkUninstallLabel(feature.resultStatus)}</button>
          {/if}
        {/if}
      </footer>
    {/if}
  {/if}
</section>

<style>
  .uninstall-operation { display: flex; flex-direction: column; min-width: 0; height: 100%; }
  .panel-head { display: flex; align-items: flex-start; gap: 12px; padding: 17px; border-bottom: 1px solid var(--glass-border); }
  .panel-icon { flex: 0 0 44px; height: 44px; display: grid; place-items: center; border-radius: 10px; color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .16); }
  .panel-icon[data-tone="complete"] { color: var(--ok); background: color-mix(in srgb, var(--ok) 13%, transparent); }
  .panel-icon[data-tone="attention"] { color: var(--warn); }
  .panel-icon[data-tone="neutral"] { color: var(--text-2); background: var(--hover); }
  .spinner { display: flex; animation: spin 1.15s linear infinite; }
  @keyframes spin { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation: none; } }
  .head-copy { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  h2, h3, p { margin: 0; }
  h2 { font-size: 1.08rem; line-height: 1.3; }
  h3 { font-size: .96rem; }
  .head-copy p { margin-top: 3px; font-size: .87rem; color: var(--text-2); font-variant-numeric: tabular-nums; }
  .panel-close, .categories button { border: 1px solid var(--glass-border); color: var(--text-2); background: var(--input-fill); cursor: pointer; }
  .panel-close { display: grid; place-items: center; flex: none; width: 35px; height: 35px; border-radius: 8px; }
  .panel-body { display: grid; align-content: start; gap: 14px; flex: 1 1 auto; min-height: 0; overflow: auto; scrollbar-gutter: stable; overscroll-behavior: contain; padding: 16px; }
  .found-items { margin: 0; padding: 0; list-style: none; }
  li + li { border-top: 1px solid var(--glass-border); }
  small { display: block; color: var(--text-2); margin-top: 2px; }
  .activity-head span { color: var(--text-2); flex: none; font-variant-numeric: tabular-nums; font-size: .87rem; }
  .activity-empty, .activity-footnote { color: var(--text-2); font-size: .87rem; overflow-wrap: anywhere; }
  .run-progress { padding-top: 2px; }
  .operation-message { overflow-wrap: anywhere; }
  .panel-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; padding: 13px 17px; border-top: 1px solid var(--glass-border); }
  .panel-actions .btn { display: inline-flex; gap: 6px; align-items: center; white-space: normal; min-height: 38px; }
  .activity { border: 1px solid var(--glass-border); border-radius: 9px; background: var(--input-fill); }
  .queue-results { list-style: none; margin: 0; padding: 0; border: 1px solid var(--glass-border); border-radius: 9px; background: var(--input-fill); }
  .queue-results li { display: grid; justify-items: start; padding: 10px; overflow-wrap: anywhere; }
  .queue-results li > * { max-width: 100%; }
  .queue-results .finding-title { width: 100%; }
  .queue-results .finding-title strong { color: var(--text-1); font-size: .9rem; }
  .queue-results p { color: var(--text-2); margin-top: 3px; font-size: .86rem; }
  .queue-results [data-status="failed"], .result-error { color: var(--warn); }
  .result-review { margin-top: 7px; }
  .activity-head { display: flex; justify-content: space-between; align-items: center; padding: 9px; }
  .categories { display: flex; flex-wrap: wrap; gap: 4px; padding: 0 9px 9px; }
  .categories button { border-radius: 6px; font: inherit; font-size: .82rem; padding: 3px 7px; }
  .categories button[aria-pressed="true"] { color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .17); }
  .found-items { border-top: 1px solid var(--glass-border); }
  .found-items li, .activity-empty, .activity-footnote { padding: 10px; }
  .finding-title { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 4px; color: var(--text-2); font-size: .8rem; }
  .finding-title [data-status="removed"], .finding-title [data-status="recycled"], .finding-title [data-status="backedUp"] { color: var(--ok); }
  .finding-title [data-status="kept"] { color: var(--warn); }
  .found-items p, .found-items small { overflow-wrap: anywhere; }
  .found-items p { font-size: .88rem; margin-top: 2px; }
  .operation-error { color: var(--uninstall-danger); }
  @media (max-height: 560px) {
    .panel-head, .panel-actions { padding-block: 10px; }
    .panel-icon { flex-basis: 38px; height: 38px; }
  }
</style>
