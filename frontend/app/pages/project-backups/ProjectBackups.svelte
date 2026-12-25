<script lang="ts">
  import { onMount } from "svelte";
  import { slide } from "svelte/transition";
  import Check from "@lucide/svelte/icons/check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import Download from "@lucide/svelte/icons/download";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FolderCode from "@lucide/svelte/icons/folder-code";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import ListFilter from "@lucide/svelte/icons/list-filter";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import SearchX from "@lucide/svelte/icons/search-x";
  import X from "@lucide/svelte/icons/x";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Facts, { type Fact } from "../../../lib/components/Facts.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import CloudLogo from "../../../lib/components/CloudLogo.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { readFlag, writeFlag } from "../../../lib/storage";
  import ComparePanel from "./ComparePanel.svelte";
  import ExclusionsPanel from "./ExclusionsPanel.svelte";
  import ProjectEditor from "./ProjectEditor.svelte";
  import RelocateModal from "./RelocateModal.svelte";
  import ProjectRow from "./ProjectRow.svelte";
  import type { BackupProvider, ProjectResult } from "./api";
  import {
    projectBackupsState as pb,
    providerNames,
    samePath,
    stageHints,
    stageLabels,
    stageStep,
    type Group,
  } from "./state.svelte";
  import { ago, formatBytes, formatDuration, formatRelative } from "../../../lib/format";

  onMount(() => {
    void pb.init().then(() => pb.showChanges());
    const timer = setInterval(() => (pb.clock = Date.now()), 30_000);
    return () => clearInterval(timer);
  });

  const GUIDE_KEY = "myle.projectBackups.guideHidden";
  let guideHidden = $state(readFlag(GUIDE_KEY, false));
  const hasDestination = $derived(!!pb.provider && !!pb.page.settings.cloudFolder);
  const hasBackup = $derived(pb.projects.some((project) => !!project.lastBackup));
  /** The list could not be read: that is not the same as having no projects. */
  const unread = $derived(!!pb.error && !pb.loading && !pb.projects.length);
  /** First-run steps, until the first backup is made (or the user hides them). */
  const showGuide = $derived(!pb.loading && !unread && !guideHidden && (!hasDestination || !pb.projects.length || !hasBackup));

  function hideGuide() {
    guideHidden = true;
    writeFlag(GUIDE_KEY, true);
  }

  function focusDestination() {
    const tile = document.querySelector<HTMLButtonElement>(".cloud-tile");
    tile?.scrollIntoView({ behavior: "smooth", block: "center" });
    tile?.focus();
  }

  function reviewExclusions() {
    pb.exclusionsOpen = true;
    requestAnimationFrame(() =>
      document.getElementById("project-backups-exclusions")?.scrollIntoView({ behavior: "smooth", block: "start" }),
    );
  }

  const otherProvider = (provider: BackupProvider | null): BackupProvider =>
    provider === "dropbox" ? "googleDrive" : "dropbox";

  interface FailureAction {
    label: string;
    icon: typeof Play;
    run: () => void;
    primary?: boolean;
  }

  /** What the user can do about a failed backup, by its code. */
  function actionsFor(failure: ProjectResult): FailureAction[] {
    const project = pb.projects.find((item) => item.id === failure.projectId);
    const retry: FailureAction = { label: "Try again", icon: RotateCw, run: () => void pb.retryFailures([failure.projectId]) };
    const provider = pb.provider;
    switch (failure.code) {
      case "SOURCE_MISSING":
        return project ? [{ label: "Find the folder", icon: FolderSearch, run: () => pb.openEditor(project, true), primary: true }] : [];
      case "NO_PROVIDER":
        return [{ label: "Choose where backups go", icon: CloudUpload, run: focusDestination, primary: true }];
      case "DESTINATION_MISSING":
        return [
          { label: "Choose the folder again", icon: FolderSearch, run: () => provider && void pb.useCloud(provider, null), primary: true },
          retry,
        ];
      case "CLOUD_NOT_INSTALLED":
        return [
          {
            label: `Back up to ${providerNames[otherProvider(provider)]}`,
            icon: CloudUpload,
            run: () => chooseTile(otherProvider(provider)),
            primary: true,
          },
          {
            label: "Get Google Drive",
            icon: ExternalLink,
            run: () => void openUrl("https://www.google.com/drive/download/"),
          },
        ];
      case "CLOUD_NOT_READY":
        return [
          ...(provider ? [{ label: `Start ${providerNames[provider]}`, icon: Play, run: () => void pb.startCloud(provider), primary: true }] : []),
          retry,
        ];
      case "APP_STILL_OPEN":
        return [
          { ...retry, primary: true },
          { label: "Close it by force", icon: CircleX, run: () => void pb.retryFailures([failure.projectId], true) },
        ];
      case "NO_FILES":
        return [
          { label: "See what is left out", icon: ListFilter, run: reviewExclusions, primary: true },
          ...(project ? [{ label: "Edit project", icon: Pencil, run: () => pb.openEditor(project) }] : []),
        ];
      case "NAME_TAKEN":
        return [{ ...retry, label: "Back up again", primary: true }];
      default:
        return [retry];
    }
  }

  const step = $derived(pb.operation ? stageStep(pb.operation.stage) : null);
  const providers: BackupProvider[] = ["googleDrive", "dropbox"];
  /** One tile per provider: its folders found on this PC, or a prompt to choose one. */
  const tiles = $derived(providers.map((provider) => ({ provider, folders: pb.page.clouds.filter((cloud) => cloud.provider === provider) })));
  const progress = $derived(pb.operation?.totalBytes ? Math.max(0, Math.min(1, pb.operation.doneBytes / pb.operation.totalBytes)) : null);

  let now = $state(Date.now());
  $effect(() => {
    if (!pb.operation) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  const elapsed = $derived(Math.max(0, Math.round((now - (pb.operation?.startedAt ?? now)) / 1000)));

  function chooseTile(provider: BackupProvider) {
    const folders = pb.page.clouds.filter((cloud) => cloud.provider === provider);
    // A single detected folder is used as is; otherwise the user points at it.
    void pb.useCloud(provider, folders.length === 1 ? folders[0].path : null);
  }

  const inUse = (provider: BackupProvider) => pb.provider === provider && !!pb.page.settings.cloudFolder;
  const projectsOf = (group: Group) => group.projects.map((project) => project.id);
  const summary = $derived(pb.summary);
  const unconfirmedDates = $derived(pb.projects.some((project) => !project.lastBackup && pb.health(project) !== "never"));
  /** The one next step for the whole page, said in a line. */
  const headline = $derived.by(() => {
    if (!pb.projects.length) return "Add your first project folder to start backing up.";
    if (!hasDestination) return "Choose where backups go: Google Drive or Dropbox.";
    if (pb.destinationError) return "Backup checks are waiting for the destination.";
    if (summary.missing) return `${summary.missing} ${summary.missing === 1 ? "folder was" : "folders were"} not found.`;
    if (summary.attention) return `${summary.attention} of ${summary.projects} ${summary.attention === 1 ? "project wants" : "projects want"} a look.`;
    if (pb.changedCount) return `${pb.changedCount} ${pb.changedCount === 1 ? "project has" : "projects have"} changes not backed up yet.`;
    return "Everything is backed up and checked.";
  });

  const checkedTip = $derived(`Looks for changes by itself while MYLE runs, and reminds you every 3 days.${pb.lastChangeCheck ? ` Last full check ${ago(pb.lastChangeCheck)}.` : ""}`);
  const facts = $derived.by((): Fact[] => [
    { label: "Projects", value: String(summary.projects) },
    { label: "Up to date", value: String(summary.ok), tone: summary.ok ? "good" : "off" },
    { label: "Need a look", value: String(summary.attention), tone: summary.attention ? (summary.missing ? "bad" : "warn") : "off" },
    { label: "Latest backups", value: summary.knownSizes ? formatBytes(summary.backupBytes) : "—", title: "Each project's latest zip, together. Older backups are not counted." },
    {
      label: "Last backup",
      value: summary.newest === null ? (unconfirmedDates ? "Not checked" : "Never") : formatRelative(summary.newest),
      title: summary.oldest === null ? (unconfirmedDates ? "The dates of the backups that are there have not been read yet" : "No backup yet") : `Longest without one: ${ago(summary.oldest)}`,
    },
    ...(hasDestination ? [{ label: "Kept in", value: pb.page.backupRoot ?? "Backups folder", title: pb.page.backupRoot ?? undefined, mono: true }] : []),
  ]);

  const filters: { id: "all" | Group["key"]; label: string }[] = [
    { id: "all", label: "All" }, { id: "attention", label: "Did not finish" }, { id: "unknown", label: "Not checked" }, { id: "never", label: "Not backed up" },
    { id: "stale", label: "Getting old" }, { id: "ok", label: "Up to date" }, { id: "missing", label: "Folder missing" },
  ];

  /** How many projects each filter would show. */
  const counts = $derived.by(() => {
    const map: Record<string, number> = { all: pb.projects.length };
    for (const group of pb.allGroups) map[group.key] = group.projects.length;
    for (const id of ["never", "stale", "ok", "missing", "attention", "unknown"] as const) map[id] ??= 0;
    return map;
  });

  /** What the list shows: every group, or the one the filter picked. */
  const visibleGroups = $derived(pb.groups);
  const shown = $derived(visibleGroups.reduce((sum, group) => sum + group.projects.length, 0));
</script>

<div class="page-root" inert={!!pb.editor || !!pb.compare || pb.relocateOpen}>
  <PageHeader title="Project Backups" subtitle="Zip your projects into Google Drive or Dropbox, checked before they are kept.">
    {#if !pb.loading && pb.projects.length}<span class="page-status" title={checkedTip}>{headline}</span>{/if}
    <button class="btn" aria-expanded={pb.exclusionsOpen} aria-controls="project-backups-exclusions" onclick={() => (pb.exclusionsOpen = !pb.exclusionsOpen)}>
      <ListFilter size={15} /> What is left out
    </button>
  </PageHeader>

  {#if !pb.loading && pb.projects.length}<Facts {facts} label="Project backup summary" />{/if}

  <section class="destination surface" aria-labelledby="destination-heading">
    <div class="destination-head">
      <h2 class="section-title" id="destination-heading">Back up to {#if !hasDestination}<small>not chosen yet</small>{/if}</h2>
    </div>
    <div class="cloud-list">
      {#each tiles as tile (tile.provider)}
        {@const selected = inUse(tile.provider)}
        <button
          class="cloud-tile" class:found={tile.folders.length > 0} class:in-use={selected} aria-pressed={selected} disabled={pb.locked}
          title={tile.folders.length ? `Backups go to ${tile.folders[0].path}\\Projects Backup` : `${providerNames[tile.provider]} was not found on this PC. Choose its folder.`}
          onclick={() => chooseTile(tile.provider)}
        >
          <span class="cloud-logo"><CloudLogo provider={tile.provider} size={20} /></span>
          <span class="cloud-text">
            <strong>{providerNames[tile.provider]}</strong>
            <small>{#if selected}Selected{:else if tile.folders.length > 1}{tile.folders.length} folders found{:else if tile.folders.length}Found on this PC{:else}Browse…{/if}</small>
          </span>
          {#if selected}<Check size={14} class="cloud-check" />{/if}
        </button>
      {/each}
    </div>
    {#each tiles as tile (tile.provider)}
      {#if tile.folders.length > 1}
        <div class="folder-choices" aria-label={`${providerNames[tile.provider]} folders`}>
          {#each tile.folders as folder (folder.path)}
            {@const current = !!pb.page.settings.cloudFolder && samePath(folder.path, pb.page.settings.cloudFolder)}
            <button class="chip" class:active={current} disabled={pb.locked} title={folder.path} onclick={() => pb.useCloud(tile.provider, folder.path)}>
              {folder.label || providerNames[tile.provider]} · {folder.path}
            </button>
          {/each}
          <button class="chip" disabled={pb.locked} onclick={() => pb.useCloud(tile.provider, null)}>Other folder…</button>
        </div>
      {/if}
    {/each}
    {#if hasDestination && pb.page.driveStarting}
      <Banner>Waiting for Google Drive to start…</Banner>
    {:else if hasDestination && pb.destinationError}
      {@const provider = pb.provider}
      <Banner tone="warn" title="The backups folder is out of reach">
        <span class="selectable">{pb.destinationError}</span>
        {#snippet actions()}
          {#if provider}<button type="button" class="btn small" disabled={pb.locked} onclick={() => pb.startCloud(provider)}><Play size={13} /> Start {providerNames[provider]}</button>{/if}
          <button type="button" class="btn small" disabled={pb.locked || pb.checking.length > 0} onclick={() => pb.recheckDestination()}>Try again</button>
        {/snippet}
      </Banner>
    {/if}
  </section>

  {#if pb.exclusionsOpen}
    <div id="project-backups-exclusions" transition:slide={{ duration: 190 }}><ExclusionsPanel /></div>
  {/if}

  <div class="messages">
    {#if pb.error}
      <Banner tone="bad">
        {pb.error}
        {#snippet actions()}<button class="btn small" onclick={() => pb.refresh()}>Try again</button>{/snippet}
      </Banner>
    {/if}
    {#if pb.failures.length}
      <Banner tone="warn" title="{pb.failures.length} {pb.failures.length === 1 ? "project was" : "projects were"} not backed up" ondismiss={() => pb.dismissFailures()}>
        <ul class="failures">
          {#each pb.failures as failure (failure.projectId)}
            {@const project = pb.projects.find((item) => item.id === failure.projectId)}
            <li>
              <b>{project?.name ?? failure.name}</b>
              <span class="selectable">{failure.error}</span>
              <span class="failure-actions">
                {#each actionsFor(failure) as action (action.label)}
                  <button class="btn small" class:primary={action.primary} disabled={pb.locked} onclick={action.run}><action.icon size={13} /> {action.label}</button>
                {/each}
              </span>
            </li>
          {/each}
        </ul>
        {#snippet actions()}
          {#if pb.failures.length > 1}<button class="btn small" disabled={pb.locked} onclick={() => pb.retryFailures()}><RotateCw size={13} /> Try all again</button>{/if}
        {/snippet}
      </Banner>
    {/if}
  </div>

  {#if showGuide}
    <section class="guide surface" aria-labelledby="guide-heading" out:slide={{ duration: 160 }}>
      <div class="guide-head">
        <h2 class="section-title" id="guide-heading">Three steps to the first backup</h2>
        <button class="icon-btn" title="Hide these steps" aria-label="Hide the getting started steps" onclick={hideGuide}><X size={14} /></button>
      </div>
      <ol>
        <li class:done={hasDestination}>
          <span class="step-mark">{#if hasDestination}<Check size={12} />{:else}1{/if}</span>
          <span class="step-text">
            <strong>Choose where backups go</strong>
            <small>{hasDestination ? `Backups go to ${pb.page.backupRoot ?? "your cloud folder"}.` : "Pick Google Drive or Dropbox above. Google Drive is started for you when a backup begins."}</small>
          </span>
          {#if !hasDestination}<button class="btn small" onclick={focusDestination}>Choose</button>{/if}
        </li>
        <li class:done={pb.projects.length > 0}>
          <span class="step-mark">{#if pb.projects.length}<Check size={12} />{:else}2{/if}</span>
          <span class="step-text">
            <strong>Add a project folder</strong>
            <small>Build output, dependencies and caches (node_modules, target, .venv, bin/obj and more) are left out by themselves; .env files are kept.</small>
          </span>
          {#if !pb.projects.length}
            <button class="btn small" disabled={pb.locked} title="Brings in the projects of the Backup Projects app" onclick={() => pb.importProjects()}><Download size={13} /> Import</button>
            <button class="btn small" disabled={pb.locked} onclick={() => pb.openEditor(null)}><Plus size={13} /> Add</button>
          {/if}
        </li>
        <li class:done={hasBackup}>
          <span class="step-mark">{#if hasBackup}<Check size={12} />{:else}3{/if}</span>
          <span class="step-text">
            <strong>Back up</strong>
            <small>Each zip is checked twice (after zipping and after the copy) before it is kept. Compare any two backups later.</small>
          </span>
          {#if hasDestination && pb.projects.length && !hasBackup}
            <button class="btn small primary" disabled={pb.locked} onclick={() => pb.backup(pb.projects.map((project) => project.id))}><CloudUpload size={13} /> Back up now</button>
          {/if}
        </li>
      </ol>
    </section>
  {/if}

  <section class="projects" aria-label="Projects">
    <div class="toolbar">
      <button class="btn primary" disabled={pb.locked || !pb.projects.length}
        title={pb.query && pb.filtered.length !== pb.projects.length ? "Backs up every project, also those hidden by the search" : undefined}
        onclick={() => pb.backup(pb.projects.map((project) => project.id))}>
        <CloudUpload size={15} /> Back up all
      </button>
      <button class="btn" disabled={pb.locked || !pb.changedIds.length} title="Backs up only the projects whose folders changed, saving only their changed files where the last full backup allows it" onclick={() => pb.backup(pb.changedIds, true)}>
        <CloudUpload size={15} /> Back up changed{pb.changedIds.length ? ` (${pb.changedIds.length})` : ""}
      </button>
          <button class="icon-btn" title="Check every project folder for changes now" aria-label="Check for changes" disabled={pb.locked || pb.checking.length > 0} onclick={() => pb.recheckDestination()}>
        <RefreshCw size={14} class={pb.checking.length ? "spin" : ""} />
      </button>
      <button class="btn" disabled={pb.locked} onclick={() => pb.openEditor(null)}><Plus size={15} /> Add project</button>
      <Popover align="start">
        {#snippet trigger({ toggle, open })}<button class="icon-btn" title="More" aria-label="More" aria-haspopup="menu" aria-expanded={open} onclick={toggle}><Ellipsis size={16} /></button>{/snippet}
        {#snippet children({ close })}
          <div class="menu" role="menu">
            <button class="menu-item" role="menuitem" disabled={pb.locked || !pb.projects.length} onclick={() => { close(); pb.openRelocateModal(); }}><FolderSearch size={15} /> Projects moved to another folder…</button>
            <button class="menu-item" role="menuitem" disabled={pb.locked} onclick={() => { close(); void pb.importProjects(); }}><Download size={15} /> Import from Backup Projects…</button>
          </div>
        {/snippet}
      </Popover>
      {#if pb.projects.length > 1}<div class="search"><SearchField main label="Search projects" bind:value={pb.query} /></div>{/if}
    </div>

    {#if pb.projects.length > 1}
      <div class="filters" role="group" aria-label="Show projects by state">
        {#each filters as filter (filter.id)}
          {#if filter.id === "all" || (counts[filter.id] ?? 0) > 0 || pb.filter === filter.id}
            <button class="chip" class:active={pb.filter === filter.id} onclick={() => pb.setFilter(filter.id)}>
              {filter.label}<span class="count">{counts[filter.id] ?? 0}</span>
            </button>
          {/if}
        {/each}
      </div>
    {/if}

    {#if pb.operation}
      {@const operation = pb.operation}
      <div class="operation surface" aria-live="polite">
        <div class="operation-main">
          <span class="operation-text">
            <span class="operation-line">
              <strong>{stageLabels[operation.stage]}</strong>
              {#if operation.projectName}<small class="project-name">{operation.projectName}{operation.total > 1 ? ` · project ${operation.index + 1} of ${operation.total}` : ""}</small>{/if}
              {#if step}<small>step {step.step} of {step.of}</small>{/if}
            </span>
            <small class="hint-line">{operation.note ?? stageHints[operation.stage]}</small>
          </span>
          {#if operation.totalFiles}<span class="numbers">{operation.doneFiles.toLocaleString()} / {operation.totalFiles.toLocaleString()} files</span>{/if}
          {#if operation.totalBytes}
            <span class="numbers">{formatBytes(operation.doneBytes)} / {formatBytes(operation.totalBytes)}{progress !== null ? ` · ${Math.floor(progress * 100)}%` : ""}</span>
          {/if}
          {#if elapsed >= 2}<span class="numbers">{formatDuration(elapsed)}</span>{/if}
          <button class="btn small" disabled={pb.cancelling} onclick={() => pb.cancel()}>{pb.cancelling ? "Cancelling…" : "Cancel"}</button>
        </div>
        <ProgressBar value={progress} label="Backup progress" />
      </div>
    {/if}

    {#if pb.loading}
      <Skeleton shape="list" label="Loading Project Backups" />
    {:else if !pb.projects.length}
      <!-- The steps above say it too, with the same buttons. -->
      {#if !showGuide && !unread}
        <EmptyState icon={FolderCode} title="No projects yet">
          Add a project folder, or bring in the ones you back up with the Backup Projects app.
          {#snippet actions()}
            <button class="btn primary" disabled={pb.locked} onclick={() => pb.openEditor(null)}><Plus size={14} /> Add a project</button>
            <button class="btn" disabled={pb.locked} onclick={() => pb.importProjects()}><Download size={14} /> Import</button>
          {/snippet}
        </EmptyState>
      {/if}
    {:else if !shown}
      <EmptyState icon={SearchX} title={pb.query ? `No project matches “${pb.query}”` : "Nothing in this group right now"}>
        {#snippet actions()}<button class="btn" onclick={() => { pb.query = ""; pb.setFilter("all"); }}>Show all projects</button>{/snippet}
      </EmptyState>
    {:else}
      {#each visibleGroups as group (group.key)}
        <div class="group-head">
          <h3 class="section-title">{group.title} <span class="count">{group.projects.length}</span> <small>{group.note}</small></h3>
          {#if group.key === "missing"}
            <button class="btn small" disabled={pb.locked} onclick={() => pb.openRelocateModal()}>
              <FolderSearch size={13} /> Find missing folders
            </button>
          {:else if group.key === "never" || group.key === "stale" || group.key === "attention"}
            <button class="btn small" disabled={pb.locked} onclick={() => pb.backup(projectsOf(group))}>
              <CloudUpload size={13} /> Back up {group.key === "attention" ? "these" : "all"}
            </button>
          {/if}
        </div>
        {#each group.projects as project (project.id)}
          <ProjectRow {project} />
        {/each}
      {/each}
    {/if}
  </section>
</div>

{#if pb.editor}<ProjectEditor />{/if}
{#if pb.compare}<ComparePanel />{/if}
{#if pb.relocateOpen}<RelocateModal />{/if}

<style>
  .page-root { container-type: inline-size; }

  .destination,
  .guide { display: grid; gap: 10px; margin-bottom: 14px; padding: 13px 16px 15px; }

  .destination .section-title,
  .guide .section-title,
  .group-head .section-title { margin: 0; }

  .cloud-list { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }

  /* A choice of two: the chosen one is pressed in. */
  .cloud-tile { display: flex; align-items: center; gap: 11px; min-width: 0; padding: 9px 13px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); background: var(--btn-fill); box-shadow: var(--btn-sheen); text-align: left; transition: background var(--dur-fast), border-color var(--dur-fast), box-shadow var(--dur-fast); }

  .cloud-tile:hover:not(:disabled, .in-use) { background: var(--btn-fill-hover); }

  .cloud-tile.in-use { border-color: color-mix(in srgb, var(--ok) 34%, transparent); background: var(--well); box-shadow: var(--sunk); }

  .cloud-tile:disabled { opacity: 0.6; }

  .cloud-logo { display: grid; flex: none; place-items: center; }

  .cloud-tile:not(.found, .in-use) .cloud-logo { opacity: 0.65; }

  .cloud-text { display: grid; flex: 1; min-width: 0; }

  .cloud-text strong { overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .cloud-text small { color: var(--text-3); font-size: var(--fs-sm); }

  .cloud-tile :global(.cloud-check) { flex: none; color: var(--ok); }

  .folder-choices { display: flex; flex-wrap: wrap; gap: 6px; }

  .messages { display: grid; gap: 10px; margin-bottom: 14px; }

  .messages:not(:has(*)) { display: none; }

  .failures { display: grid; gap: 10px; margin: 4px 0 0; padding: 0; list-style: none; }

  .failures li { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; font-size: var(--fs-sm); line-height: 1.45; }

  .failures li b { color: var(--text-1); }

  .failures li span { overflow-wrap: anywhere; }

  .failure-actions { display: inline-flex; flex-basis: 100%; flex-wrap: wrap; gap: 6px; }

  .guide-head { display: flex; align-items: center; justify-content: space-between; gap: 10px; }

  .guide ol { display: grid; gap: 6px; margin: 0; padding: 0; list-style: none; }

  .guide li { display: flex; align-items: center; gap: 11px; min-width: 0; padding: 7px 0; }

  .guide li + li { border-top: 1px solid var(--line); }

  .guide li.done { opacity: 0.6; }

  .step-mark { display: grid; flex: none; place-items: center; width: 24px; height: 24px; border-radius: 50%; background: var(--well); box-shadow: var(--sunk); font-size: var(--fs-sm); font-weight: 700; }

  .guide li.done .step-mark { color: var(--ok); }

  .step-text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .step-text strong { font-size: var(--fs-md); }

  .step-text small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; }

  .projects { display: grid; gap: 8px; }

  .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .search { display: flex; flex: 1 1 220px; max-width: 420px; margin-left: auto; }

  .filters { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 4px; }

  .group-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; min-height: var(--btn-h-small); margin-top: 10px; }

  .operation { display: grid; gap: 10px; margin: 4px 0; padding: 12px 16px 14px; }

  .operation-main { display: flex; align-items: center; gap: 14px; min-width: 0; }

  .operation-text { display: grid; flex: 1; gap: 2px; min-width: 0; }

  .operation-line { display: flex; flex-wrap: wrap; align-items: baseline; gap: 8px; min-width: 0; }

  .operation-text strong { font-size: var(--fs-md); white-space: nowrap; }

  .operation-text small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .numbers { color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; white-space: nowrap; }

  @container (max-width: 620px) {
    .cloud-list { grid-template-columns: minmax(0, 1fr); }
    .operation-main { flex-wrap: wrap; }
  }
</style>
