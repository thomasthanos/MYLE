<script lang="ts">
  import { slide } from "svelte/transition";
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import FolderCode from "@lucide/svelte/icons/folder-code";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import GitCompare from "@lucide/svelte/icons/git-compare";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { SOURCE_ID, type Project } from "./api";
  import { formatBytes, formatDate, ago } from "../../../lib/format";
  import { projectBackupsState as pb } from "./state.svelte";
  import Badge from "../../../lib/components/Badge.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";

  let { project }: { project: Project } = $props();
  let filesOpen = $state(false);

  const health = $derived(pb.health(project));
  const missing = $derived(health === "missing");
  const expanded = $derived(pb.expanded === project.id);
  const failure = $derived(pb.lastFailure(project));
  const backups = $derived(pb.backups[project.id] ?? []);
  const age = $derived(pb.daysSinceBackup(project));
  const change = $derived(pb.changes[project.id]);
  const canShowChanges = $derived(!pb.destinationError);
  const checkingNow = $derived(pb.checking.includes(project.id));
  const changeCount = $derived(change ? change.added + change.modified + change.deleted : 0);
  /** "Changes detected" says more than an age-based "Up to date": it wins. */
  const changed = $derived(change?.state === "changed");
  const showHealth = $derived(!(changed && (health === "ok" || health === "due" || health === "backedUp")));

  /** The badge next to the name: what happened, not just a colour. */
  const badge = $derived.by(() => {
    switch (health) {
      case "missing":
        return { tone: "warn", label: "Folder not found", title: project.sourcePath || "No folder chosen yet" } as const;
      case "failed":
        return { tone: "bad", label: `Last try failed ${ago(failure?.at ?? Date.now())}`, title: failure?.error ?? "The last backup failed" } as const;
      case "cancelled":
        return { tone: "plain", label: `Cancelled ${ago(failure?.at ?? Date.now())}`, title: "The last backup was cancelled" } as const;
      case "never":
        return { tone: "warn", label: "Never backed up", title: "This project has no backup yet" } as const;
      case "unknown":
        return { tone: "plain", label: "Backup status unknown", title: "The existing backup history has not been confirmed" } as const;
      case "backedUp":
        return { tone: "good", label: "Backup found", title: "An existing backup was recognized; its date is not available yet" } as const;
      case "stale":
        return { tone: "warn", label: `${age} days old`, title: "The last backup is a month old or more" } as const;
      default:
        return { tone: "good", label: "Up to date", title: "The last backup was checked and kept" } as const;
    }
  });
</script>

