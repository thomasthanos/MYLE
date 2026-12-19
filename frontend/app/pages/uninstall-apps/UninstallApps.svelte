<script lang="ts">
  import { onMount, tick, untrack, type ComponentProps } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import History from "@lucide/svelte/icons/history";
  import Radar from "@lucide/svelte/icons/radar";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Copy from "@lucide/svelte/icons/copy";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import BrushCleaning from "@lucide/svelte/icons/brush-cleaning";
  import Shield from "@lucide/svelte/icons/shield";
  import Package from "@lucide/svelte/icons/package";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import X from "@lucide/svelte/icons/x";
  import Wrench from "@lucide/svelte/icons/wrench";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import CleanupDialog from "../../../lib/components/CleanupDialog.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { formatBytes } from "../../../lib/format";
  import { readFlag, writeFlag } from "../../../lib/storage";
  import { toast } from "../../../lib/toast.svelte";
  import InstalledIcon from "./InstalledIcon.svelte";
  import { installedAppIcon } from "./icons";
  import { bundledIconUrl } from "../install-apps/icons";
  import { warmBundledIcons } from "../../../lib/bundled-icons";
  import { PageModules } from "../../shell/page-modules.svelte";
  import type UninstallHistory from "./UninstallHistory.svelte";
  import KernelDrivers from "./KernelDrivers.svelte";
  import UninstallOperationPanel from "./UninstallOperationPanel.svelte";
  import ConfirmUninstall from "./ConfirmUninstall.svelte";
  import LeftoverReview from "./LeftoverReview.svelte";
  import { rememberUninstallOptions, savedUninstallOptions } from "./options";
  import { uninstallActionLabel, uninstallState as feature, type UninstallOperation } from "./state.svelte";
  import { api, installationDetails, type InstalledApp, type Job } from "./api";
  import { uninstallStatuses } from "./result-copy";

  const desktop = isTauri();
  const historyPanel = new PageModules<ComponentProps<typeof UninstallHistory>>();
  const monitorPanel = new PageModules();
  type SecondaryTab = "history" | "monitor";
  function loadPanel(tab: SecondaryTab) {
    return tab === "history"
      ? historyPanel.load(tab, () => import("./UninstallHistory.svelte"))
      : monitorPanel.load(tab, () => import("./InstallMonitor.svelte"));
  }
  const monitorIntroSeen = "myle.uninstall.monitorIntroSeen";
  const types = { win32: "Win32", msi: "MSI", store: "Store", driver: "Driver package" } as const;
  const installTypes = { win32: "Desktop app", msi: "Windows Installer", store: "Microsoft Store", driver: "Driver package" } as const;
  let query = $state("");
  let category = $state<"windows" | "microsoft">("windows");
  let showComponents = $state(false);
  let showDrivers = $state(false);
  let sort = $state<"name" | "size" | "date">("name");
  let descending = $state(false);
  let openMenu = $state<"manage" | "filters" | null>(null);
  let monitorIntro = $state(false);
  let manageButton = $state<HTMLButtonElement>();
  let selectedAppId = $state<string | null>(null);
  let openingFolder = $state(false);
  let searchInput = $state<HTMLInputElement>();
  let workspace = $state<HTMLDivElement>();
  let panelElement = $state<HTMLDivElement>();
  let wide = $state(false);
  let visitedHistory = $state(false);
  let visitedMonitor = $state(false);
  let panelTrigger: HTMLElement | undefined;
  type Panel = { kind: "details"; app: InstalledApp }
    | { kind: "operation"; operation: UninstallOperation } | { kind: "monitorIntro" };
  const panelMotionMs = 220;
  let outgoingPanel = $state.raw<Panel | null>(null);
  const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
  const calendar = new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeZone: "UTC" });
  const detailCalendar = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeZone: "UTC" });
  const categoryName = $derived(category === "windows" ? "Windows apps" : "Microsoft Store");
  const inventory = $derived((feature.checked ? feature.apps : feature.desktopPreview).filter(app =>
    (app.kind === "store") === (category === "microsoft")
      && (showComponents || !app.component)
      && (showDrivers || app.kind !== "driver")));
  const shown = $derived.by(() => {
    const search = query.trim().toLowerCase();
    const ordered = inventory.filter(app => [app.name, app.publisher, app.version, app.registration, app.location ?? "", app.filesLocation ?? ""]
      .some(value => value.toLowerCase().includes(search)));
    return ordered.sort((a, b) => {
      const field = (app: InstalledApp) => sort === "size" ? app.sizeBytes : sort === "date" ? app.installedOn : app.name;
      const left = field(a);
      const right = field(b);
      if (left === null || right === null) {
        if (left !== right) return left === null ? 1 : -1;
      }
      const order = typeof left === "number" && typeof right === "number"
        ? left - right : collator.compare(String(left ?? ""), String(right ?? ""));
      return order * (descending ? -1 : 1) || collator.compare(a.name, b.name) || a.id.localeCompare(b.id);
    });
  });
  $effect(() => {
    if (feature.tab === "installed") warmBundledIcons(shown.slice(0, 12).map(app => {
      const url = installedAppIcon(app);
      return url ? bundledIconUrl(url) : undefined;
    }));
  });
  const selectedApp = $derived(feature.checked ? shown.find(app => app.id === selectedAppId) ?? null : null);
  // The confirmation is a dialog of its own; the panel shows the run once it starts.
  // A force uninstall was confirmed already and starts at once.
  const confirming = $derived(feature.operation?.phase === "confirm" && !feature.operation.request?.force ? feature.operation.request : null);
  const panel: Panel | null = $derived(feature.operation && !confirming ? { kind: "operation", operation: feature.operation }
    : selectedApp ? { kind: "details", app: selectedApp }
    : monitorIntro && feature.tab === "installed" && !confirming ? { kind: "monitorIntro" } : null);
  const shownPanel = $derived(panel ?? outgoingPanel);
  const canClosePanel = $derived(!feature.locked && feature.operation?.phase !== "running"
    && (panel?.kind !== "monitorIntro" || !feature.monitorBusy));
  const filterCount = $derived(Number(showComponents) + Number(category === "windows" && showDrivers));
  const queuedIds = $derived(new Set(feature.queued));
  const uninstallCount = $derived(feature.apps.filter(app => queuedIds.has(app.id) && app.canUninstall).length);
  const visibleChoices = $derived(shown.filter(app => app.canUninstall).map(app => app.id));
  const selectedVisible = $derived(visibleChoices.filter(id => queuedIds.has(id)).length);
  const allVisibleSelected = $derived(visibleChoices.length > 0 && selectedVisible === visibleChoices.length);
  const hiddenQueued = $derived(feature.queued.length - shown.filter(app => queuedIds.has(app.id)).length);
  $effect(() => {
    if (selectedAppId && !selectedApp) selectedAppId = null;
    const active = feature.tab;
    if (active === "history") visitedHistory = true;
    if (active === "monitor") visitedMonitor = true;
    if (active !== "installed") untrack(() => void loadPanel(active));
  });
  const nameCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const app of feature.apps) {
      if (app.component || (!showDrivers && app.kind === "driver")) continue;
      const key = app.name.toLowerCase();
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return counts;
  });
  const busy = $derived(feature.locked);
  /** MYLE runs as administrator: uninstallers are not started from here then. */
  let elevated = $state(false);
  let relaunching = $state(false);
  const blocked = $derived(busy || elevated || !feature.checked);
  const columns = [{ key: "name", label: "Application" }, { key: "size", label: "Size" }, { key: "date", label: "Installed" }] as const;

  // Keep the content visible until the rail has finished closing. The outgoing rail is inert.
  $effect.pre(() => {
    const current = panel;
    if (current) {
      outgoingPanel = current;
      return;
    }
    const delay = window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : panelMotionMs;
    const timer = window.setTimeout(() => { outgoingPanel = null; }, delay);
    return () => window.clearTimeout(timer);
  });

  let lastPanelKind: Panel["kind"] | undefined;
  $effect(() => {
    const kind = panel?.kind;
    if (kind && kind !== lastPanelKind && (kind !== "monitorIntro" || !wide)) {
      panelElement?.focus({ preventScroll: true });
    }
    lastPanelKind = kind;
  });

  function measureWorkspace(node: HTMLElement) {
    const observer = new ResizeObserver(([entry]) => { wide = entry.contentRect.width >= 1000; });
    observer.observe(node);
    return () => observer.disconnect();
  }

  function rememberPanelTrigger(trigger?: HTMLElement) {
    if (trigger && !panelElement?.contains(trigger)) panelTrigger = trigger;
  }

  async function reviewStaleApp(app: InstalledApp, trigger?: HTMLElement) {
    rememberPanelTrigger(trigger);
    await feature.stale(app);
    if (feature.preview) selectedAppId = null;
  }

  function clearSearch() {
    query = "";
    searchInput?.focus();
  }

  function setCategory(next: typeof category) {
    if (category === next) return;
    category = next;
    selectedAppId = null;
    openMenu = null;
  }

  function toggleDetails(app: InstalledApp, trigger: HTMLButtonElement) {
    if (!canClosePanel) return;
    monitorIntro = false;
    if (feature.operation) feature.dismissOperation();
    if (panel?.kind === "details" && selectedAppId === app.id) {
      void closeDetails();
      return;
    }
    if (feature.preview) feature.closePreview();
    rememberPanelTrigger(trigger);
    selectedAppId = app.id;
  }

  async function restorePanelFocus() {
    const previous = panelTrigger;
    panelTrigger = undefined;
    await tick();
    if (previous?.isConnected && !previous.matches(":disabled") && previous.getClientRects().length) {
      previous.focus({ preventScroll: true });
    } else if (feature.tab === "installed") {
      searchInput?.focus({ preventScroll: true });
    } else manageButton?.focus({ preventScroll: true });
  }

  async function closeDetails() {
    selectedAppId = null;
    await restorePanelFocus();
  }

  function closePanel() {
    if (!canClosePanel) return;
    if (panel?.kind === "operation") void closeOperation();
    else if (panel?.kind === "details") void closeDetails();
    else if (panel?.kind === "monitorIntro") {
      dismissMonitorIntro();
      void restorePanelFocus();
    }
  }

  function handleEscape(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || !workspace?.contains(document.activeElement)) return;
    // An open row menu closes by itself (Popover) and leaves the side panel open.
    if (workspace.querySelector(".row-menu")) return;
    if (openMenu) {
      workspace.querySelector<HTMLButtonElement>(`[aria-controls="uninstall-${openMenu}"]`)?.focus();
      openMenu = null;
    } else if (panel && canClosePanel) {
      closePanel();
    } else return;
    event.preventDefault();
  }

  /** The row menu's own button, for focus to return to. */
  function menuTrigger(event: Event) {
    return (event.currentTarget as HTMLElement).closest(".popover")?.querySelector<HTMLElement>("button") ?? undefined;
  }

  function startOperation(app: InstalledApp, trigger?: HTMLElement) {
    rememberPanelTrigger(trigger);
    selectedAppId = null;
    feature.start(app, savedUninstallOptions());
  }

  function startQueue(trigger: HTMLButtonElement) {
    rememberPanelTrigger(trigger);
    selectedAppId = null;
    feature.batch(savedUninstallOptions());
  }

  async function cancelConfirmation() {
    feature.dismissOperation();
    await restorePanelFocus();
  }

  /** Runs what the dialog confirmed (or a confirmed force uninstall), then sums it up. */
  async function runOperation() {
    const request = feature.operation?.request;
    if (!request) return;
    if (!request.force) rememberUninstallOptions(request.options);
    await feature.confirmOperation();
    if (feature.operation?.phase === "restoreIssue") {
      const issue = feature.operation.restoreIssue;
      const proceed = await confirm({
        title: "Restore point failed",
        message: `${issue}\n\nContinue without it?`,
        confirmLabel: "Continue without it",
        danger: true,
      });
      // Cancel stops here: no uninstaller has run.
      if (!proceed) {
        await closeOperation();
        return;
      }
      if (feature.operation?.phase !== "restoreIssue") return;
      await feature.confirmOperation();
    }
    announceRun(request.apps);
  }

  /** MYLE's own toast, never a Windows notification. */
  function announceRun(apps: InstalledApp[]) {
    const operation = feature.operation;
    if (operation?.phase !== "finished") return;
    const removed = operation.queueResults.filter(job => job.status === "removed");
    if (!removed.length) return;
    const sizes = new Map(apps.map(app => [app.id, app.sizeBytes ?? 0]));
    const freed = removed.reduce((total, job) => total + (sizes.get(job.appId ?? "") ?? 0) + (job.cleanup?.freedBytes ?? 0), 0);
    toast.success(`Uninstalled ${removed.length} ${removed.length === 1 ? "app" : "apps"}${freed ? ` · ${formatBytes(freed)} freed` : ""}`);
  }

  async function forceUninstall(app: InstalledApp, trigger?: HTMLElement) {
    rememberPanelTrigger(trigger);
    if (!await feature.forceUninstall(app, savedUninstallOptions())) return;
    selectedAppId = null;
    await runOperation();
  }

  async function closeOperation() {
    feature.dismissOperation();
    await restorePanelFocus();
  }

  async function showOperationHistory() {
    feature.dismissOperation();
    panelTrigger = undefined;
    if (feature.tab === "history") void feature.refreshHistory();
    await goToTab("history");
  }

  async function copyPath(path: string) {
    try {
      await navigator.clipboard.writeText(path);
      toast.success("Installation path copied.");
    } catch {
      toast.error("Couldn't copy the installation path.");
    }
  }

  async function openFolder(appId: string) {
    if (openingFolder) return;
    openingFolder = true;
    try {
      await api.openFolder(appId);
    } catch (error) {
      toast.error({
        title: "Couldn't open the installation folder",
        detail: error instanceof Error ? error.message : String(error),
      });
    } finally {
      openingFolder = false;
    }
  }

  function sortBy(key: typeof sort) {
    descending = sort === key ? !descending : key !== "name";
    sort = key;
  }

  function chooseSort(value: string) {
    const [key, direction] = value.split(":");
    if (key !== "name" && key !== "size" && key !== "date") return;
    sort = key;
    descending = direction === "desc";
  }

  function dateLabel(app: InstalledApp, long = false) {
    const date = app.installedOn ? new Date(app.installedOn + "T00:00:00Z") : null;
    if (!date || Number.isNaN(date.getTime())) return long ? "Unknown" : "—";
    return (long ? detailCalendar : calendar).format(date);
  }

  function detailDateNote(app: InstalledApp) {
    switch (app.dateSource) {
      case "registryKeyUpdated": return "Registration last updated";
      case "folderCreated":
      case "executableCreated": return "Estimated date";
      case "driverDevice": return "Latest device install";
      default: return "";
    }
  }

  function detailSizeNote(app: InstalledApp) {
    switch (app.sizeSource) {
      case "adobeInstaller": return "Adobe installer estimate";
      case "registry": return "Installer estimate";
      case "steam": return "Reported by Steam";
      case "steamLibrary": return "Last recorded by Steam";
      case "steamEstimate": return "Steam base game estimate";
      case "compatibilityDatabase": return "Compatibility database file";
      case "installerFolder": return "Installer files";
      case "driverStore": return "Driver Store files";
      case "steamClient": return "Steam client files";
      case "rustToolchains": return "Installed Rust toolchains";
      case "playStationRuntime": return "PlayStation SDK runtime files";
      case "packageFolder": return "Measured package files";
      case "installFolder": return "Measured app files";
      default: return "";
    }
  }

  function webLink(value: string | null) {
    if (!value) return null;
    try {
      const url = new URL(value);
      return (url.protocol === "https:" || url.protocol === "http:")
        && !url.username && !url.password ? url.href : null;
    } catch {
      return null;
    }
  }

  function dateDetail(app: InstalledApp) {
    switch (app.dateSource) {
      case "registry": return "Date reported in the installation registration";
      case "windowsInstaller": return "Date reported by Windows Installer";
      case "registryKeyUpdated": return "Date the installation's Registry entry was last updated";
      case "store": return "Date reported by Windows for this package";
      case "folderCreated": return "Approximate date based on when the associated folder was created";
      case "executableCreated": return "Approximate date based on when the associated executable was created";
      case "driverDevice": return "Latest installation date reported by Windows for devices using this package";
      default: return "Installation date unavailable";
    }
  }

  function noLocalSteamFiles(app: InstalledApp) {
    return app.steamStatus === "noFiles";
  }

  function sizeLabel(app: InstalledApp) {
    if (noLocalSteamFiles(app) && app.sizeBytes === null) return "—";
    if (app.sizeBytes === null) return app.sizePending ? "…" : "Unknown";
    // Plain sizes, as Windows shows them; the tooltip and the details say where a size comes from.
    return formatBytes(app.sizeBytes, app.sizeSource === "steamEstimate" ? 1000 : 1024);
  }

  function sizeDetail(app: InstalledApp) {
    if (noLocalSteamFiles(app) && app.sizeBytes === null) return "The Windows entry remains, but its Steam installation folder is missing.";
    if (app.sizeSource === "steamEstimate") {
      const estimate = "Estimated size of a standard Windows installation from Steam's cached depot data.";
      return app.sizePending ? estimate + "\nMeasuring installed files…" : estimate;
    }
    if (app.sizeSource === "adobeInstaller") {
      const estimate = "Installed size estimated by Adobe";
      if (app.folderSizeBytes !== undefined) return estimate + "\n" + formatBytes(app.folderSizeBytes) + " measured in the app folder";
      return app.sizePending ? estimate + "\nMeasuring the app folder…" : estimate;
    }
    if (app.sizePending) return "Measuring installed files";
    switch (app.sizeSource) {
      case "registry": return "Estimated size reported by the installer";
      case "steam": return "Installed size reported by Steam";
      case "steamLibrary": return "Size last recorded in Steam's installation data";
      case "compatibilityDatabase": return "Measured size of the Windows compatibility database file";
      case "installFolder": return "Approximate size of files in the installation folder";
      case "packageFolder": return "Approximate size of the main package files";
      case "installerFolder": return "Approximate size of the registered installer package files";
      case "driverStore": return "Approximate size of the package files in the Windows Driver Store";
      case "steamClient": return "Size of the Steam client, excluding game libraries, user data and caches";
      case "rustToolchains": return "Size of installed Rust toolchains";
      case "playStationRuntime": return "Size of the files in the shared PlayStation PC SDK runtime folder";
      default: return "Size unavailable";
    }
  }

  onMount(() => {
    if (!desktop) return;
    if (!feature.operation && !feature.preview && !feature.cleanupRun) feature.tab = "installed";
    void feature.load();
    let mounted = true;
    void api.isElevated().then((value) => { if (mounted) elevated = value; }).catch(() => {});
    void feature.refreshMonitor(false).then(() => {
      if (mounted && feature.monitor && !feature.monitor.active && !feature.monitor.starting
          && !readFlag(monitorIntroSeen, false) && !panel && !feature.preview && !feature.cleanupRun && !feature.locked && feature.tab === "installed") {
        monitorIntro = true;
      }
    });
    const timer = window.setInterval(() => {
      if (!feature.monitorRefreshing && (feature.monitor?.active || feature.monitor?.starting || feature.tab === "monitor")) {
        void feature.refreshMonitor(feature.tab === "monitor");
      }
    }, 2200);
    return () => {
      mounted = false;
      window.clearInterval(timer);
    };
  });

  async function restartNormally() {
    relaunching = true;
    try {
      await api.relaunchNormally();
    } catch (error) {
      toast.error({ title: "Couldn't restart MYLE", detail: error instanceof Error ? error.message : String(error) });
    } finally {
      relaunching = false;
    }
  }

  function dismissMonitorIntro() {
    monitorIntro = false;
    writeFlag(monitorIntroSeen, true);
  }

  async function enableMonitoring() {
    writeFlag(monitorIntroSeen, true);
    await feature.startMonitor(true);
  }

  function setTab(tab: typeof feature.tab) {
    openMenu = null;
    if (feature.tab === tab) return;
    selectedAppId = null;
    if (!feature.operation && !feature.preview && !feature.work) feature.clearResult();
    feature.tab = tab;
    if (tab === "history") void feature.refreshHistory();
    if (tab === "monitor") void feature.refreshMonitor();
  }

  async function goToTab(tab: typeof feature.tab) {
    setTab(tab);
    await tick();
    if (tab === "installed") searchInput?.focus({ preventScroll: true });
    else workspace?.querySelector<HTMLElement>(`#uninstall-tab-content-${tab}`)?.focus({ preventScroll: true });
  }

  async function cleanFromHistory(job: Job, trigger: HTMLButtonElement) {
    rememberPanelTrigger(trigger);
    if (job.status === "failed") await feature.reviewFailedUninstall(job.id);
    else await feature.cleanLeftovers([job.id]);
    if (!feature.cleanupRun && !feature.preview) await restorePanelFocus();
  }

  async function cleanAllFromHistory(trigger: HTMLButtonElement) {
    rememberPanelTrigger(trigger);
    await feature.cleanLeftovers();
    if (!feature.cleanupRun) await restorePanelFocus();
  }

  async function cleanLeftoversFromMenu() {
    openMenu = null;
    monitorIntro = false;
    if (!manageButton) return;
    manageButton.focus({ preventScroll: true });
    await cleanAllFromHistory(manageButton);
  }

  async function closeReview() {
    feature.closePreview();
    await restorePanelFocus();
  }

  async function applyReview() {
    await feature.apply();
    if (!feature.preview && !feature.cleanupRun) await restorePanelFocus();
  }

  async function closeCleanup() {
    feature.closeCleanup();
    await restorePanelFocus();
  }
