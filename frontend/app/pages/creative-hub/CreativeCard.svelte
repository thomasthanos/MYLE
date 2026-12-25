<script lang="ts">
  import Brush from "@lucide/svelte/icons/brush";
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import Image from "@lucide/svelte/icons/image";
  import Package from "@lucide/svelte/icons/package";
  import Play from "@lucide/svelte/icons/play";
  import RefreshCcw from "@lucide/svelte/icons/refresh-ccw";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import Wrench from "@lucide/svelte/icons/wrench";
  import X from "@lucide/svelte/icons/x";
  import Badge from "../../../lib/components/Badge.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import { creativeState, CLIP_STUDIO_ID, GITHUB_TOOL_ID, type CreativeApp } from "./state.svelte";
  import { formatAmount, formatBytes, formatRemaining } from "../../../lib/format";

  let { app }: { app: CreativeApp } = $props();

  const job = $derived(creativeState.jobs[app.id]);
  let iconFailed = $state(false);

  const categoryIcons: Record<string, typeof Package> = {
    creative: Brush,
    productivity: FileText,
    photo: Image,
    video: Clapperboard,
    art: Brush,
    office: FileText,
    tools: Wrench,
    enhancement: WandSparkles,
  };
  const CategoryIcon = $derived(categoryIcons[app.category.toLowerCase()] ?? Package);

  const phaseLabel: Record<string, string> = {
    resolving: "Preparing…",
    downloading: "Downloading",
    verifying: "Verifying…",
    extracting: "Unpacking",
    installing: "Running setup…",
    finishing: "Finishing the setup…",
  };
  const statusText = $derived.by(() => {
    if (!job) return null;
    const label = phaseLabel[job.phase] ?? job.phase;
    if (job.phase !== "downloading" && job.phase !== "extracting") return label;
    return job.progress !== null ? `${label} ${Math.round(job.progress * 100)}%` : label;
  });
  const transfer = $derived(
    job?.phase === "downloading" && job.downloaded !== undefined
      ? { downloaded: job.downloaded, total: job.total || null, perSecond: job.speed && job.speed >= 1024 ? job.speed : null }
      : null,
  );
  const remaining = $derived(transfer ? formatRemaining(transfer) : "");

  /* Clip Studio always offers its revert button: whether it can run yet is the
     button's own disabled state, and the line under it says what is missing. */

  /* True once the app is ready to run again in this session. */
  const showToolLaunch = $derived(
    app.id === GITHUB_TOOL_ID && creativeState.githubToolReady,
  );
  const toolStatus = $derived(creativeState.githubToolStatus);
  const toolUpdate = $derived(
    app.id === GITHUB_TOOL_ID && toolStatus.installed && toolStatus.updateAvailable,
  );
</script>

