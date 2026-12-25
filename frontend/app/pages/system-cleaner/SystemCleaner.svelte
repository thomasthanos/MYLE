<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RadarIcon from "@lucide/svelte/icons/radar";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import HeartPulse from "@lucide/svelte/icons/heart-pulse";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { formatRelative } from "../../../lib/format";
  import { formatSize } from "./api";
  import CleanerCard from "./CleanerCard.svelte";
  import CleanOverlay from "./CleanOverlay.svelte";
  import { PageModules } from "../../shell/page-modules.svelte";
  import { cleanerState } from "./state.svelte";
  import { healthActivity } from "./health-activity.svelte";
  import { readJson, writeJson } from "../../../lib/storage";
  import Skeleton from "../../../lib/components/Skeleton.svelte";

  const tools = [
    { id: "cleanup", label: "Cleanup", icon: Sparkles },
    { id: "health", label: "Software Health", icon: HeartPulse },
    { id: "disk", label: "Disk Analyzer", icon: HardDrive },
  ] as const;
  type Tool = (typeof tools)[number]["id"];
  const TAB_KEY = "myle.system-cleaner.tab";
  let tab = $state<Tool>(readJson(TAB_KEY, "cleanup", (v) => tools.some((t) => t.id === v)));
  const panels = new PageModules();
  let healthOpened = $state(false);
  let diskOpened = $state(false);
  let previewTimer: ReturnType<typeof setTimeout>;
  let scanButton = $state<HTMLButtonElement>();
  let toolbar: HTMLElement;

  function loadPanel(id: Tool) {
    if (id === "health") return panels.load(id, () => import("./SoftwareHealth.svelte"));
    if (id === "disk") return panels.load(id, () => import("../disk-analyzer/DiskAnalyzer.svelte"));
  }

  function previewPanel(id: Tool | null) {
    clearTimeout(previewTimer);
    if (id) previewTimer = setTimeout(() => void loadPanel(id), 120);
  }

  onDestroy(() => clearTimeout(previewTimer));
  $effect(() => {
    const active = tab;
    if (active === "health") healthOpened = true;
    if (active === "disk") diskOpened = true;
    untrack(() => void loadPanel(active));
  });

  function selectTab(id: Tool) {
    tab = id;
    writeJson(TAB_KEY, id);
  }

  const locked = $derived(cleanerState.busy || healthActivity.busy || healthActivity.scanning);
  const showCleanup = $derived(cleanerState.phase === "cleaning" || cleanerState.celebration !== null);

  onMount(() => void cleanerState.load(true));

  const lastCleanedLabel = $derived(cleanerState.lastCleaned ? formatRelative(cleanerState.lastCleaned) : "Never");
  const lastCleanedTitle = $derived(cleanerState.lastCleaned ? new Date(cleanerState.lastCleaned).toLocaleString() : "No cleanup yet");
  const selectedCount = $derived(cleanerState.selection.length);

  async function closeCleanup(rescan = false) {
    cleanerState.dismissCelebration();
    await tick();
    if (rescan) {
      toolbar.focus({ preventScroll: true });
      void cleanerState.scan();
    } else if (document.activeElement === document.body) {
      scanButton?.focus({ preventScroll: true });
    }
  }
</script>

<PageHeader title="System Cleaner" subtitle="Clear temporary files, clean software leftovers and see what is filling your drives." />

<div class="tabs"><Tabs tabs={tools} value={tab} label="Cleaner tools" group="cleaner" inert={showCleanup} onchange={selectTab} onnear={previewPanel} /></div>

<div id="cleaner-cleanup-panel" class="tool-panel" role="tabpanel" aria-labelledby="cleaner-cleanup-tab" hidden={tab !== "cleanup"} inert={showCleanup}>