<article class="project surface" class:expanded class:missing class:failed={health === "failed"}>
  <div class="project-main">
    <span class="project-icon {badge.tone}"><FolderCode size={18} /></span>
    <div class="project-text">
      <div class="title-row">
        <strong>{project.name}</strong>
        {#if showHealth}<Badge tone={badge.tone} title={badge.title}>{badge.label}</Badge>{/if}
        {#if checkingNow && !change}
          <Badge>Checking…</Badge>
        {:else if canShowChanges && change?.state === "changed"}
          <button class="changed" title="Show what changed since the last backup" aria-expanded={filesOpen} onclick={() => (filesOpen = !filesOpen)}>
            <Badge tone="warn">{changeCount} {changeCount === 1 ? "change" : "changes"} <ChevronDown size={11} class={filesOpen ? "flip" : ""} /></Badge>
          </button>
        {:else if canShowChanges && change?.state === "upToDate"}
          <Badge tone="good" title={`Same as ${change.backupId ?? "the last backup"}, checked ${ago(change.checkedAt)}${change.unreadable ? `. ${change.unreadable} open ${change.unreadable === 1 ? "file" : "files"} could not be read to compare.` : ""}`}>
            No changes{change.unreadable ? `, ${change.unreadable} in use` : ""}
          </Badge>
        {:else if canShowChanges && change?.state === "unreachable"}
          <Badge title={change.message ?? "The backups folder can't be reached now."}>Backups out of reach</Badge>
        {:else if canShowChanges && change?.state === "error"}
          <Badge title={change.message ?? "The folder could not be checked."}>Could not check</Badge>
        {/if}
        {#if project.appName !== project.name}<Badge title={`Backups are named ${project.appName}_D<day>_V<number>.zip`}>{project.appName}</Badge>{/if}
        {#if project.closeApp}<Badge title="Closed before each backup">Closes {project.closeApp}</Badge>{/if}
      </div>
      <span class="source selectable" title={project.sourcePath}>{project.sourcePath || "No folder chosen"}</span>
      <small>
        {#if project.lastBackup?.kind === "incremental"}
          Last backup <span title={formatDate(project.lastBackup.createdAt)}>{ago(project.lastBackup.createdAt)}</span> · Incremental
          +{project.lastBackup.fileCount.toLocaleString()} {project.lastBackup.fileCount === 1 ? "file" : "files"} (on {project.lastBackup.base ?? "the last full backup"}) ·
          {formatBytes(project.lastBackup.zipSize)}
        {:else if project.lastBackup}
          Last backup <span title={formatDate(project.lastBackup.createdAt)}>{ago(project.lastBackup.createdAt)}</span> · {project.lastBackup.name} ·
          {formatBytes(project.lastBackup.zipSize)} · {project.lastBackup.fileCount.toLocaleString()} files
        {:else if health === "never"}
          No backup from MYLE yet
        {:else if change?.backupId}
          Backup found · {change.backupId}
        {:else}
          Backup history has not been confirmed yet
        {/if}
      </small>
    </div>
    <div class="project-actions">
      {#if missing}
        <button class="btn small primary" disabled={pb.locked} onclick={() => pb.openEditor(project, true)}><FolderSearch size={13} /> Find folder</button>
      {:else}
        <button class="btn small" disabled={pb.locked} onclick={() => pb.backup([project.id])}><CloudUpload size={13} /> Back up</button>
      {/if}
      <button class="btn small ghost" aria-expanded={expanded} onclick={() => pb.toggleBackups(project.id)}>
        <Archive size={13} /> {backups.length ? `${backups.length} backups` : "Backups"}<ChevronDown size={13} class={expanded ? "flip" : ""} />
      </button>
      <button class="icon-btn" title="Open the project folder" aria-label={`Open ${project.name}'s folder`} disabled={missing} onclick={() => pb.open("source", project.id)}><FolderOpen size={15} /></button>
      <button class="icon-btn" title="Edit" aria-label={`Edit ${project.name}`} disabled={pb.locked} onclick={() => pb.openEditor(project)}><Pencil size={14} /></button>
      <button class="icon-btn remove" title="Remove" aria-label={`Remove ${project.name}`} disabled={pb.locked} onclick={() => pb.removeProject(project)}><Trash2 size={14} /></button>
    </div>
  </div>

  {#if filesOpen && change?.state === "changed"}
    <div class="changes" transition:slide={{ duration: 160 }}>
      <p class="muted">Since {change.backupId ?? "the last backup"}: {change.added} new · {change.modified} modified · {change.deleted} deleted</p>
      <ul>
        {#each change.files as f (f.path + f.status)}
          <li class="c-{f.status}"><b>{f.status === "added" ? "+" : f.status === "deleted" ? "−" : "~"}</b><span class="selectable" title={f.path}>{f.path}</span>{#if f.size !== null}<small>{formatBytes(f.size)}</small>{/if}</li>
        {/each}
      </ul>
      {#if changeCount > change.files.length}<p class="muted">…and {changeCount - change.files.length} more</p>{/if}
      <div class="changes-actions">
        <button class="btn small primary" disabled={pb.locked} title="Saves only the changed files when the last full backup allows it, else a full backup" onclick={() => pb.backup([project.id], true)}><CloudUpload size={13} /> Back up changes</button>
      </div>
    </div>
  {/if}

  {#if expanded}
    <div class="backups" transition:slide={{ duration: 160 }}>
      {#if pb.backupsLoading === project.id && !pb.backups[project.id]}
        <Skeleton shape="list" count={2} label="Reading the backups" />
      {:else if pb.backupErrors[project.id]}
        <p class="muted"><CircleAlert size={13} /> Couldn't list backups: {pb.backupErrors[project.id]}</p>
        <button class="btn small" disabled={pb.backupsLoading === project.id} onclick={() => pb.loadBackups(project.id)}><RefreshCw size={13} /> Try again</button>
      {:else if !backups.length}
        <p class="muted">No backups yet in {`${pb.page.backupRoot ?? "the backups folder"}\\${project.appName}`}.</p>
      {:else}
        <div class="backups-head">
          <span>{backups.length} {backups.length === 1 ? "backup" : "backups"} kept</span>
          <span class="spacer"></span>
          <button class="btn small" disabled={pb.picked.length !== 2} title="Tick two backups to compare them" onclick={() => pb.openCompare(project.id, pb.picked[0], pb.picked[1])}>
            <GitCompare size={13} /> Compare selected
          </button>
          <button class="icon-btn" title="Read the list again" aria-label="Read the list again" onclick={() => pb.loadBackups(project.id)}>
            <RefreshCw size={13} class={pb.backupsLoading === project.id ? "spin" : ""} />
          </button>
          <button class="btn small" disabled={pb.locked} title="Puts the project as last backed up (with its increments) into an empty folder, checking every file" onclick={() => pb.restore(project)}>
            {#if pb.busy === "restore"}<LoaderCircle size={13} class="spin" /> Restoring…{:else}<ArchiveRestore size={13} /> Restore to folder…{/if}
          </button>
          <button class="icon-btn" title="Open in Explorer" aria-label="Open the project's backups folder" onclick={() => pb.open("backups", project.id)}><FolderOpen size={14} /></button>
        </div>
        <ul class="backup-rows">
          {#each backups as backup (backup.id)}
            <li class:broken={backup.broken}>
              <input class="check" type="checkbox" aria-label={`Select ${backup.name}`} disabled={backup.broken} checked={pb.picked.includes(backup.id)} onchange={() => pb.togglePick(backup.id)} />
              <span class="backup-name selectable">{backup.name}</span>
              <span class="backup-meta">{backup.monthFolder}</span>
              {#if backup.kind === "folder"}<Badge>Folder</Badge>{/if}
              {#if backup.broken}<Badge tone="warn" title="Too small to be a zip: a copy that never finished">Broken</Badge>{/if}
              <span class="backup-meta right">{backup.size !== null ? formatBytes(backup.size) : ""}</span>
              <span class="backup-meta date">{backup.modified ? formatDate(backup.modified) : ""}</span>
              <button class="btn small ghost" disabled={backup.broken || missing} title="Compare this backup with the project folder as it is now" onclick={() => pb.openCompare(project.id, backup.id, SOURCE_ID)}>
                <GitCompare size={13} /> With folder
              </button>
              <button class="icon-btn" title="Show in Explorer" aria-label={`Show ${backup.name} in Explorer`} onclick={() => pb.open("backups", project.id, backup.id)}><FolderOpen size={13} /></button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</article>

<style>
  .project { display: grid; padding: 11px 12px; transition: border-color var(--dur-fast); }
  .project.missing { border-color: color-mix(in srgb, var(--warn) 16%, transparent); }
  .project.failed { border-color: color-mix(in srgb, var(--danger) 18%, transparent); }
  .project-main { display: flex; align-items: center; gap: 11px; min-width: 0; }
  .project-icon { display: grid; place-items: center; flex: none; width: 36px; height: 36px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: rgb(var(--accent-soft-rgb) / 0.8); }
  .project-icon.warn { color: var(--warn); }
  .project-icon.bad { color: var(--danger); }
  .project-text { display: grid; flex: 1; gap: 2px; min-width: 0; }
  .title-row { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; min-width: 0; }
  .title-row strong { font-size: var(--fs-md); }
  .changed { border-radius: var(--radius-xs); }
  .changed :global(svg) { margin-left: 2px; vertical-align: -1px; }
  .source { overflow: hidden; color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); white-space: nowrap; text-overflow: ellipsis; }
  .project-text small { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); white-space: nowrap; text-overflow: ellipsis; }
  .project-actions { display: flex; align-items: center; flex-wrap: wrap; justify-content: flex-end; gap: 5px; }
  .project-actions :global(.flip) { transform: rotate(180deg); }
  .remove { color: color-mix(in srgb, var(--danger) 68%, transparent); }
  .backups { display: grid; gap: 7px; margin-top: 10px; padding-top: 10px; border-top: 1px solid rgb(255 255 255 / 0.055); }
  .backups-head { display: flex; align-items: center; gap: 6px; color: var(--text-3); font-size: var(--fs-xs); }
  .spacer { flex: 1; }
  .muted { display: flex; align-items: center; gap: 6px; color: var(--text-3); font-size: var(--fs-sm); }
  .backup-rows { display: grid; gap: 3px; max-height: 320px; margin: 0; padding: 0; overflow: auto; list-style: none; }
  .backup-rows li { display: flex; align-items: center; gap: 8px; min-width: 0; padding: 4px 6px; border-radius: var(--radius-xs); background: rgb(0 0 0 / 0.1); font-size: var(--fs-sm); }
  .backup-rows li.broken { opacity: 0.65; }
  .backup-name { min-width: 0; overflow: hidden; color: var(--text-1); font-family: var(--font-mono); font-size: var(--fs-xs); white-space: nowrap; text-overflow: ellipsis; }
  .backup-meta { color: var(--text-3); font-size: var(--fs-xs); white-space: nowrap; }
  .backup-meta.right { margin-left: auto; font-variant-numeric: tabular-nums; }
  .changes { display: grid; gap: 4px; margin-top: 8px; padding: 8px 10px; border-top: 1px solid var(--btn-border); }
  .changes ul { display: grid; max-height: 220px; margin: 0; padding: 0; overflow: auto; list-style: none; font-size: var(--fs-sm); }
  .changes-actions { display: flex; justify-content: flex-end; padding-top: 4px; }
  .changes li { display: grid; grid-template-columns: 14px minmax(0, 1fr) auto; gap: 6px; padding: 1px 0; }
  .changes li span { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .changes small { color: var(--text-3); }
  .c-added b { color: var(--ok); }
  .c-modified b { color: var(--warn); }
  .c-deleted b { color: var(--danger); }
  @container (max-width: 760px) {
    .project-main { flex-wrap: wrap; }
    .project-actions { width: 100%; justify-content: flex-start; }
    .backup-meta.date { display: none; }
  }
  @container (max-width: 470px) { .backup-meta { display: none; } }
</style>
