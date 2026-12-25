<script lang="ts">
  import { onMount } from "svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import ChartPie from "@lucide/svelte/icons/chart-pie";
  import Check from "@lucide/svelte/icons/check";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Columns2 from "@lucide/svelte/icons/columns-2";
  import Files from "@lucide/svelte/icons/files";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderTreeIcon from "@lucide/svelte/icons/folder-tree";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import Info from "@lucide/svelte/icons/info";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import List from "@lucide/svelte/icons/list";
  import Network from "@lucide/svelte/icons/network";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Usb from "@lucide/svelte/icons/usb";
  import X from "@lucide/svelte/icons/x";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { deletionShare, formatSize, sizeOf, type Drive } from "./api";
  import FileTypes from "./FileTypes.svelte";
  import FolderTree from "./FolderTree.svelte";
  import LargestFiles from "./LargestFiles.svelte";
  import { diskState as d, type View } from "./state.svelte";
  import Treemap from "./Treemap.svelte";
  import CloudStorage from "./cloud-storage/CloudStorage.svelte";

  let { active = true }: { active?: boolean } = $props();

  onMount(() => {
    d.opened();
    void d.load();
    return () => d.leave();
  });

  let layoutMode = $state<"split" | "treemap" | "list">("split");
  let showDrives = $state(false);
  /* Closed from the press of Scan on, so the page does not open and close again around the results. */
  const drivesExpanded = $derived(showDrives || (!d.done && d.phase !== "scanning"));
  const deletingShare = $derived(deletionShare(d.deleting));

  const tabs: { id: View; label: string; icon: typeof Files }[] = [
    { id: "folders", label: "Folders", icon: FolderTreeIcon },
    { id: "files", label: "Largest files", icon: Files },
    { id: "types", label: "File types", icon: ChartPie },
  ];

  const PERMISSIONS = [
    { id: "admin", label: "Fast, as administrator", title: "Reads the drive's file table. Windows asks for approval." },
    { id: "standard", label: "Folder by folder", title: "Needs no approval, and takes longer" },
  ] as const;
  const SIZES = [
    { id: "size", label: "Size", title: "How long the files are" },
    { id: "alloc", label: "Size on disk", title: "What they take on the drive" },
  ] as const;
  const LAYOUTS = [
    { id: "split", label: "List and map", icon: Columns2, bare: true },
    { id: "treemap", label: "Only the map", icon: LayoutGrid, bare: true },
    { id: "list", label: "Only the list", icon: List, bare: true },
  ] as const;

  const scanning = $derived(d.phase === "scanning");
  const drivePicked = $derived(!!d.targetDrive);
  const folderPicked = $derived(!!d.target && !drivePicked);
  const modeLabel = $derived(d.sizeMode === "alloc" ? "on disk" : "in size");
  const currentCrumb = $derived(d.trail.length ? d.trail[d.trail.length - 1] : null);

  function driveIcon(drive: Drive) {
    return drive.kind === "removable" ? Usb : drive.kind === "network" ? Network : HardDrive;
  }

  function driveTitle(drive: Drive): string {
    const used = drive.total - drive.free;
    return `${drive.letter}: ${drive.label || "Local Disk"} (${drive.filesystem})\n${formatSize(used)} used · ${formatSize(drive.free)} free of ${formatSize(drive.total)}`;
  }

  /** Backspace or Alt+← goes one folder up in the treemap, unless typing. */
  function onKeydown(e: KeyboardEvent) {
    if (!active || d.phase !== "ready" || e.defaultPrevented) return;
    const typing = e.target instanceof HTMLElement && e.target.closest("input, textarea, [contenteditable='true']");
    if (typing || document.querySelector('[aria-modal="true"]:not(dialog), dialog[open]')) return;
    if (e.key === "Backspace" || (e.altKey && e.key === "ArrowLeft")) {
      e.preventDefault();
      d.zoomOut();
    }
  }

  function seconds(ms: number): string {
    return ms < 10_000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms / 1000)} s`;
  }
</script>

<svelte:window onkeydown={onKeydown} />

<section class="scan-picker surface" class:compact={!drivesExpanded} aria-label="Scan target">
  <header class="picker-header">
    <div class="picker-title-area">
      <span class="picker-symbol"><HardDrive size={19} /></span>
      <div class="picker-copy"><h2>Scan target</h2><p title={drivesExpanded ? undefined : d.target}>{(!drivesExpanded && d.target) || "Choose a drive or a folder."}</p></div>
      {#if d.done}
        <button type="button" class="btn ghost small drive-toggle" aria-expanded={drivesExpanded} aria-controls="da-drive-grid" onclick={() => showDrives = !showDrives}>
          {drivesExpanded ? "Hide drives" : "Change drive"}
        </button>
      {/if}
      {#if folderPicked && drivesExpanded}
        <div class="folder-badge" title={d.target ?? ""}>
          <FolderOpen size={13} />
          <span class="folder-path">{d.target}</span>
          <button
            type="button"
            class="folder-clear-btn"
            disabled={d.busy || !d.drives.length}
            aria-label="Reset to system drive"
            title="Reset to system drive"
            onclick={() => {
              const sys = d.drives.find((drive) => drive.system) ?? d.drives[0];
              if (sys) d.choose(sys.root);
            }}
          ><X size={12} /></button>
        </div>
      {/if}
    </div>

    <div class="picker-actions-bar">
      {#if d.targetDrive?.mftPossible}
        <Tabs small tabs={PERMISSIONS} value={d.fast ? "admin" : "standard"} label="How to scan" disabled={d.busy} onchange={(id) => d.setFast(id === "admin")} />
      {/if}

      <button type="button" class="btn" disabled={d.busy} onclick={() => d.pickFolder()} title="Choose a specific folder to scan">
        <FolderOpen size={14} /><span>Folder…</span>
      </button>

      {#if scanning}
        <button type="button" class="btn danger" onclick={() => d.cancel()}>
          <X size={14} /> Cancel
        </button>
      {:else}
        <button
          type="button"
          class="btn primary"
          disabled={!d.target || d.busy}
          title={d.fastScan ? "Windows will ask for administrator approval to read the NTFS file table" : "Scan folder by folder without administrator approval"}
          onclick={() => { showDrives = false; void d.scan(); }}
        >
          {#if d.fastScan}<ShieldCheck size={15} />{:else}<HardDrive size={15} />{/if}
          {d.targetDrive ? `Scan ${d.targetDrive.letter}:` : folderPicked ? "Scan the folder" : "Scan"}
        </button>
      {/if}
    </div>
  </header>

  <div id="da-drive-grid" class="drive-grid" class:collapsed={!drivesExpanded} role="group" aria-label="Available storage drives">
    {#if d.drivesError}
      <div class="whole">
        <Banner tone="bad" title="The drives could not be read">
          {d.drivesError}
          {#snippet actions()}<button type="button" class="btn small" onclick={() => void d.load()}>Try again</button>{/snippet}
        </Banner>
      </div>
    {:else if !d.drives.length}
      <div class="whole">
        {#if d.drivesRead}<p class="no-drives">Windows shows no drive here. Folder… scans any folder it can open.</p>{:else}<Skeleton shape="cards" count={3} label="Looking for drives" />{/if}
      </div>
    {/if}
    {#each d.drives as drive (drive.root)}
      {@const usedRatio = drive.total ? (drive.total - drive.free) / drive.total : 0}
      {@const pct = Math.round(usedRatio * 100)}
      {@const Icon = driveIcon(drive)}
      {@const isSelected = d.target?.toLowerCase() === drive.root.toLowerCase()}
      <button
        type="button"
        class="drive-card"
        class:selected={isSelected}
        class:scanning-this={isSelected && scanning}
        aria-pressed={isSelected}
        disabled={d.busy && !isSelected}
        title={driveTitle(drive)}
        onclick={() => { if (!d.busy) d.choose(drive.root); }}
        ondblclick={() => {
          if (!d.busy) {
            d.choose(drive.root);
            void d.scan();
          }
        }}
      >
        <div class="card-main">
          <span class="drive-icon-pill">{drive.letter}<small>:</small></span>
          <div class="drive-naming">
            <span class="drive-id">{drive.label || "Local Disk"}</span>
            <span class="drive-fs"><Icon size={12} />{drive.filesystem}</span>
          </div>
          <span class="drive-selection" aria-hidden="true">{#if isSelected}<Check size={12} />{/if}</span>
        </div>
        <div class="card-usage">
          <div class="usage-numbers"><strong>{formatSize(drive.free)}</strong><span>free</span></div>
          <span class="usage-total">of {formatSize(drive.total)}</span>
        </div>
        <div class="usage-meter">
          <div class="meter-bar" aria-hidden="true">
            <div class="meter-fill" class:critical={usedRatio > 0.9} class:warning={usedRatio > 0.75 && usedRatio <= 0.9} style:width="{usedRatio * 100}%"></div>
          </div>
          <span class="usage-pct" class:capacity-alert={pct > 90}>{pct}% used</span>
        </div>
      </button>
    {/each}
  </div>
</section>

{#if d.error && d.phase === "idle"}
  <div class="message">
    <Banner tone="bad">
      {d.error}
      {#snippet actions()}<button type="button" class="btn small" disabled={!d.target} onclick={() => void d.scan()}>Try again</button>{/snippet}
    </Banner>
  </div>
{/if}

{#if scanning && d.progress}
  <section class="scanning surface" aria-live="polite">
    {#if d.progress.phase === "approval"}
      <p class="phase"><ShieldCheck size={16} /> Waiting for administrator approval…</p>
      <ProgressBar value={null} label="Waiting for approval" />
      <p class="note">Approve the Windows prompt so MYLE can read the drive's file table. Decline it and the drive is scanned folder by folder instead.</p>
    {:else if d.progress.phase === "table"}
      <p class="phase"><ShieldCheck size={16} /> Reading the file table of {d.targetDrive?.letter ?? ""}:…</p>
      <ProgressBar value={null} label="Reading the file table" />
      <p class="note">Only the file table is read: no file is opened, and cloud files are never downloaded.</p>
    {:else}
      <div class="counts">
        <span><strong>{d.progress.files.toLocaleString()}</strong> files</span>
        <span><strong>{d.progress.dirs.toLocaleString()}</strong> folders</span>
        <span><strong>{formatSize(d.sizeMode === "alloc" ? d.progress.alloc : d.progress.bytes)}</strong> {modeLabel}</span>
      </div>
      <ProgressBar value={d.scanShare} label="Scan progress" />
      {#if d.progress.phase === "build"}
        <p class="current">Putting the folders together…</p>
      {:else}
        <p class="current" title={d.progress.current}>Reading {d.progress.current}</p>
        <p class="note">Only folder listings are read: no file is opened, and cloud files are never downloaded.</p>
      {/if}
    {/if}
  </section>
{:else if d.done}
  {#if d.phase === "deleting" && d.deleting}
    <section class="scanning surface" aria-live="polite">
      <div class="counts"><span>{d.deletingPermanently ? "Deleting permanently" : "Moving to the Recycle Bin"} · {Math.min(d.deleting.done + 1, d.deleting.total)} of {d.deleting.total}</span><em>{d.deleting.current}</em><span class="deletion-percent">{deletingShare === null ? "Working…" : `${Math.round(deletingShare * 100)}%`}</span></div>
      <ProgressBar value={deletingShare} label={d.deletingPermanently ? "Deleting permanently" : "Moving to the Recycle Bin"} />
    </section>
  {/if}
  {#if d.skipped.length && d.phase !== "deleting"}
    <section class="skipped surface" aria-label="Items left where they are">
      <div class="skipped-head">
        <CircleAlert size={16} />
        <span>{d.skipped.length === 1 ? "This item could not be removed" : `${d.skipped.length} items could not be removed`}</span>
        <button type="button" class="btn ghost small" onclick={() => d.dismissSkipped()}>Dismiss</button>
      </div>
      <ul>
        {#each d.skipped.slice(0, 50) as item (item.path)}
          <li>
            <div class="skipped-detail">
              <span class="path" title={item.path}>{item.path}</span>
              <span class="why">{item.reason.trim() || "Windows did not provide a reason. Try again, or open this item in File Explorer."}</span>
            </div>
            {#if item.canDeletePermanently}
              <button type="button" class="btn ghost small permanent-delete" disabled={d.busy} onclick={() => d.deletePermanently([item.id])}>
                <Trash2 size={14} /> Delete permanently…
              </button>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  <div class="results">
    <!-- Clean Unified Navigation & View Switcher Bar -->
    <div class="crumbs-bar surface">
      <nav class="crumbs" aria-label="Treemap folder">
        <button
          type="button"
          class="icon-btn back-btn"
          disabled={d.trail.length < 2}
          title="One folder up (Backspace)"
          aria-label="One folder up"
          onclick={() => d.zoomOut()}
        >
          <ArrowUp size={15} />
        </button>
        <ol class="crumb-list">
          {#each d.trail as crumb, index (crumb.id)}
            <li>
              {#if index > 0}<ChevronRight size={12} class="crumb-sep" />{/if}
              <button
                type="button"
                class="crumb-pill"
                aria-current={index === d.trail.length - 1 ? "location" : undefined}
                onclick={() => d.zoomTo(crumb.id)}
              >
                {#if index === 0}
                  <HardDrive size={13} class="crumb-icon" />
                {:else}
                  <Folder size={13} class="crumb-icon" />
                {/if}
                <span>{crumb.name}</span>
              </button>
            </li>
          {/each}
        </ol>
        <div class="crumb-tail">
          <Tabs small tabs={SIZES} value={d.sizeMode} label="Which size" disabled={d.phase === "deleting"} onchange={(id) => d.setSizeMode(id)} />
          <span
            class="crumb-size-pill"
            title={currentCrumb ? `Size: ${formatSize(currentCrumb.size)} · On disk: ${formatSize(currentCrumb.alloc)}` : undefined}
          >
            {formatSize(d.currentSize)} <small class="mode-tag">{modeLabel}</small>
          </span>
          <Tabs small tabs={LAYOUTS} value={layoutMode} label="Layout" onchange={(id) => (layoutMode = id)} />
        </div>
      </nav>
    </div>

    <div class="split mode-{layoutMode}">
      {#if layoutMode !== "treemap"}
        <section class="pane list surface">
          <div class="tabs-row">
            <Tabs small {tabs} value={d.view} label="Results" group="disk" onchange={(id) => d.setView(id)} />
            <button
              type="button"
              class="btn small recycle"
              disabled={!d.selection.size || d.busy}
              title="Move the selected items to the Recycle Bin (Del)"
              aria-label={d.selection.size > 1 ? `Move ${d.selection.size} to Recycle Bin` : "Move to Recycle Bin"}
              onclick={() => d.recycle()}
            >
              <Trash2 size={14} />
              <span class="wide">{d.selection.size > 1 ? `Move ${d.selection.size} to Recycle Bin` : "Move to Recycle Bin"}</span>
              <span class="narrow">Recycle{d.selection.size > 1 ? ` ${d.selection.size}` : ""}</span>
            </button>
          </div>
          <div id="disk-{d.view}-panel" class="panel" role="tabpanel" aria-labelledby="disk-{d.view}-tab">
            {#if d.view === "folders"}
              <FolderTree />
            {:else if d.view === "files"}
              <LargestFiles />
            {:else}
              <FileTypes />
            {/if}
          </div>
        </section>
      {/if}

      {#if layoutMode !== "list"}
        <section class="pane treemap surface" aria-label="Treemap">
          <Treemap />
        </section>
      {/if}
    </div>
  </div>
  <footer class="status">
    {#if d.root}
      <span>{d.root.files.toLocaleString()} files · {d.root.dirs.toLocaleString()} folders · {formatSize(sizeOf(d.root, d.sizeMode))} {modeLabel}</span>
    {/if}
    {#if d.done.method === "mft"}
      <span title="Read straight from the NTFS file table with administrator approval"><ShieldCheck size={13} /> Scanned as administrator in {seconds(d.done.elapsedMs)}</span>
    {:else}
      <span>Scanned folder by folder in {seconds(d.done.elapsedMs)}</span>
    {/if}
    {#if d.done.fallback}
      <span class="warn" title={d.done.fallback}><CircleAlert size={13} /> Could not run as administrator, so it went folder by folder</span>
    {/if}
    {#if d.done.inaccessible}
      <span class="warn" title={[...d.done.inaccessiblePaths, d.done.inaccessible > d.done.inaccessiblePaths.length ? "…" : ""].filter(Boolean).join("\n")}>
        <CircleAlert size={13} />
        {d.done.inaccessible.toLocaleString()} folder{d.done.inaccessible === 1 ? "" : "s"} could not be read
      </span>
    {/if}
    {#if d.done.windowsDrive}
      <span class="hint" title="Windows keeps one copy of many system files under several names (hard links, in WinSxS and System32). Without administrator rights each name counts, so the Windows folder can look bigger than the space it really takes.">
        <Info size={13} /> Hard-linked system files count once per link
      </span>
    {/if}
    {#if d.selection.size}<span class="selected">{d.selection.size.toLocaleString()} selected</span>{/if}
  </footer>
{:else if !scanning}
  <section class="empty surface">
    <EmptyState icon={HardDrive} title="Pick a drive or a folder, then scan it">
      As administrator the whole drive is read in seconds; otherwise folder by folder. Nothing changes until you move something to the Recycle Bin.
    </EmptyState>
  </section>
{/if}

<CloudStorage />

<style>
  .scan-picker { overflow: hidden; flex-shrink: 0; margin-bottom: 12px; }
  .drive-grid.collapsed { display: none; }
  .scan-picker.compact .picker-header { border-bottom-color: transparent; }
  .drive-toggle { white-space: nowrap; }
  .picker-header { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 14px 20px; padding: 16px 18px; border-bottom: 1px solid var(--panel-rim); }
  .picker-title-area { display: flex; align-items: center; flex-wrap: wrap; gap: 11px; min-width: 0; }
  .picker-symbol { display: grid; place-items: center; width: 38px; height: 38px; flex: none; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--icon-neutral); }
  .picker-copy h2 { margin: 0; font-size: var(--fs-lg); line-height: 1.3; font-weight: 700; color: var(--text-1); }
  .picker-copy { min-width: 0; }
  .picker-copy p { overflow: hidden; max-width: min(420px, 40vw); margin: 3px 0 0; white-space: nowrap; text-overflow: ellipsis; font-size: var(--fs-sm); line-height: 1.4; color: var(--text-3); }
  .folder-badge { display: inline-flex; align-items: center; gap: 7px; max-width: 250px; padding: 5px 8px; border-radius: var(--radius-xs); background: var(--selected); color: rgb(var(--accent-soft-rgb)); font-size: var(--fs-sm); }
  .folder-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; direction: rtl; text-align: left; }
  .folder-clear-btn { display: grid; place-items: center; flex: none; width: 20px; height: 20px; padding: 0; border: 0; border-radius: var(--radius-xs); color: var(--text-2); background: transparent; cursor: pointer; }
  .folder-clear-btn:hover:not(:disabled) { background: var(--hover); color: var(--text-1); }
  .picker-actions-bar { display: flex; align-items: center; flex-wrap: wrap; gap: 9px; margin-left: auto; }
  .drive-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 180px), 1fr)); gap: 10px; padding: 16px 18px 18px; }
  .whole { grid-column: 1 / -1; }
  .no-drives { padding: 6px 2px; color: var(--text-3); font-size: var(--fs-sm); }
  .drive-card { position: relative; display: flex; flex-direction: column; gap: 16px; min-width: 0; padding: 15px; border: 1px solid var(--glass-border); border-radius: var(--radius-sm); background: var(--surface-fill); color: var(--text-1); text-align: left; cursor: pointer; box-shadow: var(--surface-depth); transition: border-color var(--dur-fast), background var(--dur-fast), box-shadow var(--dur-fast); }
  .drive-card:hover:not(:disabled) { border-color: rgb(var(--accent-rgb) / 0.55); background: var(--surface-fill); box-shadow: var(--btn-sheen-hover); }
  .drive-card.selected { border-color: rgb(var(--accent-rgb) / 0.85); background: var(--selected); box-shadow: var(--btn-sheen); }
  .drive-card.selected:hover:not(:disabled) { background: var(--selected); box-shadow: var(--btn-sheen-hover); }
  .drive-card:active:not(:disabled), .drive-card.selected:active:not(:disabled) { background-image: var(--control-face-press); box-shadow: var(--btn-sheen-press); }
  .drive-card:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; }
  .drive-card:disabled:not(.selected) { opacity: 0.5; cursor: default; }
  .card-main { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .drive-icon-pill { display: inline-flex; align-items: baseline; justify-content: center; flex: none; width: 36px; height: 36px; padding-top: 5px; border-radius: var(--radius-sm); background: var(--hover); color: var(--text-2); font-size: var(--fs-2xl); font-weight: 700; line-height: 1.1; }
  .drive-icon-pill small { font-size: var(--fs-lg); padding-left: 1px; }
  .selected .drive-icon-pill { background: rgb(var(--accent-rgb) / 0.18); color: rgb(var(--accent-soft-rgb)); }
  .drive-naming { display: flex; flex: 1; flex-direction: column; gap: 4px; min-width: 0; }
  .drive-id { font-size: var(--fs-lg); line-height: 1.2; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .drive-fs { display: inline-flex; align-items: center; gap: 5px; color: var(--text-3); font-size: var(--fs-xs); line-height: 1.1; }
  .drive-selection { display: grid; place-items: center; flex: none; width: 17px; height: 17px; border: 1px solid var(--glass-border); border-radius: 50%; color: transparent; }
  .selected .drive-selection { background: var(--btn-primary); border-color: transparent; color: var(--btn-primary-text); }
  .card-usage { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 3px 8px; font-variant-numeric: tabular-nums; }
  .usage-numbers { display: inline-flex; align-items: baseline; gap: 5px; color: var(--text-3); font-size: var(--fs-sm); }
  .usage-numbers strong { color: var(--text-1); font-size: var(--fs-2xl); line-height: 1.1; font-weight: 700; letter-spacing: -0.02em; }
  .usage-total { color: var(--text-3); font-size: var(--fs-xs); white-space: nowrap; }
  .usage-meter { display: flex; align-items: center; gap: 10px; }
  .meter-bar { flex: 1; height: 5px; border-radius: 99px; background: var(--input-fill); overflow: hidden; }
  .meter-fill { height: 100%; border-radius: inherit; background: var(--accent); transition: width var(--dur-med); }
  .drive-card .meter-fill.warning { background: var(--warn); }
  .drive-card .meter-fill.critical { background: var(--danger); }
  .usage-pct { flex: none; min-width: 48px; font-size: var(--fs-xs); color: var(--text-3); text-align: right; font-variant-numeric: tabular-nums; }
  .usage-pct.capacity-alert { color: var(--danger); }

  .message { margin-bottom: 12px; }
  .scanning { display: grid; gap: 8px; margin-bottom: 12px; padding: 12px; border-radius: var(--radius-sm); animation: fade-in var(--dur-med) var(--ease-out) both; }
  .counts { display: flex; flex-wrap: wrap; align-items: baseline; gap: 6px 18px; color: var(--text-2); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }
  .counts strong { color: var(--text-1); font-size: var(--fs-lg); }
  .counts em { overflow: hidden; color: rgb(var(--accent-soft-rgb)); font-style: normal; white-space: nowrap; text-overflow: ellipsis; }
  .current { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); white-space: nowrap; text-overflow: ellipsis; }
  .phase { display: flex; align-items: center; gap: 8px; color: var(--text-1); font-size: var(--fs-md); font-weight: 600; }
  .phase :global(svg) { color: rgb(var(--accent-soft-rgb)); }
  .note { color: var(--text-3); font-size: var(--fs-sm); }
  .deletion-percent { margin-left: auto; flex-shrink: 0; color: var(--text-2); font-variant-numeric: tabular-nums; }
  .scanning, .status { flex-shrink: 0; }
  .skipped { flex-shrink: 0; margin-bottom: 8px; padding: 12px 14px; font-size: var(--fs-sm); border-radius: var(--radius-sm); border-color: color-mix(in srgb, var(--warn) 35%, transparent); }
  .skipped-head { display: flex; align-items: center; gap: 8px; color: var(--text-2); }
  .skipped-head :global(svg) { flex-shrink: 0; color: var(--warn); }
  .skipped-head > button { margin-left: auto; }
  .skipped ul { margin: 10px 0 0; padding: 0; list-style: none; display: grid; gap: 10px; max-height: 240px; overflow: auto; }
  .skipped li { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 18px; padding-top: 10px; border-top: 1px solid var(--glass-border); }
  .skipped-detail { flex: 1 1 300px; min-width: 0; display: grid; gap: 5px; }
  .skipped .path { color: var(--text-1); overflow-wrap: anywhere; }
  .skipped .why { color: var(--text-2); line-height: 1.5; }
  .permanent-delete { color: var(--danger); border: 1px solid color-mix(in srgb, var(--danger) 40%, transparent); }
  .permanent-delete:hover { background: color-mix(in srgb, var(--danger) 12%, transparent); }

  .results { display: flex; flex-direction: column; gap: 12px; --room: clamp(350px, 50vh, 480px); flex: 1 0 var(--room); min-height: var(--room); }
  .crumbs-bar { padding: 6px 8px 6px 10px; }
  .crumbs {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .back-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: var(--radius-xs);
    border: none;
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
    flex-shrink: 0;
  }
  .back-btn:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text-1);
  }
  .back-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }
  .crumb-list {
    display: flex;
    align-items: center;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
    overflow-x: auto;
    scrollbar-width: none;
    min-width: 0;
  }
  .crumb-list::-webkit-scrollbar {
    display: none;
  }
  .crumb-list li {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }
  :global(.crumb-sep) {
    color: var(--text-3);
    opacity: 0.6;
    flex-shrink: 0;
  }
  .crumb-pill {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border-radius: var(--radius-xs);
    border: none;
    background: transparent;
    color: var(--text-2);
    font-size: var(--fs-sm);
    cursor: pointer;
    max-width: 220px;
    transition: background 0.15s, color 0.15s;
  }
  .crumb-pill:hover {
    background: var(--hover);
    color: var(--text-1);
  }
  .crumb-pill[aria-current="location"] {
    background: var(--selected);
    color: var(--text-1);
    font-weight: 600;
  }
  .crumb-pill span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  :global(.crumb-icon) {
    color: rgb(var(--accent-soft-rgb));
    flex-shrink: 0;
  }

  .crumb-tail {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    margin-left: auto;
  }
  .crumb-size-pill { color: var(--text-1); font-size: var(--fs-sm); font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .crumb-size-pill .mode-tag { color: var(--text-3); font-weight: 400; }

  .split { display: grid; gap: 12px; flex: 1; min-height: 0; }
  .split.mode-split { grid-template-columns: minmax(320px, 1fr) minmax(400px, 1.4fr); }
  .split.mode-treemap { grid-template-columns: minmax(0, 1fr); }
  .split.mode-list { grid-template-columns: minmax(0, 1fr); }

  .pane { container: pane / inline-size; display: flex; flex-direction: column; min-height: 0; min-width: 0; overflow: hidden; }
  .tabs-row { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 6px; padding: 8px 10px 6px; border-bottom: 1px solid var(--glass-border); }
  .recycle { margin-left: auto; }
  .recycle .narrow { display: none; }
  @container pane (max-width: 470px) {
    .recycle .wide, .recycle > :global(svg) { display: none; }
    .recycle .narrow { display: inline; }
  }
  .panel { display: flex; flex-direction: column; flex: 1; min-height: 0; }
  .status { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; margin-block: 8px 12px; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
  .status .warn { color: var(--warn); display: inline-flex; align-items: center; gap: 4px; }
  .status .hint { color: var(--text-3); display: inline-flex; align-items: center; gap: 4px; }
  .status .selected { margin-left: auto; color: rgb(var(--accent-soft-rgb)); font-weight: 600; }
  .empty { display: grid; flex: 1; align-content: center; margin-bottom: 12px; }
  /* On a short window the words stay, and the page does not scroll for a picture. */
  @media (max-height: 760px) {
    .empty > :global(.empty) { min-height: 0; padding-block: 18px; }
    .empty :global(.icon) { display: none; }
  }

  @media (max-width: 1050px) {
    .split.mode-split { grid-template-columns: minmax(0, 1fr); flex: none; }
    .split.mode-split > .pane { min-height: 420px; }
  }

  @media (max-width: 768px) {
    .picker-header { padding: 13px; }
    .drive-grid { gap: 9px; padding: 12px; }
    .picker-actions-bar { width: 100%; margin-left: 0; }
    .drive-card { padding: 12px; }
    .usage-numbers strong { font-size: var(--fs-xl); }
  }
</style>