</script>

<svelte:window onkeydown={handleEscape} onpointerdown={(event) => {
  if (openMenu && !(event.target instanceof Element && event.target.closest(".inventory-menu"))) openMenu = null;
}} />

{#if !desktop}
  <PageHeader title="Uninstall Apps" />
  <p class="surface notice">Uninstall Apps is available in the Windows app.</p>
{:else}
  <div class="workspace" bind:this={workspace} style:--panel-motion={panelMotionMs + "ms"} {@attach measureWorkspace}>
    <div class="section-header">
    <PageHeader title="Uninstall Apps" />
    <nav class="section-actions" aria-label="Uninstaller tools">
      {#if feature.tab !== "installed"}
        <button class="button back-button" type="button" onclick={() => goToTab("installed")}><ArrowLeft size={16} /> Installed apps</button>
      {/if}
      <div class="inventory-menu manage-menu">
        <button class="tool-button" type="button" bind:this={manageButton} aria-expanded={openMenu === "manage"} aria-controls="uninstall-manage"
          onclick={() => openMenu = openMenu === "manage" ? null : "manage"}>
          Manage {#if feature.monitor?.active}<span class="live" aria-label="Monitoring active"></span>{/if}<ChevronDown size={14} />
        </button>
        <div class="menu-panel tools-menu" id="uninstall-manage" hidden={openMenu !== "manage"}>
          <button type="button" disabled={blocked} onclick={cleanLeftoversFromMenu}><BrushCleaning size={16} /> Clean leftovers</button>
          <button type="button" onpointerenter={() => loadPanel("history")} onfocus={() => loadPanel("history")} onclick={() => goToTab("history")}><History size={16} /> Uninstall history</button>
          <button type="button" onpointerenter={() => loadPanel("monitor")} onfocus={() => loadPanel("monitor")} onclick={() => goToTab("monitor")}><Radar size={16} /> Installation monitoring</button>
        </div>
      </div>
    </nav>
    </div>

    <div class="workspace-columns" class:wide class:panel-open={!!panel}>
    <div class="workspace-main" inert={!!panel && !wide}>
    {#if feature.error && !panel}<p class="notice error" role="alert">{feature.error}</p>{/if}
    {#if elevated}
      <div class="notice elevated" role="status">
        <Shield size={18} aria-hidden="true" />
        <p><strong>MYLE is running as administrator.</strong> Uninstallers start only from a normal MYLE, so they don’t get those rights too.</p>
        <button class="button" type="button" disabled={relaunching || busy} onclick={restartNormally}>{relaunching ? "Restarting…" : "Restart normally"}</button>
      </div>
    {/if}
    {#if !feature.operation && (feature.work || feature.result)}
      {@const status = feature.work ? null : feature.resultStatus}
      <div class="surface operation-panel"
        data-tone={feature.work ? "active" : status === "removed" ? "success" : status && status !== "cancelled" ? "attention" : "neutral"}>
        <span class="operation-icon" aria-hidden="true">
          {#if feature.work}<span class="operation-spinner"><LoaderCircle size={20} /></span>
          {:else if status && status !== "removed"}<CircleAlert size={20} />
          {:else}<CircleCheck size={20} />{/if}
        </span>
        <div class="operation-copy" role="status" aria-atomic="true">
          <div class="operation-heading">
            <strong>{feature.work?.title || feature.resultTitle || "Uninstall Apps"}</strong>
            {#if status}<span>{uninstallStatuses[status]}</span>{/if}
          </div>
          <p>{feature.work?.message ?? feature.result}</p>
        </div>
        {#if feature.queueRunning}
          <button class="button" disabled={feature.stopping} onclick={() => feature.cancelQueue()}>
            {feature.stopping ? "Stopping after this app…" : "Cancel queue"}
          </button>
        {:else if !feature.work}
          <button class="icon-button" aria-label="Dismiss result" onclick={() => feature.clearResult()}><X size={17} /></button>
        {/if}
      </div>
    {/if}

    <div class="tab-content inventory-content" hidden={feature.tab !== "installed"}>
      <section class="surface installed" aria-label="Installed applications" aria-busy={feature.loading}>
        <div class="inventory-header">
          <div class="inventory-heading">
            <div class="categories" role="group" aria-label="Application category">
              <button class:current-category={category === "windows"} aria-pressed={category === "windows"} onclick={() => setCategory("windows")}>Windows apps</button>
              <button class:current-category={category === "microsoft"} aria-pressed={category === "microsoft"} onclick={() => setCategory("microsoft")}>Microsoft Store</button>
            </div>
            <span class="inventory-count" aria-live="polite">
              {#if feature.loading}{feature.desktopPreview.length ? "Checking Microsoft Store…" : "Scanning…"}
              {:else}{shown.length.toLocaleString() + (shown.length === 1 ? " app" : " apps")}{/if}
            </span>
          </div>
          <div class="installed-toolbar">
            <div class="search">
              <Search size={17} />
              <input bind:this={searchInput} bind:value={query} placeholder="Search installed apps" aria-label="Search installed apps" />
              {#if query}<button type="button" class="inline-icon" aria-label="Clear search" title="Clear search" onclick={clearSearch}><X size={15} /></button>{/if}
            </div>
            <div class="inventory-tools">
              <div class="inventory-menu">
                <button class="tool-button" class:enabled-filter={filterCount > 0} aria-expanded={openMenu === "filters"} aria-controls="uninstall-filters"
                  onclick={() => openMenu = openMenu === "filters" ? null : "filters"}>
                  <SlidersHorizontal size={16} /> Filters
                  {#if filterCount}<span class="filter-count">{filterCount}</span>{/if}
                  <ChevronDown size={13} />
                </button>
                <div class="menu-panel" id="uninstall-filters" hidden={openMenu !== "filters"}>
                  {#if category === "windows"}<label><input type="checkbox" bind:checked={showDrivers} /> Driver packages</label>{/if}
                  <label><input type="checkbox" bind:checked={showComponents} /> System components</label>
                </div>
              </div>
              <button class="tool-button inline-icon refresh" aria-label="Refresh installed apps" title="Refresh installed apps"
                disabled={feature.loading || busy} onclick={() => feature.refresh()}><RefreshCw size={16} /></button>
              <button class="tool-button inline-icon" aria-label="Open Windows Installed Apps" title="Open Windows Installed Apps"
                onclick={() => void feature.open("installed")}><ExternalLink size={16} /></button>
            </div>
          </div>
          <label class="compact-sort"><span>Sort by</span>
            <select value={sort + (descending ? ":desc" : ":asc")} onchange={(event) => chooseSort(event.currentTarget.value)}>
              <option value="name:asc">Name (A–Z)</option>
              <option value="name:desc">Name (Z–A)</option>
              <option value="size:desc">Largest first</option>
              <option value="size:asc">Smallest first</option>
              <option value="date:desc">Newest first</option>
              <option value="date:asc">Oldest first</option>
            </select>
          </label>
        </div>
        {#if feature.queued.length}
          <div class="batch-bar">
            <div aria-live="polite"><strong>{feature.queued.length} selected</strong>{#if hiddenQueued}<small>{hiddenQueued} outside this view</small>{/if}</div>
            <div class="actions">
              <button class="text-button" disabled={busy} onclick={() => feature.clearQueue()}>Clear selection</button>
              {#if uninstallCount}
                <button class="button danger" disabled={blocked} onclick={(event) => startQueue(event.currentTarget)}><Trash2 size={15} /> Uninstall selected ({uninstallCount})</button>
              {/if}
            </div>
          </div>
        {/if}
        <div class="inventory-results">
        {#if category === "windows" && feature.desktopError}<p class="notice" role="status">{feature.desktopError}</p>{/if}
        {#if category === "microsoft" && feature.storeError}<p class="notice" role="status">{feature.storeError}</p>{/if}
        {#if shown.length}
          <table class="app-table" aria-label={categoryName}>
            <thead><tr>
              <th class="select-cell" scope="col">
                <input type="checkbox" aria-label="Select all available apps in this view" title="Select all available apps in this view"
                  checked={allVisibleSelected} disabled={blocked || !visibleChoices.length}
                  {@attach (node) => { node.indeterminate = selectedVisible > 0 && !allVisibleSelected; }}
                  onchange={(event) => feature.queueMany(visibleChoices, event.currentTarget.checked)} />
              </th>
              {#each columns as col (col.key)}
                <th class:metric={col.key !== "name"} class:size-cell={col.key === "size"} scope="col"
                    aria-sort={sort === col.key ? descending ? "descending" : "ascending" : undefined}>
                  <button class="column-sort" onclick={() => sortBy(col.key)}>
                    {col.label}
                    {#if sort !== col.key}<ArrowDownUp size={12} />
                    {:else if descending}<ArrowDown size={13} />
                    {:else}<ArrowUp size={13} />{/if}
                  </button>
                </th>
              {/each}
              <th class="row-action" scope="col"><span class="visually-hidden">Action</span></th>
            </tr></thead>
            <tbody>
              {#each shown as app (app.id)}
                {@render appRow(app)}
              {/each}
            </tbody>
          </table>
        {:else}
          <div class="inventory-empty">
            <span class="empty-icon">{#if query.trim()}<Search size={22} />{:else}<Package size={22} />{/if}</span>
            <strong>{feature.loading ? "Reading installed apps…" : query.trim() ? "No matches" : feature.checked ? "No apps in this view" : "Installed apps unavailable"}</strong>
            {#if !feature.loading}
              {#if query.trim()}
                <p>Try a different app name or publisher.</p>
                <button class="button" onclick={clearSearch}>Clear search</button>
              {:else if !feature.checked}
                <button class="button" disabled={busy} onclick={() => feature.refresh()}><RefreshCw size={15} /> Refresh list</button>
              {/if}
            {/if}
          </div>
        {/if}
        </div>
      </section>
    </div>
    <section class="tab-content" id="uninstall-tab-content-history" aria-label="Uninstall history" tabindex="-1" hidden={feature.tab !== "history"}>
      {#if visitedHistory || feature.tab === "history"}
        {@const HistoryPanel = historyPanel.loaded.history}
        {#if HistoryPanel}
          <HistoryPanel onBrowse={() => goToTab("installed")} onClean={cleanFromHistory} onCleanAll={cleanAllFromHistory} />
        {:else if feature.tab === "history"}{@render loadingPanel("history")}{/if}
      {/if}
    </section>
    <section class="tab-content" id="uninstall-tab-content-monitor" aria-label="Installation monitoring" tabindex="-1" hidden={feature.tab !== "monitor"}>
      {#if visitedMonitor || feature.tab === "monitor"}
        {@const MonitorPanel = monitorPanel.loaded.monitor}
        {#if MonitorPanel}<MonitorPanel />{:else if feature.tab === "monitor"}{@render loadingPanel("monitor")}{/if}
      {/if}
    </section>
    </div>
    {#if panel && !wide}
      {#if canClosePanel}
        <button class="panel-scrim" type="button" aria-label="Dismiss side panel" tabindex="-1" onclick={closePanel}></button>
      {:else}
        <div class="panel-scrim" aria-hidden="true"></div>
      {/if}
    {/if}
    <div class="panel-slot" inert={!panel}>
      <div class="side-panel surface" class:compact-panel={shownPanel?.kind === "monitorIntro"} id="uninstall-side-panel" role="region" aria-label="Uninstall Apps details and actions" tabindex="-1" bind:this={panelElement}>
        {#if shownPanel?.kind === "operation"}
          <UninstallOperationPanel operation={shownPanel.operation} onClose={closeOperation} onHistory={showOperationHistory} />
        {:else if shownPanel?.kind === "details"}
          {@render appDetails(shownPanel.app)}
        {:else if shownPanel?.kind === "monitorIntro"}
          <section class="monitor-intro" aria-labelledby="monitor-intro-title">
            <header>
              <span class="monitor-intro-icon"><Radar size={22} /></span>
              <button class="inline-icon" type="button" aria-label="Close automatic detection" disabled={feature.monitorBusy} onclick={closePanel}><X size={17} /></button>
            </header>
            <h2 id="monitor-intro-title">{feature.monitor?.active ? "Automatic detection is on" : "Detect new installations?"}</h2>
            {#if feature.monitor?.active}
              <p>MYLE will record supported installers while it’s open so it can find their leftovers when you uninstall.</p>
            {:else}
              <p>MYLE can record the files and Registry entries created by supported installers while it’s open. That helps it find what to clean up later.</p>
              <p class="monitor-intro-note">Logs stay on this PC. Windows may ask for administrator approval.</p>
            {/if}
            {#if feature.monitorBusy || feature.monitor?.starting}
              <p role="status">{feature.monitor?.awaitingApproval ? "Approve the Windows prompt to continue." : "Starting automatic detection…"}</p>
            {:else if feature.monitorActionError || feature.monitor?.error}
              <p class="notice error" role="alert">{feature.monitorActionError || feature.monitor?.error}</p>
            {:else if feature.monitor?.cancelled}
              <p role="status">Automatic detection didn’t start. You can try again.</p>
            {/if}
            <div class="monitor-intro-actions">
              {#if feature.monitor?.active}
                <button class="button" type="button" onclick={closePanel}>Done</button>
                <button class="button intro-primary" type="button" onclick={() => { dismissMonitorIntro(); void goToTab("monitor"); }}>View monitoring</button>
              {:else}
                <button class="button" type="button" disabled={feature.monitorBusy} onclick={closePanel}>Not now</button>
                <button class="button intro-primary" type="button" disabled={feature.monitorBusy || feature.monitor?.starting} onclick={enableMonitoring}>Enable automatic detection</button>
              {/if}
            </div>
          </section>
        {/if}
      </div>
    </div>
    </div>
  </div>
  {#if confirming}
    <ConfirmUninstall request={confirming} onCancel={cancelConfirmation} onConfirm={runOperation} />
  {:else if feature.cleanupRun}
    <CleanupDialog run={feature.cleanupRun} onClose={closeCleanup}>
      {#snippet actions()}
        {#if feature.cleanupRun?.canInspect}
          <button class="btn" type="button" disabled={feature.locked} onclick={() => feature.inspectCleanup()}>See kept items</button>
        {/if}
      {/snippet}
    </CleanupDialog>
  {:else if feature.preview}
    <LeftoverReview preview={feature.preview} error={feature.error} onClose={closeReview} onApply={applyReview} />
  {/if}
{/if}

{#snippet appDetails(selectedApp: InstalledApp)}
  {@const aboutUrl = webLink(selectedApp.aboutUrl)}
  {@const helpUrl = webLink(selectedApp.helpUrl)}
  {@const installPath = selectedApp.location ?? selectedApp.filesLocation}
  {@const dateNote = detailDateNote(selectedApp)}
  {@const sizeNote = detailSizeNote(selectedApp)}
  <section class="app-details" aria-labelledby="uninstall-details-title">
    <div class="detail-heading">
      {#key selectedApp.id}<InstalledIcon app={selectedApp} />{/key}
      <div class="detail-title">
        <h2 id="uninstall-details-title">{selectedApp.name}</h2>
        <span>{selectedApp.publisher || (selectedApp.steamStatus ? "Steam" : installTypes[selectedApp.kind])}</span>
      </div>
      <button class="inline-icon" aria-label="Close app details" title="Close app details" onclick={closeDetails}><X size={17} /></button>
    </div>
    {#key selectedApp.id}
      <div class="detail-body">
        {#if panel?.kind === "details" && feature.error}<p class="notice error" role="alert">{feature.error}</p>{/if}
        <dl class="detail-metrics">
          <div>
            <dt>{selectedApp.sizeSource === "steamEstimate" ? "Estimated install size" : "Installed size"}</dt>
            <dd title={sizeDetail(selectedApp)}>
              <strong>{selectedApp.sizePending && selectedApp.sizeBytes === null ? "Measuring…" : sizeLabel(selectedApp)}</strong>
              {#if sizeNote}<small>{sizeNote}</small>{/if}
              {#if selectedApp.folderSizeBytes !== undefined}<small>{formatBytes(selectedApp.folderSizeBytes)} in app folder</small>{/if}
            </dd>
          </div>
          <div>
            <dt>Installed on</dt>
            <dd title={dateDetail(selectedApp)}>
              <strong>{dateLabel(selectedApp, true)}</strong>
              {#if dateNote}<small>{dateNote}</small>{/if}
            </dd>
          </div>
        </dl>
        <dl class="detail-list">
          {#if selectedApp.version}<div><dt>Version</dt><dd>{selectedApp.version}</dd></div>{/if}
          <div><dt>Installed for</dt><dd>{selectedApp.scope === "machine" ? "All users" : "Current user"}</dd></div>
          <div><dt>App type</dt><dd>{selectedApp.startMenuOnly ? "Detected from Start Menu" : selectedApp.localFolderRemoval ? "Program folder without a Windows entry" : selectedApp.steamStatus ? "Steam app" : installTypes[selectedApp.kind]}</dd></div>
        </dl>
        <div class="install-path">
          <h3>{noLocalSteamFiles(selectedApp) ? "Last known installation location" : "Installation location"}</h3>
          {#if installPath}
            <code>{installPath}</code>
            <div class="location-actions">
              {#if !noLocalSteamFiles(selectedApp)}<button class="button folder-button" disabled={openingFolder} onclick={() => openFolder(selectedApp.id)}><FolderOpen size={16} /> Open folder</button>{/if}
              <button class="inline-icon" aria-label="Copy installation path" title="Copy installation path" onclick={() => copyPath(installPath)}><Copy size={15} /></button>
            </div>
          {:else}
            <p>Folder unavailable for this app.</p>
          {/if}
        </div>
        {#if aboutUrl || helpUrl}
          <div class="detail-links">
            {#if aboutUrl}<a href={aboutUrl} title={aboutUrl} target="_blank" rel="noopener noreferrer">Website <ExternalLink size={13} /></a>{/if}
            {#if helpUrl}<a href={helpUrl} title={helpUrl} target="_blank" rel="noopener noreferrer">Support <ExternalLink size={13} /></a>{/if}
          </div>
        {/if}
        {#if desktop && !selectedApp.startMenuOnly && !selectedApp.steamStatus && (selectedApp.kind === "win32" || selectedApp.kind === "msi") && !selectedApp.localFolderRemoval}
          <KernelDrivers appId={selectedApp.id} />
        {/if}
      </div>
    {/key}
    <div class="detail-footer">
      {#if selectedApp.protected || selectedApp.component}
        <span class="protected-note"><Shield size={16} /> {selectedApp.kind === "driver" ? "Managed by Windows" : selectedApp.component ? "System component" : "Protected application"}</span>
      {:else if selectedApp.canReviewStale}
      <button class="button" disabled={blocked} onclick={() => reviewStaleApp(selectedApp)}><FileSearch size={16} /> Review stale entry</button>
      {:else if selectedApp.canUninstall}
      <button class="button danger" disabled={blocked} onclick={() => startOperation(selectedApp)}><Trash2 size={16} /> {uninstallActionLabel(selectedApp)}</button>
      {:else if selectedApp.steamStatus}
        <p class="steam-status-note">{selectedApp.steamStatus === "filesOnly" ? "Files are present in the Steam library. Steam has no verified installation to uninstall." : "Steam has an entry for this app. Its local installation could not be verified."}</p>
      {:else}
        <p class="protected-note">A verified uninstaller is unavailable for this entry.</p>
      {/if}
      {#if selectedApp.canForce && !selectedApp.protected && !selectedApp.component}
        <button class="button" title="Remove the app’s Windows entry without running its uninstaller" disabled={blocked}
          onclick={(event) => forceUninstall(selectedApp, event.currentTarget)}><Wrench size={16} /> Force uninstall</button>
      {/if}
  </div>
  </section>
{/snippet}

{#snippet loadingPanel(tab: SecondaryTab)}
  {@const error = tab === "history" ? historyPanel.errors.history : monitorPanel.errors.monitor}
  {#if error}
    <p class="notice error" role="alert">{error}</p>
    <button class="button" onclick={() => loadPanel(tab)}>Try again</button>
  {:else}
    <p class="notice" role="status">Loading {tab === "history" ? "uninstall history" : "installation monitoring"}…</p>
  {/if}
{/snippet}

{#snippet appRow(app: InstalledApp)}
  {@const duplicate = (nameCounts.get(app.name.toLowerCase()) ?? 0) > 1}
  {@const description = [app.name, installationDetails(app), app.location, app.registration].filter(Boolean).join(", ")}
  <tr class:queued={queuedIds.has(app.id)} class:selected={panel?.kind === "details" && selectedAppId === app.id}>
    <td class="select-cell">
      <input type="checkbox" aria-label={"Select " + description}
        title={!app.canUninstall ? "No verified uninstall action" : undefined}
        disabled={blocked || !app.canUninstall} checked={queuedIds.has(app.id)}
        onchange={(event) => feature.queue(app.id, event.currentTarget.checked)} />
    </td>
    <td class="identity-cell">
      <button type="button" class="app-select" aria-expanded={panel?.kind === "details" && selectedAppId === app.id}
          aria-controls="uninstall-side-panel"
          aria-label={"App details for " + description}
          disabled={!feature.checked || !canClosePanel}
          onclick={(event) => toggleDetails(app, event.currentTarget)}>
        <span class="app-identity">
          <InstalledIcon {app} />
          <span class="identity-text">
            <strong title={app.name}>{app.name}</strong>
            <small title={installationDetails(app)}>{[app.publisher || (app.steamStatus ? "Steam" : ""), app.version].filter(Boolean).join(" · ") || types[app.kind]}</small>
            {#if noLocalSteamFiles(app)}<small class="steam-status-note">No local Steam files found</small>
            {:else if app.steamStatus === "filesOnly"}<small class="steam-status-note">{app.steamLocalRemoval ? "Steam files remain" : "Files found in Steam library"}</small>
            {:else if app.steamStatus === "unverified"}<small class="steam-status-note">Steam install unverified</small>{/if}
            {#if duplicate}<small class="duplicate" title={description}>{[app.location, app.registration].filter(Boolean).join(" · ")}</small>{/if}
            <small class="mobile-metrics"><span title={sizeDetail(app)}>Size {sizeLabel(app)}</span><span title={dateDetail(app)}>Installed {dateLabel(app)}</span></small>
          </span>
        </span>
      </button>
    </td>
    <td class="metric size-cell" title={[sizeDetail(app), app.filesLocation].filter(Boolean).join("\n")}>
      {sizeLabel(app)}
      {#if app.sizeSource === "steamEstimate"}<small class="metric-note">Steam estimate</small>{/if}
    </td>
    <td class="metric" title={dateDetail(app)}>{dateLabel(app)}</td>
    <td class="row-action">
      {#if app.protected || app.component}
        <span class="protected" title={app.kind === "driver" ? "Driver package managed by Windows" : app.protected ? "Protected by Windows or MYLE" : "System component"}><Shield size={16} /><span class="visually-hidden">{app.protected ? "Protected" : "System component"}</span></span>
      {:else if app.canForce}
        <!-- No uninstaller MYLE can run (or its file is missing): the row menu offers the force action. -->
        <Popover align="end">
          {#snippet trigger({ toggle, open })}
            <button class="row-button" type="button" aria-expanded={open} title={"More actions for " + app.name}
              aria-label={"More actions for " + description} disabled={blocked} onclick={toggle}><Ellipsis size={17} /></button>
          {/snippet}
          {#snippet children({ close })}
            <div class="row-menu">
              {#if app.canReviewStale}
                <button type="button" onclick={(event) => { const trigger = menuTrigger(event); close(); void reviewStaleApp(app, trigger); }}><FileSearch size={16} /> Review stale entry</button>
              {/if}
              {#if app.canUninstall}
                <button type="button" onclick={(event) => { const trigger = menuTrigger(event); close(); startOperation(app, trigger); }}><Trash2 size={16} /> {uninstallActionLabel(app)}</button>
              {/if}
              <button type="button" class="force-item" onclick={(event) => { const trigger = menuTrigger(event); close(); void forceUninstall(app, trigger); }}><Wrench size={16} /> Force uninstall</button>
            </div>
          {/snippet}
        </Popover>
      {:else if app.canReviewStale}
      <button class="row-button" title="Review stale entry" aria-label={"Review stale entry for " + description} disabled={blocked}
          onclick={(event) => reviewStaleApp(app, event.currentTarget)}><FileSearch size={17} /></button>
      {:else if app.canUninstall}
        {@const label = uninstallActionLabel(app)}
        {@const action = label === "Uninstall" ? label : label + " for"}
      <button class="row-button uninstall" title={action + " " + app.name} disabled={blocked} aria-label={action + " " + description} onclick={(event) => startOperation(app, event.currentTarget)}><Trash2 size={17} /></button>
      {:else if app.steamStatus === "filesOnly"}
      <button class="row-button" title="Open Steam folder" aria-label={"Open folder for " + app.name} disabled={openingFolder} onclick={() => openFolder(app.id)}><FolderOpen size={17} /></button>
      {:else if app.steamStatus}
        <span class="protected" title="A local Steam installation could not be verified">—</span>
      {:else}
        <span class="protected" title="A verified uninstaller is unavailable"><span aria-hidden="true">—</span><span class="visually-hidden">Uninstaller unavailable</span></span>
      {/if}
    </td>
  </tr>
{/snippet}

<style>
  .workspace {
    --uninstall-danger: color-mix(in srgb, var(--danger) 68%, var(--text-1));
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    gap: 14px;
    flex: 1 1 0;
    min-height: 0;
    min-width: 0;
    container: uninstaller / inline-size;
  }
  .workspace-columns {
    --rail-width: 384px;
    --rail-gap: 16px;
    position: relative;
    isolation: isolate;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
    overflow: clip;
    border-radius: 12px;
  }
  .workspace-main { display: flex; flex-direction: column; min-width: 0; min-height: 0; gap: 10px; }
  .tab-content { flex: 1 1 auto; min-height: 0; min-width: 0; overflow: auto; scrollbar-gutter: stable; }
  .tab-content[hidden] { display: none; }
  .inventory-content { overflow: clip; scrollbar-gutter: auto; }
  .panel-slot {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    z-index: 2;
    width: min(var(--rail-width), 100%);
    transform: translateX(100%);
    visibility: hidden;
    transition: transform var(--panel-motion) var(--ease-out), visibility 0s linear var(--panel-motion);
  }
  .panel-open .panel-slot { transform: none; visibility: visible; transition-delay: 0s; }
  .side-panel { height: 100%; min-width: 0; background: var(--solid-fill-top); border-color: var(--glass-border); }
  .side-panel:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }
  .panel-scrim { position: absolute; z-index: 1; inset: 0; background: var(--scrim); border: 0; }
  .wide.workspace-columns { grid-template-columns: minmax(0, 1fr) minmax(0, 0px); transition: grid-template-columns var(--panel-motion) var(--ease-out); }
  .wide.panel-open { grid-template-columns: minmax(0, 1fr) minmax(0, calc(var(--rail-width) + var(--rail-gap))); }
  .wide .panel-slot { position: static; width: auto; overflow: clip; transform: none; transition: none; visibility: visible; }
  .wide .side-panel { width: var(--rail-width); margin-inline-start: var(--rail-gap); }
  @media (prefers-reduced-motion: reduce) {
    .panel-slot, .wide.workspace-columns { transition: none; }
  }
  .surface { overflow: clip; }
  .actions { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; }
  .button, .icon-button { display: inline-flex; align-items: center; justify-content: center; gap: 7px; color: inherit; font: inherit; border: 1px solid var(--border, #3a3b50); background: var(--surface, transparent); border-radius: 8px; padding: 7px 11px; cursor: pointer; }
  button:disabled { opacity: .52; cursor: default; }
  button:focus-visible, input:focus-visible { outline: 2px solid var(--accent, #8b83ff); outline-offset: 2px; }
  .section-header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 14px; }
  .section-header :global(.page-header) { margin: 0; }
  .section-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-inline-start: auto; }
  .manage-menu { margin-inline-start: auto; z-index: 4; }
  .section-actions .tool-button { min-height: 36px; }
  .back-button { min-height: 36px; }
  .back-button:hover { background: var(--hover); }
  .side-panel.compact-panel { height: auto; max-height: 100%; overflow: auto; }
  .monitor-intro { padding: 20px; }
  .monitor-intro header { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; }
  .monitor-intro-icon { display: grid; place-items: center; width: 46px; height: 46px; border-radius: 12px; color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .15); }
  .monitor-intro h2 { margin: 15px 0 7px; font-size: 1.15rem; overflow-wrap: anywhere; }
  .monitor-intro p { margin: 0 0 10px; color: var(--text-2); line-height: 1.5; overflow-wrap: anywhere; }
  .monitor-intro .monitor-intro-note { font-size: .87rem; }
  .monitor-intro-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-block-start: 18px; }
  .monitor-intro-actions .button { min-height: 38px; }
  .monitor-intro-actions .intro-primary { background: var(--btn-primary); color: var(--btn-primary-text); }
  .intro-primary:hover:not(:disabled) { background: var(--btn-primary-hover); }
  input[type="checkbox"] { flex: none; }
  strong { font-weight: 650; }
  small { color: var(--muted, #a4a5ba); font-size: .85rem; }
  small { display: block; margin-top: 4px; }
  .live { width: 7px; height: 7px; border-radius: 50%; background: #49cda2; }
  .notice { padding: 12px 15px; margin: 0; overflow-wrap: anywhere; }
  .notice { border: 1px solid var(--border, #3a3b50); border-radius: 8px; }
  .notice.error, .danger { color: var(--danger, #fa8b9f); }
  .notice.elevated { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
  .notice.elevated p { flex: 1 1 260px; margin: 0; }
  .notice.elevated > :global(svg) { flex: none; color: var(--accent); }
  .operation-panel {
    --operation-tone: var(--text-2);
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border-inline-start: 3px solid var(--operation-tone);
  }
  .operation-panel[data-tone="active"] { --operation-tone: rgb(var(--accent-soft-rgb)); }
  .operation-panel[data-tone="success"] { --operation-tone: var(--ok); }
  .operation-panel[data-tone="attention"] { --operation-tone: var(--warn); }
  .operation-icon {
    flex: none;
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border-radius: 9px;
    color: var(--operation-tone);
    background: color-mix(in srgb, var(--operation-tone) 13%, transparent);
  }
  .operation-spinner { display: flex; animation: operation-spin 1.15s linear infinite; }
  @keyframes operation-spin { to { transform: rotate(1turn); } }
  @media (prefers-reduced-motion: reduce) { .operation-spinner { animation: none; } }
  .operation-copy { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .operation-heading { display: flex; align-items: baseline; gap: 4px 10px; flex-wrap: wrap; }
  .operation-heading span { color: var(--operation-tone); font-size: .82rem; }
  .operation-copy p { margin: 3px 0 0; color: var(--text-2); }
  @container uninstaller (max-width: 470px) {
    .operation-panel { flex-wrap: wrap; }
    .operation-copy { flex-basis: calc(100% - 50px); }
    .operation-panel > button { margin-inline-start: auto; }
  }
  .detail-footer .danger, .batch-bar .danger {
    color: var(--uninstall-danger);
    border-color: color-mix(in srgb, var(--danger) 34%, transparent);
    background: color-mix(in srgb, var(--danger) 7%, transparent);
  }
  .detail-footer .danger:hover:not(:disabled), .batch-bar .danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .app-details { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  .detail-body { flex: 1 1 auto; min-height: 0; overflow: auto; scrollbar-gutter: stable; overscroll-behavior: contain; }
  .inventory-header {
    display: grid;
    gap: 13px;
    padding: 16px 18px;
  }
  .inventory-heading, .installed-toolbar, .inventory-tools, .batch-bar { display: flex; align-items: center; gap: 8px; }
  .inventory-heading, .batch-bar { justify-content: space-between; flex-wrap: wrap; }
  .inventory-count { color: var(--text-2); font-size: .82rem; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .categories {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    padding: 3px;
    border-radius: 9px;
    background: var(--input-fill);
  }
  .categories button, .tool-button, .inline-icon, .text-button, .column-sort, .row-button, .tools-menu button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 7px;
    border: 0;
    background: transparent;
    color: var(--text-2);
    font: inherit;
    cursor: pointer;
  }
  .categories button { min-height: 35px; border-radius: 7px; padding: 4px 12px; font-size: .9rem; font-weight: 700; }
  .categories .current-category { color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .16); }
  .categories button:hover:not(.current-category), .inline-icon:hover:not(:disabled), .text-button:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text-1);
  }
  .installed-toolbar { flex-wrap: wrap; }
  .search {
    display: flex;
    align-items: center;
    gap: 9px;
    flex: 1 1 170px;
    min-width: 0;
    min-height: 43px;
    padding: 3px 8px 3px 11px;
    border: 1px solid var(--glass-border);
    border-radius: 8px;
    background: var(--input-fill);
    color: var(--text-2);
  }
  .search:focus-within { border-color: var(--accent); }
  .search input { flex: 1; min-width: 0; padding: 3px 0; background: transparent; border: 0; color: var(--text-1); font: inherit; outline: 0; }
  .search input:focus-visible { outline: 0; }
  .search input::placeholder { color: var(--text-3); opacity: 1; }
  .inventory-tools { flex: none; margin-inline-start: auto; }
  .tool-button {
    min-height: 43px;
    border: 1px solid var(--glass-border);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: .86rem;
    color: var(--text-1);
  }
  .tool-button:hover:not(:disabled), .tool-button[aria-expanded="true"] { background: var(--hover); }
  .tool-button.enabled-filter { color: rgb(var(--accent-soft-rgb)); border-color: rgb(var(--accent-rgb) / .42); }
  .inline-icon { flex: none; width: 31px; height: 31px; padding: 0; border-radius: 7px; }
  .tool-button.inline-icon { width: 43px; height: 43px; padding: 0; border-radius: 8px; }
  .inventory-menu { position: relative; }
  .filter-count { font-size: .75rem; min-width: 18px; text-align: center; padding: 1px 3px; border-radius: 5px; background: rgb(var(--accent-rgb) / .19); }
  .menu-panel {
    position: absolute;
    z-index: 4;
    inset-block-start: calc(100% + 6px);
    inset-inline-end: 0;
    width: max-content;
    padding: 5px;
    background: var(--float-bg);
    border: 1px solid var(--glass-border);
    border-radius: 9px;
    box-shadow: var(--elev-2);
  }
  .menu-panel label, .tools-menu button {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 8px;
    width: 100%;
    min-height: 35px;
    padding: 5px 9px;
    border-radius: 5px;
    color: var(--text-1);
    cursor: pointer;
  }
  .menu-panel label:hover, .tools-menu button:hover:not(:disabled) { background: var(--hover); }
  .menu-panel label:has(input:focus-visible) { background: var(--hover); }
  .tools-menu button:last-child { border-block-start: 1px solid var(--glass-border); border-radius: 0 0 5px 5px; }
  .batch-bar {
    padding: 9px 16px;
    border-block-start: 1px solid var(--glass-border);
    background: rgb(var(--accent-rgb) / .09);
    color: rgb(var(--accent-soft-rgb));
  }
  .batch-bar > div:first-child { display: flex; align-items: baseline; flex-wrap: wrap; gap: 6px 10px; }
  .batch-bar small { margin: 0; color: var(--text-2); }
  .text-button { padding: 7px 9px; border-radius: 7px; font-size: .86rem; }
  .inventory-empty { display: grid; place-items: center; gap: 10px; padding: 38px 16px; border-top: 1px solid var(--glass-border); text-align: center; }
  .inventory-empty p { margin: 0; color: var(--text-2); font-size: .86rem; }
  .empty-icon { display: grid; place-items: center; width: 43px; height: 43px; border-radius: 10px; color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .12); }

  .app-table { width: 100%; border-collapse: separate; border-spacing: 0; table-layout: fixed; }
  .app-table th, .app-table td { border-top: 1px solid var(--glass-border); }
  .app-table th {
    position: sticky;
    top: 0;
    z-index: 1;
    color: var(--text-2);
    background: var(--bar-fill);
    font-weight: 500;
    text-align: left;
  }
  .column-sort { gap: 6px; min-height: 42px; padding: 4px 0; font-size: .87rem; }
  .column-sort:hover, [aria-sort] .column-sort { color: rgb(var(--accent-soft-rgb)); }
  .select-cell { width: 48px; padding-inline-start: 16px; }
  .select-cell input { width: 18px; height: 18px; vertical-align: middle; margin: 0; cursor: pointer; }
  .app-table tbody tr.selected td:first-child { box-shadow: inset 2px 0 var(--accent); }
  .identity-cell { padding: 0 12px 0 0; }
  .app-select { display: block; width: 100%; min-height: 70px; padding: 10px 0; border: 0; border-radius: 6px; background: transparent; color: inherit; text-align: left; font: inherit; cursor: pointer; }
  .app-select:focus-visible { outline-offset: -1px; }
  .app-identity { display: flex; align-items: center; gap: 13px; min-width: 0; }
  .app-identity :global(.app-icon) { width: 42px; height: 42px; border-radius: 10px; }
  .app-identity :global(.app-icon img) { width: 30px; height: 30px; }
  .identity-text { flex: 1; min-width: 0; }
  .identity-text strong, .identity-text small { display: block; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .identity-text strong { font-size: 1.02rem; }
  .identity-text small { font-size: .85rem; margin-top: 2px; color: var(--text-2); }
  .identity-text .duplicate { margin-top: 4px; white-space: normal; overflow-wrap: anywhere; }
  .app-select:hover strong, tr.selected .app-select strong { color: rgb(var(--accent-soft-rgb)); }
  .app-table .metric { width: 108px; white-space: nowrap; font-size: .94rem; font-variant-numeric: tabular-nums; }
  .app-table .size-cell { width: 106px; }
  .metric-note { display: block; color: var(--text-2); font-size: .73rem; }
  .app-table .row-action { width: 57px; text-align: center; }
  .app-table tbody tr:hover { background: rgb(var(--accent-rgb) / .045); }
  .app-table tr.queued { background: rgb(var(--accent-rgb) / .07); }
  .app-table tr.selected { background: rgb(var(--accent-rgb) / .13); }
  .row-button, .protected { display: inline-grid; width: 38px; height: 38px; place-items: center; padding: 0; border-radius: 8px; color: var(--text-2); }
  .row-button:hover:not(:disabled) { color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .11); }
  .row-button.uninstall:hover:not(:disabled) { color: var(--uninstall-danger); background: color-mix(in srgb, var(--danger) 11%, transparent); }
  .identity-text .mobile-metrics, .compact-sort { display: none; }
  .compact-sort { align-items: center; gap: 9px; color: var(--text-2); font-size: .88rem; }
  .compact-sort select { min-width: 0; padding: 5px 8px; color: var(--text-1); border: 1px solid var(--glass-border); border-radius: 7px; background: var(--input-fill); }
  .installed { display: flex; flex-direction: column; min-width: 0; height: 100%; overflow: visible; background: var(--solid-fill-top); }
  .inventory-results { flex: 1 1 auto; min-height: 0; overflow: auto; scrollbar-gutter: stable; border-radius: 0 0 10px 10px; }
  @container uninstaller (width < 535px) {
    .app-table .metric { display: none; }
    .identity-text .mobile-metrics { display: flex; gap: 1px 9px; flex-wrap: wrap; white-space: normal; }
    .compact-sort { display: flex; }
    .app-table .row-action { width: 46px; }
    .select-cell { width: 35px; padding-inline-start: 8px; }
  }
  @container uninstaller (width < 390px) {
    .search { flex-basis: 100%; }
  }
  .detail-heading { display: flex; align-items: flex-start; gap: 12px; padding: 17px; border-bottom: 1px solid var(--glass-border); }
  .detail-heading :global(.app-icon) { width: 50px; height: 50px; border-radius: 11px; }
  .detail-heading :global(.app-icon img) { width: 33px; height: 33px; }
  .detail-title { display: grid; gap: 4px; flex: 1; min-width: 0; }
  .detail-title h2 { margin: 0; font-size: 1.12rem; line-height: 1.2; overflow-wrap: anywhere; }
  .detail-title span { color: var(--text-2); font-size: .8rem; }
  .detail-heading .inline-icon { margin: -4px -4px 0 0; }
  .detail-body { padding: 16px; }
  .detail-metrics {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    margin: 0 0 16px;
  }
  .detail-metrics > div { min-width: 0; background: var(--input-fill); border: 1px solid var(--glass-border); border-radius: 8px; padding: 9px; }
  .detail-metrics dd { font-variant-numeric: tabular-nums; }
  .detail-metrics strong { font-size: .95rem; }
  .detail-metrics small { color: var(--text-2); font-size: .73rem; line-height: 1.25; }
  .detail-list { display: grid; gap: 7px; margin: 0; }
  .detail-list div { display: grid; grid-template-columns: minmax(78px, .7fr) minmax(0, 1fr); align-items: baseline; gap: 8px; }
  .detail-list dt { margin: 0; }
  .app-details dt { color: var(--text-2); font-size: .79rem; margin-bottom: 4px; }
  .app-details dd { margin: 0; overflow-wrap: anywhere; font-size: .88rem; }
  .install-path {
    display: grid;
    gap: 7px;
    margin-top: 13px;
    padding: 10px;
    border: 1px solid var(--glass-border);
    border-radius: 8px;
    background: var(--input-fill);
  }
  .install-path h3 { margin: 0; font-size: .87rem; }
  .install-path p { margin: 0; color: var(--text-2); font-size: .8rem; }
  .install-path code { min-width: 0; overflow-wrap: anywhere; color: var(--text-2); font: .76rem/1.45 var(--font-mono); user-select: text; }
  .location-actions { display: flex; align-items: center; gap: 6px; }
  .folder-button { color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .12); font-size: .84rem; padding: 5px 9px; }
  .folder-button:hover:not(:disabled) { background: rgb(var(--accent-rgb) / .20); }
  .detail-links { display: flex; gap: 7px; flex-wrap: wrap; margin-top: 12px; }
  .detail-links a {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-height: 30px;
    padding: 3px 8px;
    color: rgb(var(--accent-soft-rgb));
    border: 1px solid var(--glass-border);
    border-radius: 7px;
    font-size: .83rem;
    text-decoration: none;
  }
  .detail-links a:hover { background: var(--hover); }
  .detail-footer { display: flex; flex-wrap: wrap; gap: 8px; padding: 13px 17px; border-top: 1px solid var(--glass-border); }
  .detail-footer > .button { flex: 1 1 150px; }
  .row-menu {
    display: grid;
    min-width: 190px;
    padding: 5px;
    background: var(--float-bg);
    border: 1px solid var(--glass-border);
    border-radius: 9px;
    box-shadow: var(--elev-2);
  }
  .row-menu button {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 35px;
    padding: 5px 9px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--text-1);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .row-menu button:hover:not(:disabled), .row-menu button:focus-visible { background: var(--hover); }
  .row-menu .force-item { color: var(--uninstall-danger); }
  .protected-note { display: inline-flex; align-items: center; gap: 8px; color: var(--text-2); font-size: .85rem; }
  .steam-status-note, .identity-text .steam-status-note { color: var(--warn); font-size: .82rem; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  @media (max-height: 560px) {
    .workspace { gap: 10px; }
    .detail-heading, .detail-footer { padding-block: 10px; }
    .detail-heading :global(.app-icon) { width: 40px; height: 40px; }
  }
</style>
