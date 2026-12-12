<script lang="ts">
  import { onMount } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Gauge from "@lucide/svelte/icons/gauge";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Package from "@lucide/svelte/icons/package";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import Wrench from "@lucide/svelte/icons/wrench";
  import BiosRestartDialog from "./BiosRestartDialog.svelte";
  import AppsTab from "./debloat/AppsTab.svelte";
  import Progress from "./debloat/Progress.svelte";
  import QuickSetupTab from "./debloat/QuickSetupTab.svelte";
  import ReviewBar from "./debloat/ReviewBar.svelte";
  import ReviewPanel from "./debloat/ReviewPanel.svelte";
  import SettingsTab from "./debloat/SettingsTab.svelte";
  import StartMenuTab from "./debloat/StartMenuTab.svelte";
  import { debloat, type Tab } from "./debloat/state.svelte";
  import { windowsOptimizationState as tools } from "./state.svelte";
  onMount(() => {
    void tools.load();
    void debloat.load();
  });
  const tabs: { id: Tab; label: string; icon: typeof Wrench }[] = [
    { id: "quick", label: "Quick setup", icon: WandSparkles },
    { id: "settings", label: "Settings", icon: SlidersHorizontal },
    { id: "apps", label: "Apps", icon: Package },
    { id: "startMenu", label: "Start Menu", icon: LayoutGrid },
    { id: "tools", label: "Tools", icon: Wrench },
  ];
  /** What each tab is for, under the page's title. */
  const tabHints: Record<Tab, string> = {
    quick: "A faster, quieter, more private Windows in three steps. Everything can be undone.",
    settings: "Every setting MYLE can change, by topic, with what each one does.",
    apps: "Preinstalled apps you may not need. Pick them, then review and remove them together.",
    startMenu: "How the Start menu looks: alignment, layout, folders and pins.",
    tools: "Restart directly into your PC’s BIOS or UEFI settings.",
  };
  /** Choices waiting on a tab, shown next to its name. */
  const waiting = $derived<Partial<Record<Tab, number>>>({
    settings: debloat.pending.on.length + debloat.pending.off.length,
    apps: debloat.pendingApps.length,
  });
  /** The tabs whose choices the bar below applies. */
  const choosing = $derived(debloat.tab === "quick" || debloat.tab === "settings" || debloat.tab === "apps");
  const firmwareRestart = $derived(tools.snapshot?.firmwareRestart);
  const firmwareStatus = $derived(tools.firmwareRestartStatus());