<article class="card surface" class:working={!!job}>
  <div class="top">
    <span class="icon">
      {#if app.icon && !iconFailed}
        <img src={app.icon} alt="" width="34" height="34" loading="lazy" onerror={() => (iconFailed = true)} />
      {:else}
        <CategoryIcon size={22} strokeWidth={1.6} />
      {/if}
    </span>
    <div class="chips">
      {#if toolUpdate && !app.disabledReason && toolStatus.latestVersion}
        <Badge tone="info" title="Update available: v{toolStatus.latestVersion}">Update v{toolStatus.latestVersion}</Badge>
      {/if}
      {#if app.disabledReason}
        <Badge tone="warn">Unavailable</Badge>
      {/if}
      <Badge>{app.category[0]?.toUpperCase()}{app.category.slice(1)}</Badge>
    </div>
  </div>

  <h3>{app.name}</h3>
  <p class="desc">{app.description}</p>

  <div class="foot">
    {#if job}
      <div class="progress">
        <div class="readout">
          <span class="status" title={job.note ?? job.file}>{statusText}{job.note ? ` · ${job.note}` : ""}</span>
          {#if remaining}<span class="left">{remaining}</span>{/if}
        </div>
        {#if transfer}<span class="amount" title={job.file}>{formatAmount(transfer)}</span>
        {:else if job.file}<span class="file" title={job.file}>{job.file}</span>{/if}
        <ProgressBar thin value={job.progress} label={statusText ?? app.name} />
      </div>
      <button class="icon-btn" title="Cancel" aria-label="Cancel {app.name}" onclick={() => creativeState.cancel(app)}>
        <X size={16} />
      </button>
    {:else if app.disabledReason}
      <button class="btn" disabled title={app.disabledReason}>
        <Wrench size={14} />
        Disabled until rebuilt
      </button>
    {:else if showToolLaunch}
      {#if toolUpdate}
        <!-- Update available: primary action performs update, secondary runs installed version -->
        <button
          class="btn primary"
          onclick={() => creativeState.requestInstall(app)}
          title="Update the app to v{toolStatus.latestVersion}"
        >
          <Sparkles size={14} />
          Update to v{toolStatus.latestVersion}
        </button>
        <button
          class="icon-btn"
          title="Run installed v{toolStatus.installedVersion}"
          aria-label="{app.name} v{toolStatus.installedVersion} is ready to run"
          onclick={() => creativeState.launchGithubTool()}
        >
          <Play size={14} />
        </button>
      {:else}
        <!-- Up to date: launch directly, with installed version tag and rebuild icon -->
        <button class="btn" onclick={() => creativeState.launchGithubTool()}>
          <Play size={14} />
          Run {app.name}
        </button>
        {#if toolStatus.installedVersion}
          <span class="meta" title="Installed version">v{toolStatus.installedVersion}</span>
        {/if}
        <button
          class="icon-btn"
          title="Download it again and set it up"
          aria-label="Download {app.name} again"
          onclick={() => creativeState.requestInstall(app)}
        >
          <RefreshCcw size={14} />
        </button>
      {/if}
    {:else if app.id === CLIP_STUDIO_ID && creativeState.clipStudioRestoreReady}
      <!-- After the setup has run and its exe has closed, the only action left is
           the revert: the packaged copy is in Downloads, so the download button
           has nothing to add and steps aside. -->
      <button class="btn revert" disabled={!!job} onclick={() => creativeState.swapExe()}>
        <RefreshCcw size={14} />
        Revert exe (v5.1.4)
      </button>
      <span class="meta">After a CELSYS update</span>
    {:else}
      <button class="btn" disabled={!app.configured} onclick={() => creativeState.requestInstall(app)}>
        <Download size={15} />
        {app.actionLabel}
      </button>
      <span class="meta">
        {#if !app.configured}
          No link yet
        {:else if app.sizeHint}
          {formatBytes(app.sizeHint)}
        {/if}
      </span>
    {/if}
  </div>
</article>

<style>
  .card { display: flex; flex-direction: column; gap: 8px; min-width: 0; padding: 16px; transition: border-color var(--dur-fast); }

  .card:hover { border-color: rgb(255 255 255 / 0.12); }

  .card.working { border-color: rgb(var(--accent-rgb) / 0.4); }

  .top { display: flex; align-items: flex-start; justify-content: space-between; gap: 8px; }

  .icon { display: grid; place-items: center; width: 46px; height: 46px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-1); }

  img { border-radius: var(--radius-xs); object-fit: contain; }

  .chips { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 6px; }

  h3 { margin-top: 2px; font-size: var(--fs-lg); }

  .desc { flex: 1; color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .foot { display: flex; align-items: center; gap: 10px; margin-top: 6px; }

  .meta { color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .progress { flex: 1; display: grid; gap: 5px; min-width: 0; }

  .status { overflow: hidden; color: var(--text-2); font-size: var(--fs-sm); white-space: nowrap; text-overflow: ellipsis; font-variant-numeric: tabular-nums; }

  .readout { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; min-width: 0; }

  .left { flex: none; color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }

  .amount { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); white-space: nowrap; text-overflow: ellipsis; font-variant-numeric: tabular-nums; }

  .file { overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); white-space: nowrap; text-overflow: ellipsis; }

  .btn.revert { color: var(--warn); }
</style>