<section class="hero surface" aria-label="Cleanup controls" tabindex="-1" bind:this={toolbar}>
  <div class="stats">
    <div class="stat">
      <span class="label">Available to clean</span>
      <strong class="value" class:shimmer={cleanerState.phase === "scanning" || cleanerState.phase === "scanning-all"}>{cleanerState.scanned || cleanerState.total > 0 ? formatSize(cleanerState.total) : "—"}</strong>
    </div>
    <div class="stat">
      <span class="label">Selected{selectedCount ? ` · ${selectedCount}` : ""}</span>
      <strong class="value" class:accent={selectedCount > 0}>{formatSize(cleanerState.selectedBytes)}</strong>
    </div>
    <div class="stat"><span class="label">Last cleaned</span><strong class="value small" title={lastCleanedTitle}>{lastCleanedLabel}</strong></div>
  </div>

  <div class="actions">
    <div class="action-group" role="group" aria-label="Scan options">
      {#if cleanerState.scanning}
        <button class="btn" type="button" onclick={() => cleanerState.cancelScan()}><X size={15} /> Cancel scan</button>
      {:else if cleanerState.canScanSystemFolders}
        <button
          class="btn"
          class:primary={!cleanerState.scanned}
          type="button"
          disabled={locked}
          title="With the system folders. Windows asks for administrator approval, and MYLE may use it for up to five minutes."
          onclick={() => cleanerState.allowAdmin()}
        >
          <ShieldCheck size={15} /> Scan everything
        </button>
        <button
          class="btn"
          type="button"
          bind:this={scanButton}
          disabled={locked || cleanerState.appElevated === null}
          title="Scan without requesting administrator approval"
          onclick={() => cleanerState.scan()}
        >
          <RadarIcon size={15} /> Scan without admin
        </button>
      {:else}
        <button
          class="btn"
          class:primary={!cleanerState.scanned}
          type="button"
          bind:this={scanButton}
          disabled={locked || cleanerState.appElevated === null}
          title={cleanerState.appElevated ? "Scans user and system folders with administrator permissions" : "Scan available folders"}
          onclick={() => cleanerState.scan()}
        >
          {#if cleanerState.appElevated}<ShieldCheck size={15} />{:else}<RadarIcon size={15} />{/if}
          {cleanerState.appElevated ? "Scan user and system folders" : "Scan"}
        </button>
      {/if}
    </div>
    <div class="action-group" role="group" aria-label="Selection and cleanup">
      {#if cleanerState.scanned}
        <button class="btn ghost" type="button" disabled={locked || !cleanerState.bulkSelectable.length} title="Downloads, shader and developer caches are selected from their cards." onclick={() => cleanerState.toggleAll()}>
          <CheckCheck size={15} />
          {cleanerState.allTicked ? "Deselect all" : "Select all"}
        </button>
      {/if}
      <button class="btn primary" type="button" disabled={locked || !selectedCount} onclick={() => cleanerState.clean()}>
        <Sparkles size={15} />
        Clean{selectedCount ? ` ${formatSize(cleanerState.selectedBytes)}` : ""}
      </button>
    </div>
  </div>

  <div class="hero-footer">
    <p class="status" role="status">
      {#if cleanerState.phase !== "idle"}<LoaderCircle size={13} class="spin" />{:else if cleanerState.scanned}<CheckCheck size={13} />{/if}
      {cleanerState.status}
    </p>
    <button class="icon-btn" type="button" aria-label="Cleanup sound" aria-pressed={cleanerState.soundEnabled} title={cleanerState.soundEnabled ? "Mute cleanup sound" : "Enable cleanup sound"} onclick={() => cleanerState.toggleSound()}>
      {#if cleanerState.soundEnabled}<Volume2 size={15} />{:else}<VolumeX size={15} />{/if}
    </button>
  </div>
</section>

{#if cleanerState.error}
  <div class="message"><Banner tone="bad">{cleanerState.error}</Banner></div>
{/if}

<div class="grid">
  {#each cleanerState.categories as category, index (category.id)}
    <CleanerCard {category} {index} />
  {/each}
</div>

</div>
{#snippet panelLoading(id: "health" | "disk")}
  {#if panels.errors[id]}
    <Banner tone="bad">
      {panels.errors[id]}
      {#snippet actions()}<button class="btn small" onclick={() => loadPanel(id)}>Try again</button>{/snippet}
    </Banner>
  {:else}
    <Skeleton shape={id === "health" ? "cards" : "panes"} label="Loading {id === "health" ? "Software Health" : "Disk Analyzer"}" />
  {/if}
{/snippet}

<div id="cleaner-health-panel" class="tool-panel health-panel" role="tabpanel" aria-labelledby="cleaner-health-tab" hidden={tab !== "health"}>
  {#if healthOpened}
    {@const SoftwareHealth = panels.loaded.health}
    {#if SoftwareHealth}<SoftwareHealth />{:else if tab === "health"}{@render panelLoading("health")}{/if}
  {/if}
</div>
<div id="cleaner-disk-panel" class="tool-panel disk-panel" role="tabpanel" aria-labelledby="cleaner-disk-tab" hidden={tab !== "disk"}>
  {#if diskOpened}
    {@const DiskAnalyzer = panels.loaded.disk}
    {#if DiskAnalyzer}<DiskAnalyzer active={tab === "disk"} />{:else if tab === "disk"}{@render panelLoading("disk")}{/if}
  {/if}
</div>

{#if showCleanup}
  <CleanOverlay
    summary={cleanerState.celebration}
    onclose={() => void closeCleanup()}
    onscan={() => void closeCleanup(true)}
  />
{/if}

<style>
  .tabs { flex: none; margin-bottom: 14px; }

  .tool-panel { flex: 0 0 auto; min-width: 0; }

  .health-panel:not([hidden]),
  .disk-panel:not([hidden]) { display: flex; flex-direction: column; flex: 1 0 auto; min-height: 0; }

  .hero { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 18px; margin-bottom: 12px; padding: 14px 18px 8px; }

  .hero:focus { outline: none; }

  .stats { display: flex; flex-wrap: wrap; gap: 9px 34px; }

  .stat { display: grid; gap: 2px; }

  .label { color: var(--text-3); font-size: var(--fs-sm); }

  .value { min-width: 60px; font-size: var(--fs-xl); font-weight: 700; line-height: 1.25; font-variant-numeric: tabular-nums; }

  .value.small { font-size: var(--fs-lg); line-height: 1.45; }

  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; margin-left: auto; }

  .action-group { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .hero-footer { display: flex; flex: 1 0 100%; align-items: center; justify-content: space-between; gap: 8px; min-width: 0; padding-top: 6px; border-top: 1px solid var(--line); }

  .status { display: flex; align-items: center; gap: 7px; color: var(--text-3); font-size: var(--fs-sm); }

  .status :global(svg) { flex: none; }

  .message { margin-bottom: 12px; }

  /* Columns follow the window: ~3 at 1080p, 4 at 1440p, 5 at 4K. */
  .grid { --cols: 3; display: grid; grid-template-columns: repeat(var(--cols), minmax(0, 1fr)); align-items: stretch; gap: 12px; }
  @media (max-width: 760px) { .grid { --cols: 1; } }
  @media (min-width: 761px) and (max-width: 1199px) { .grid { --cols: 2; } }
  @media (min-width: 2200px) { .grid { --cols: 4; } }
  @media (min-width: 3200px) { .grid { --cols: 5; } }

  @media (max-width: 860px) { .actions { margin-left: 0; } }
</style>