</script>
<div class="page">
  <div class="top">
    <div class="title">
      <span class="title-icon"><Gauge size={17} /></span>
      <div class="title-text">
        <h1>Windows Optimization</h1>
        <p>{tabHints[debloat.tab]}</p>
      </div>
    </div>
    <div class="tabs" role="tablist" aria-label="Windows Optimization">
      {#each tabs as tab (tab.id)}
        <button
          role="tab"
          class="tab"
          class:active={debloat.tab === tab.id}
          aria-selected={debloat.tab === tab.id}
          onclick={() => (debloat.tab = tab.id)}
        >
          <tab.icon size={14} /> {tab.label}
          {#if waiting[tab.id]}<span class="waiting" aria-label="{waiting[tab.id]} chosen">{waiting[tab.id]}</span>{/if}
        </button>
      {/each}
    </div>
  </div>
  {#if tools.error}
    <div class="error-banner surface" role="alert"><CircleAlert size={16} /><span>{tools.error}</span></div>
  {/if}
  {#if debloat.error}
    <div class="error-banner surface" role="alert"><CircleAlert size={16} /><span>{debloat.error}</span></div>
  {/if}
  {#if tools.externallyLocked && !tools.firmwareRestartBusy && !debloat.busy && !debloat.startMenuBusy}
    <div class="lock-banner surface"><LoaderCircle size={14} class="spin" /><span>Another app task is running. Optimization tools are temporarily locked.</span></div>
  {/if}
  <Progress />
  <div class="panel">
  {#if debloat.tab === "quick"}
    <QuickSetupTab />
  {:else if debloat.tab === "settings"}
    <SettingsTab />
  {:else if debloat.tab === "startMenu"}
    <StartMenuTab />
  {:else if debloat.tab === "apps"}
    <AppsTab />
  {:else}
    <section
      class="firmware-action surface"
      class:active={tools.firmwareRestartBusy}
      aria-labelledby="firmware-action-title"
    >
      <span class="firmware-rim" aria-hidden="true"></span>
      <span class="tool-icon firmware-icon"><img src="/icons/Restart-to-BIOS.svg" alt="" width="42" height="42" /></span>
      <div class="firmware-copy">
        <div class="firmware-title">
          <h2 id="firmware-action-title">Restart to BIOS / UEFI</h2>
          <span class="badge firmware-badge">BIOS / UEFI</span>
          <span class="badge admin"><ShieldCheck size={11} /> Admin required</span>
        </div>
        <p>
          {#if firmwareRestart?.available}
            Restart directly into this PC's UEFI firmware settings—no startup key required.
          {:else if firmwareRestart?.blockedReason}
            {firmwareRestart.blockedReason}
          {:else}
            Checking whether this Windows installation supports direct UEFI startup…
          {/if}
        </p>
      </div>
      <span class="firmware-status" class:active={firmwareStatus === "Processing"} class:warn={firmwareStatus === "Unavailable"}><i></i>{firmwareStatus}</span>
      <button
        class="btn firmware-button"
        disabled={tools.locked || !firmwareRestart?.available}
        onclick={() => tools.openBiosDialog()}
      >
        {#if tools.firmwareRestartBusy}
          <LoaderCircle size={14} class="spin" /> Processing…
        {:else}
          <RotateCw size={14} /> Restart to BIOS
        {/if}
      </button>
    </section>
  {/if}
  </div>
  {#if choosing}<ReviewBar />{/if}
</div>
{#if tools.biosDialogOpen}<BiosRestartDialog />{/if}
{#if debloat.reviewing}<ReviewPanel />{/if}
<style>
  .page { min-width: 0; }
  .tabs { display: flex; flex-wrap: wrap; gap: 4px; padding: 3px; border: 1px solid rgb(255 255 255 / 0.06); border-radius: 11px; background: rgb(0 0 0 / 0.18); }
  .tab { display: inline-flex; align-items: center; gap: 7px; height: 30px; padding: 0 12px; border-radius: 8px; color: var(--text-2); font-size: 12.5px; font-weight: 560; transition: background var(--dur-fast), color var(--dur-fast); }
  .waiting { display: grid; place-items: center; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 999px; background: var(--accent-grad); color: #fff; font-size: 10px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .tab:hover { color: var(--text-1); background: var(--hover); }
  .tab.active { color: var(--text-1); background: var(--selected); }
  .tab:focus-visible { outline: 2px solid rgb(var(--accent-rgb) / 0.75); outline-offset: 1px; }
  .panel { container: optimization-page / inline-size; margin-top: 12px; }
  .top { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px 20px; }
  .title { display: flex; align-items: center; gap: 11px; min-width: 0; }
  .title-text { display: grid; gap: 2px; min-width: 0; }
  .title-text p { color: var(--text-2); font-size: 12px; }
  .title-icon { display: grid; place-items: center; flex: none; width: 36px; height: 36px; border: 1px solid rgb(var(--accent-rgb) / 0.22); border-radius: 11px; background: rgb(var(--accent-rgb) / 0.1); color: rgb(var(--accent-soft-rgb)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08); }
  h1 { font-family: var(--font-handwritten); font-size: 22px; font-weight: 700; font-synthesis: none; line-height: 1.25; letter-spacing: 0; background: linear-gradient(180deg, var(--text-1) 15%, var(--text-2) 100%); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; filter: drop-shadow(0 2px 8px rgb(0 0 0 / 0.45)); margin: 0; }
  .error-banner, .lock-banner { display: flex; align-items: center; gap: 9px; margin-top: 10px; padding: 10px 12px; color: rgb(229 218 176 / 0.78); font-size: 11.5px; }
  .error-banner { color: rgb(255 170 170 / 0.9); }
  .lock-banner { color: var(--text-2); }
  .tool-icon { display: grid; place-items: center; width: 42px; height: 42px; flex: none; border-radius: 10px; overflow: hidden; box-shadow: 0 8px 18px -11px rgb(0 0 0 / 0.8); }
  .tool-icon img { width: 100%; height: 100%; display: block; object-fit: cover; }
  .badge { display: inline-flex; align-items: center; gap: 4px; padding: 2px 6px; border: 1px solid rgb(255 255 255 / 0.07); border-radius: 999px; color: var(--text-3); background: rgb(255 255 255 / 0.035); font-size: 9px; font-weight: 600; letter-spacing: 0.02em; }
  .badge.admin { border-color: rgb(var(--accent-rgb) / 0.14); color: rgb(var(--accent-soft-rgb) / 0.8); }
  .firmware-status { display: inline-flex; align-items: center; gap: 5px; color: var(--text-3); font-size: 10px; white-space: nowrap; }
  .firmware-status i { width: 6px; height: 6px; border-radius: 50%; background: var(--idle); }
  .firmware-status.active i { background: var(--update); box-shadow: 0 0 7px var(--update-glow); }
  .firmware-status.warn i { background: #e8ad55; }
  /* Restart to BIOS / UEFI Card */
  .firmware-action { position: relative; display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: start; gap: 12px; max-inline-size: 653px; padding: 14px; overflow: hidden; box-shadow: var(--elev-1); transition: border-color var(--dur-fast), box-shadow var(--dur-med); }
  .firmware-action.active { border-color: rgb(var(--accent-rgb) / 0.22); }
  .firmware-rim { position: absolute; inset: 0 22% auto; height: 1px; background: linear-gradient(90deg, transparent, rgb(var(--accent-rgb) / 0.58), transparent); box-shadow: 0 0 14px rgb(var(--accent-rgb) / 0.2); pointer-events: none; }
  .firmware-copy { min-width: 0; }
  .firmware-title { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .firmware-title h2 { font-size: 14.5px; }
  .badge.firmware-badge { border-color: rgb(var(--accent-rgb) / 0.15); color: rgb(var(--accent-soft-rgb) / 0.8); }
  .firmware-copy p { margin-top: 3px; color: var(--text-3); font-size: 11px; line-height: 1.45; overflow-wrap: anywhere; }
  .firmware-button { grid-column: 1 / -1; justify-self: end; min-width: 146px; white-space: nowrap; }
  :global(:root.solid) .firmware-action { box-shadow: none; }
  :global(:root.solid) .firmware-rim { box-shadow: none; }
  @container optimization-page (max-width: 520px) {
    .firmware-action { grid-template-columns: auto minmax(0, 1fr); }
    .firmware-status { grid-column: 2; }
    .firmware-button { width: 100%; }
  }
</style>
