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
  import CleanerHero from "./CleanerHero.svelte";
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
  let toolbar = $state<HTMLElement>();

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
  /** The next thing to do is a scan: before the first one, and once what was ticked is cleaned. */
  const scanNext = $derived(!cleanerState.scanned || (cleanerState.freed !== null && !selectedCount));

  /* A scan can be over in a blink. The light goes over every card once all the same, while the results are already there to use. */
  const SWEEP_MS = 1500;
  let sweeping = $state(false);
  let sweptFrom = 0;
  $effect(() => {
    if (cleanerState.scanning) {
      sweptFrom = performance.now();
      sweeping = true;
      return;
    }
    // Stopped by hand or failed: the light goes at once.
    const left = cleanerState.scanned ? SWEEP_MS - (performance.now() - sweptFrom) : 0;
    const timer = setTimeout(() => (sweeping = false), Math.max(0, left));
    return () => clearTimeout(timer);
  });

  async function closeCleanup(rescan = false) {
    cleanerState.dismissCelebration();
    await tick();
    if (rescan) {
      toolbar?.focus({ preventScroll: true });
      void cleanerState.rescan();
    } else if (document.activeElement === document.body) {
      scanButton?.focus({ preventScroll: true });
    }
  }
</script>

<PageHeader title="System Cleaner" subtitle="Clear temporary files, clean software leftovers and see what is filling your drives." />

<div class="tabs"><Tabs tabs={tools} value={tab} label="Cleaner tools" group="cleaner" inert={showCleanup} onchange={selectTab} onnear={previewPanel} /></div>

<div id="cleaner-cleanup-panel" class="tool-panel" role="tabpanel" aria-labelledby="cleaner-cleanup-tab" hidden={tab !== "cleanup"} inert={showCleanup}>

{#snippet cancelScan()}
  <button class="btn" type="button" onclick={() => cleanerState.cancelScan()}><X size={15} /> Cancel scan</button>
{/snippet}

<CleanerHero
  label="Cleanup controls"
  bind:element={toolbar}
  stats={[
    cleanerState.freed !== null
      ? { label: "Freed", value: formatSize(cleanerState.freed) }
      : { label: "Available to clean", value: cleanerState.scanned || cleanerState.total > 0 ? formatSize(cleanerState.total) : "—", pending: cleanerState.scanning },
    { label: selectedCount ? `Selected · ${selectedCount}` : "Selected", value: formatSize(cleanerState.selectedBytes) },
    { label: "Last cleaned", value: lastCleanedLabel, title: lastCleanedTitle, small: true },
  ]}
>
  {#snippet actions()}
    <div class="action-group" role="group" aria-label="Scan options">
      <!-- Cancel takes the place of the scan that runs, so no button moves. -->
      {#if cleanerState.canScanSystemFolders}
        {#if cleanerState.scanning && cleanerState.phase !== "scanning"}
          {@render cancelScan()}
        {:else}
          <button
            class="btn"
            class:primary={scanNext}
            type="button"
            disabled={locked}
            title="With the system folders. Windows asks for administrator approval, and MYLE may use it for up to five minutes."
            onclick={() => cleanerState.allowAdmin()}
          >
            <ShieldCheck size={15} /> Scan everything
          </button>
        {/if}
        {#if cleanerState.phase === "scanning"}
          {@render cancelScan()}
        {:else}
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
        {/if}
      {:else if cleanerState.scanning}
        {@render cancelScan()}
      {:else}
        <button
          class="btn"
          class:primary={scanNext}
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
      <button class="btn ghost" type="button" disabled={locked || !cleanerState.bulkSelectable.length} title={cleanerState.scanned ? "Downloads, shader and developer caches are selected from their cards." : "Scan first"} onclick={() => cleanerState.toggleAll()}>
        <CheckCheck size={15} />
        {cleanerState.allTicked ? "Deselect all" : "Select all"}
      </button>
      <button class="btn primary" type="button" disabled={locked || !cleanerState.selectedBytes} title={selectedCount && !cleanerState.selectedBytes ? "There is nothing in what is ticked" : undefined} onclick={() => cleanerState.clean()}>
        <Sparkles size={15} />
        Clean{cleanerState.selectedBytes ? ` ${formatSize(cleanerState.selectedBytes)}` : ""}
      </button>
    </div>
  {/snippet}
  {#snippet status()}
    {#if cleanerState.phase !== "idle"}<LoaderCircle size={13} class="spin" />{:else if cleanerState.scanned}<CheckCheck size={13} />{/if}
    {cleanerState.status}
  {/snippet}
  {#snippet corner()}
    <button class="icon-btn" type="button" aria-label="Cleanup sound" aria-pressed={cleanerState.soundEnabled} title={cleanerState.soundEnabled ? "Mute cleanup sound" : "Enable cleanup sound"} onclick={() => cleanerState.toggleSound()}>
      {#if cleanerState.soundEnabled}<Volume2 size={15} />{:else}<VolumeX size={15} />{/if}
    </button>
  {/snippet}
</CleanerHero>

{#if cleanerState.error}
  <div class="message">
    <Banner tone="bad">
      {cleanerState.error}
      {#snippet actions()}<button class="btn small" type="button" disabled={locked} onclick={() => void cleanerState.retry()}>Try again</button>{/snippet}
    </Banner>
  </div>
{/if}

{#if cleanerState.categories.length}
  <div class="grid">
    {#each cleanerState.categories as category, index (category.id)}
      <CleanerCard {category} {index} {sweeping} />
    {/each}
  </div>
{:else if !cleanerState.error}
  <div class="loading"><Skeleton shape="cards" count={9} label="Loading what can be cleaned" /></div>
{/if}

</div>
{#snippet panelLoading(id: "health" | "disk")}
  {#if panels.errors[id]}
    <Banner tone="bad">
      {panels.errors[id]}
      {#snippet actions()}<button class="btn small" onclick={() => loadPanel(id)}>Try again</button>{/snippet}
    </Banner>
  {:else}
    <Skeleton shape="panes" label="Loading {id === "health" ? "Software Health" : "Disk Analyzer"}" />
  {/if}
{/snippet}

<div id="cleaner-health-panel" class="tool-panel health-panel" role="tabpanel" aria-labelledby="cleaner-health-tab" hidden={tab !== "health"}>
  {#if healthOpened}
    {@const SoftwareHealth = panels.loaded.health}
    {#if SoftwareHealth}<SoftwareHealth active={tab === "health"} />{:else if tab === "health"}{@render panelLoading("health")}{/if}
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

  .action-group { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .message { margin-bottom: 12px; }

  /* Columns follow the window: ~3 at 1080p, 4 at 1440p, 5 at 4K. */
  .grid, .loading { --cols: 3; }
  .grid { display: grid; grid-template-columns: repeat(var(--cols), minmax(0, 1fr)); align-items: stretch; gap: 12px; }
  @media (max-width: 760px) { .grid, .loading { --cols: 1; } }
  @media (min-width: 761px) and (max-width: 1199px) { .grid, .loading { --cols: 2; } }
  @media (min-width: 2200px) { .grid, .loading { --cols: 4; } }
  @media (min-width: 3200px) { .grid, .loading { --cols: 5; } }
</style>
