import { confirm } from "../../../lib/confirm.svelte";
import { operationGate } from "../../../lib/operation-gate.svelte";
import { readJson, writeJson } from "../../../lib/storage";
import type { CleanupDetail, CleanupRun } from "../../../lib/components/CleanupDialog.svelte";
import { api, type AppliedCleanup, type History, type InstalledApp, type Job, type LiveFinding, type MeasuredSize, type MonitorLog, type MonitorStatus, type Preview, type Progress, type ReviewProgress, type Status, type WindowsTool } from "./api";
import type { UninstallOptions } from "./options";
import { uninstallOutcomeCopy } from "./result-copy";

const owner = "uninstall-apps";
const inventoryMaxAge = 2 * 60_000;
/** Folder sizes this PC measured, so that the next list need not read every app's folder again. */
const sizesKey = "myle.uninstall.sizes";
const sizeMaxAge = 24 * 60 * 60_000;
type KnownSize = Pick<MeasuredSize, "sizeBytes" | "sizeSource"> & { at: number };
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
const steamLocalNotice = "MYLE moves any identified leftover Steam installation folder to the Recycle Bin, including saves kept inside it. If the app has a matching Windows uninstall entry, MYLE removes that entry too.";
const steamEntryNotice = "MYLE found no local game files. It will remove the outdated Windows entry for this Steam app.";
const obsNotice = "MYLE moves this installation folder to the Recycle Bin. Shared OBS settings are kept.";
const folderNotice = "Windows has no uninstaller for this program. MYLE moves its folder to the Recycle Bin, then looks for leftovers.";
const folderNotices = (apps: InstalledApp[]) => {
  const folders = apps.filter(app => app.localFolderRemoval);
  return [folders.some(isObsFolder) ? obsNotice : "", folders.some(app => !isObsFolder(app)) ? folderNotice : ""];
};
const isObsFolder = (app: InstalledApp) => app.id.startsWith("obs-folder:");
const steamEntryOnly = (app: InstalledApp) => app.steamLocalRemoval === true && app.steamStatus === "noFiles";
// The page passes the remembered choices (options.ts); these are the agreed defaults.
const defaultOptions = (): UninstallOptions => ({ restorePoint: false, autoCleanup: true });
const liveLimit = 120;
export const recheckableStatuses = new Set<Status>([
  "needsSettings", "stillInstalled", "awaitingLauncher", "verificationUnavailable", "rebootRequired",
]);

interface UninstallRequest {
  apps: InstalledApp[];
  title: string;
  label: string;
  notices: string[];
  queued: boolean;
  options: UninstallOptions;
  /** Force uninstall: remove the app's entry instead of running its uninstaller. */
  force?: boolean;
}

export interface UninstallOperation {
  request: UninstallRequest | null;
  title: string;
  phase: "confirm" | "running" | "restoreIssue" | "finished";
  restoreIssue: string;
  review: Preview | null;
  jobId: string | null;
  currentApp: number;
  /** How far the current app has come (0–1), for the progress bar. */
  progress: number;
  totalFound: number;
  scanComplete: boolean;
  findings: LiveFinding[];
  /** One result per app once the run ends (a single uninstall included). */
  queueResults: Job[];
}

function operationFor(title: string, request: UninstallRequest | null = null): UninstallOperation {
  return { request, title, phase: request ? "confirm" : "running", restoreIssue: "", review: null,
    jobId: null, currentApp: 0, progress: 0, totalFound: 0, scanComplete: false, findings: [], queueResults: [] };
}

/** A measured size takes over, except where Adobe's own, larger figure stays beside it. */
function showSize(app: InstalledApp, size: Pick<MeasuredSize, "sizeBytes" | "sizeSource">) {
  if (app.sizeSource === "adobeInstaller" && size.sizeSource === "installFolder" &&
      app.sizeBytes !== null && app.sizeBytes > size.sizeBytes) {
    app.folderSizeBytes = size.sizeBytes;
  } else {
    app.sizeBytes = size.sizeBytes;
    app.sizeSource = size.sizeSource;
  }
}

export function uninstallActionLabel(app: InstalledApp) {
  if (steamEntryOnly(app)) return "Remove Steam entry";
  return app.localFolderRemoval || app.steamLocalRemoval ? "Remove files" : "Uninstall";
}

const startedMessage = {
  uninstall: "Running the registered uninstaller…",
  steam: "Opening Steam’s uninstall dialog…",
  steamEntry: "Removing the outdated Windows entry…",
  localFiles: "Moving the installation files to the Recycle Bin…",
  force: "Removing the app’s Windows entry…",
};
/** Where each step leaves the current app on the progress bar. */
const stepProgress = { started: .05, waitingForSteam: .15, verifying: .45, scanningLeftovers: .6, cleaningLeftovers: .8, finished: 1 } as const;

class UninstallState {
  apps = $state<InstalledApp[]>([]);
  desktopPreview = $state<InstalledApp[]>([]);
  history = $state<History>({ jobs: [], changes: [] });
  preview = $state<Preview | null>(null);
  cleanupRun = $state<(CleanupRun & { canInspect?: boolean }) | null>(null);
  #cleanupJobIds: string[] | undefined;
  monitor = $state<MonitorStatus | null>(null);
  logs = $state<MonitorLog[]>([]);
  selected = $state<string[]>([]);
  queued = $state<string[]>([]);
  tab = $state<"installed" | "history" | "monitor">("installed");
  loading = $state(false);
  busy = $state(false);
  historyLoading = $state(false);
  historyReadError = $state("");
  queueRunning = $state(false);
  stopping = $state(false);
  monitorAction = $state<"start" | "stop" | null>(null);
  readonly monitorBusy = $derived(this.monitorAction !== null);
  monitorRefreshing = $state(false);
  monitorLogsLoaded = $state(false);
  monitorReadError = $state("");
  monitorActionError = $state("");
  checked = $state(false);
  error = $state("");
  desktopError = $state("");
  storeError = $state("");
  result = $state("");
  resultTitle = $state("");
  resultStatus = $state<Status | null>(null);
  work = $state<{ title: string; message: string } | null>(null);
  operation = $state<UninstallOperation | null>(null);
  readonly locked = $derived(this.busy || operationGate.lockedFor(owner));
  #sizeScan: string | null = null;
  #knownSizes: Record<string, KnownSize> | null = null;
  /** Apps of this list whose known size stands, so they are not measured. */
  #keptSizes = new Set<string>();
  #measurement: { scan: string; done: Promise<void> } | null = null;
  #inventoryReadAt: number | null = null;
  #inventoryRequest: Promise<void> | null = null;
  #historyRequest = 0;
  #monitorRequest = 0;

  /** The list only: folders are measured once the page is opened. */
  async preload(signal?: AbortSignal) {
    if (signal?.aborted || this.locked || this.checked) return;
    await this.#loadInventory();
  }

  async load() {
    if (this.#inventoryRequest) {
      await this.#inventoryRequest;
    } else if (this.#inventoryReadAt === null || performance.now() - this.#inventoryReadAt >= inventoryMaxAge) {
      await this.#loadInventory();
    }
    void this.#measurePendingSizes();
  }

  /** Reads the list again. The sizes it knows stay on screen; `measure` checks them all anew. */
  async refresh(measure = true) {
    await this.#loadInventory(measure);
    void this.#measurePendingSizes();
  }

  #loadInventory(measure = false): Promise<void> {
    return this.#inventoryRequest ??= this.#readInventory(measure).finally(() => {
      this.#inventoryRequest = null;
    });
  }

  #showKnownSizes(measure: boolean) {
    this.#knownSizes ??= readJson<Record<string, KnownSize>>(sizesKey, {}, value => typeof value === "object" && value !== null && !Array.isArray(value));
    this.#keptSizes.clear();
    const now = Date.now();
    for (const app of this.apps) {
      const known = app.sizePending ? this.#knownSizes[app.id] : undefined;
      if (!known || !Number.isFinite(known.sizeBytes)) continue;
      showSize(app, known);
      if (measure || known.at > now || now - known.at >= sizeMaxAge) continue;
      app.sizePending = false;
      this.#keptSizes.add(app.id);
    }
  }

  #rememberSizes(measured: MeasuredSize[]) {
    if (!measured.length) return;
    const at = Date.now();
    const known = { ...this.#knownSizes };
    for (const { appId, sizeBytes, sizeSource } of measured) known[appId] = { sizeBytes, sizeSource, at };
    const listed = new Set(this.apps.map(app => app.id));
    this.#knownSizes = Object.fromEntries(Object.entries(known).filter(([id]) => listed.has(id)));
    writeJson(sizesKey, this.#knownSizes);
  }

  async #readInventory(measure: boolean) {
    this.loading = true;
    this.error = "";
    let acceptingPreview = !this.checked;
    try {
      const inventory = await api.list((apps) => {
        if (acceptingPreview) this.desktopPreview = apps;
      });
      this.apps = inventory.apps;
      this.#showKnownSizes(measure);
      this.desktopError = inventory.desktopError ?? "";
      this.storeError = inventory.storeError ?? "";
      const selectable = new Set(this.apps.filter(app => app.canUninstall).map(app => app.id));
      this.queued = this.queued.filter(id => selectable.has(id));
      this.checked = true;
      this.#inventoryReadAt = performance.now();
      this.#sizeScan = inventory.sizeScanId;
    } catch (error) {
      this.error = errorText(error);
    } finally {
      acceptingPreview = false;
      this.desktopPreview = [];
      this.loading = false;
    }
  }

  #measurePendingSizes() {
    const scan = this.#sizeScan;
    if (!scan || !this.apps.some(app => app.sizePending)) return;
    if (this.#measurement?.scan === scan) return this.#measurement.done;
    const done = this.#readSizes(scan);
    this.#measurement = { scan, done };
    return done;
  }

  async #readSizes(scan: string) {
    const apply = (size: MeasuredSize) => {
      if (scan !== this.#sizeScan) return;
      const app = this.apps.find(app => app.id === size.appId && app.sizePending);
      if (!app) return;
      showSize(app, size);
      app.sizePending = false;
    };
    const measured = await api.sizes(scan, apply, [...this.#keptSizes]).catch(() => []);
    if (scan !== this.#sizeScan) return;
    for (const size of measured) apply(size);
    for (const app of this.apps) app.sizePending = false;
    this.#rememberSizes(measured);
  }

  async refreshHistory() {
    const request = ++this.#historyRequest;
    this.historyLoading = true;
    try {
      const history = await api.history();
      if (request !== this.#historyRequest) return;
      this.history = history;
      this.historyReadError = "";
    } catch (error) {
      if (request === this.#historyRequest) this.historyReadError = errorText(error);
    } finally {
      if (request === this.#historyRequest) this.historyLoading = false;
    }
  }

  async #action(work: () => Promise<void>) {
    if (this.locked || !operationGate.begin(owner)) return;
    this.busy = true;
    this.error = "";
    this.clearResult();
    try { await work(); }
    catch (error) { this.error = errorText(error); }
    finally {
      this.busy = false;
      this.work = null;
      operationGate.end(owner);
    }
  }

  queue(id: string, checked: boolean) {
    this.queueMany([id], checked);
  }

  queueMany(ids: string[], checked: boolean) {
    if (this.locked) return;
    const queued = new Set(this.queued);
    for (const id of ids) {
      if (checked) queued.add(id);
      else queued.delete(id);
    }
    this.queued = [...queued];
  }

  clearQueue() {
    if (!this.locked) this.queued = [];
  }

  #recordProgress(event: Progress) {
    const operation = this.operation;
    if (operation && event.kind in stepProgress) operation.progress = stepProgress[event.kind as keyof typeof stepProgress];
    if (event.kind === "started") {
      this.work = { title: event.appName, message: event.action === "uninstall" ? `Uninstalling ${event.appName}…` : startedMessage[event.action] ?? startedMessage.uninstall };
      if (operation) {
        operation.jobId = event.jobId;
        operation.currentApp = event.index === undefined ? operation.currentApp + 1 : event.index + 1;
        operation.totalFound = 0;
        operation.scanComplete = false;
        operation.findings = [];
      }
    }
    else if (event.kind === "waitingForSteam") this.work = { title: event.appName, message: "Waiting for Steam… Finish uninstalling in Steam. MYLE is checking for removal." };
    else if (event.kind === "verifying" && this.work) this.work.message = "Verifying the removal…";
    else if (event.kind === "scanningLeftovers") this.work = { title: event.appName, message: "Scanning for leftovers…" };
    else if (event.kind === "cleaningLeftovers") this.work = { title: event.appName, message: "Removing verified leftovers…" };
    else if (event.kind === "leftoversFound" && operation && (!operation.jobId || operation.jobId === event.jobId)) {
      operation.jobId = event.jobId;
      operation.totalFound = event.total;
      operation.scanComplete = event.complete;
      operation.findings = event.complete ? event.findings : [...event.findings.slice().reverse(), ...operation.findings].slice(0, liveLimit);
    } else if (event.kind === "leftoverHandled" && operation?.jobId === event.jobId) {
      const finding = operation.findings.find(item => item.key === event.key);
      if (finding) finding.status = event.status;
    }
  }

  clearResult() {
    this.result = "";
    this.resultTitle = "";
    this.resultStatus = null;
  }

  #showResult(job: Job) {
    if (this.operation) this.operation.jobId = job.id;
    this.resultTitle = job.name;
    this.resultStatus = job.status;
    this.result = uninstallOutcomeCopy(job).message;
    const cleanup = job.cleanup;
    if (!cleanup) return;
    if (cleanup.removed) this.result += cleanup.removed === 1
      ? " 1 leftover removed automatically."
      : " " + cleanup.removed + " leftovers removed automatically.";
    if (cleanup.alreadyGone) this.result += ` Already gone (${cleanup.alreadyGone}).`;
    if (cleanup.scheduled) this.result += ` Pending restart (${cleanup.scheduled}).`;
    if (cleanup.remaining) this.result += " " + cleanup.remaining + (cleanup.remaining === 1 ? " leftover to check." : " leftovers to check.");
    else if (!cleanup.removed && !cleanup.alreadyGone && !cleanup.scheduled && !cleanup.error) this.result += " No verified leftovers found.";
    if (cleanup.error) this.result += " Cleanup could not finish. " + cleanup.error;
    else if (cleanup.failed) this.result += " See History for the items MYLE couldn't remove.";
    if (cleanup.preview?.findings.length) {
      if (this.operation) this.operation.review = cleanup.preview;
      else this.#showPreview(cleanup.preview);
    }
  }

  async #checkLeftovers(job: Job) {
    this.work = { title: job.name, message: "Looking for leftovers…" };
    const preview = await api.preview(job.id);
    if (preview.findings.length) {
      if (this.operation) this.operation.review = preview;
      else this.#showPreview(preview);
    }
    else this.result = [this.result, "No verified leftovers found."].filter(Boolean).join(" ");
  }

  /** Opens the confirmation for one app. `options` are the remembered choices. */
  start(app: InstalledApp, options = defaultOptions()) {
    if (this.locked || !app.canUninstall) return;
    const label = uninstallActionLabel(app);
    this.error = "";
    this.closePreview();
    this.clearResult();
    this.operation = operationFor(app.name, {
      apps: [app], title: label + (label === "Uninstall" ? " " : " for ") + app.name + "?", label,
      notices: [
        app.quietUninstaller ? "The registered uninstaller may run without showing a window." : "",
        steamEntryOnly(app) ? steamEntryNotice : app.steamLocalRemoval ? steamLocalNotice : app.steamStatus ? "Steam may ask for confirmation to remove this app." : "",
        ...folderNotices([app]),
      ].filter(Boolean), queued: false, options,
    });
  }

  /** Asks (danger) before a force uninstall of a `canForce` app, then prepares it to run. */
  async forceUninstall(app: InstalledApp, options = defaultOptions()) {
    if (this.locked || !app.canForce) return false;
    if (!await confirm({
      title: `Force uninstall ${app.name}?`,
      message: "MYLE will not run the app’s uninstaller. It removes the app’s entry from Windows’ installed apps, then scans for leftovers. Use this only when the uninstaller is missing or broken.",
      confirmLabel: "Force uninstall", danger: true,
    }) || this.locked) return false;
    this.error = "";
    this.closePreview();
    this.clearResult();
    this.operation = operationFor(app.name, {
      apps: [app], title: `Force uninstall ${app.name}?`, label: "Force uninstall",
      notices: [], queued: false, options, force: true,
    });
    return true;
  }

  /** Opens the confirmation for the selected apps. `options` are the remembered choices. */
  batch(options = defaultOptions()) {
    if (this.locked || !this.queued.length) return;
    const removable = new Map(this.apps.filter(app => app.canUninstall).map(app => [app.id, app]));
    const queued = this.queued.flatMap(id => removable.get(id) ?? []);
    if (!queued.length) return;
    const includesQuiet = queued.some(app => app.quietUninstaller);
    const includesSteamClient = queued.some(app => app.steamStatus && !app.steamLocalRemoval);
    this.error = "";
    this.closePreview();
    this.clearResult();
    this.operation = operationFor("Uninstall queue", {
      apps: queued, title: "Run the uninstall queue?", label: "Uninstall",
      notices: [queued.length === 1 ? "MYLE will remove the selected app." : `MYLE will remove ${queued.length} apps one at a time.`,
        includesQuiet ? "Some registered uninstallers may run without showing a window." : "",
        includesSteamClient ? "Steam may ask for confirmation to remove its apps." : "",
        queued.some(steamEntryOnly) ? "Outdated Windows entries for Steam apps with no local game files will be removed." : "",
        queued.some(app => app.steamLocalRemoval && !steamEntryOnly(app)) ? steamLocalNotice : "",
        ...folderNotices(queued),
      ].filter(Boolean), queued: true, options,
    });
  }

  dismissOperation() {
    if (this.operation?.phase === "running") return;
    this.operation = null;
    this.clearResult();
    this.error = "";
  }

  setOperationOption(option: keyof UninstallRequest["options"], checked: boolean) {
    if (this.operation?.phase === "confirm" && this.operation.request) {
      this.operation.request.options[option] = checked;
    }
  }

  reviewOperation() {
    const preview = this.operation?.review;
    if (!preview || this.locked) return;
    this.dismissOperation();
    this.#showPreview(preview);
  }

  async confirmOperation() {
    const operation = this.operation;
    const request = operation?.request;
    if (!operation || !request || this.locked || (operation.phase !== "confirm" && operation.phase !== "restoreIssue")) return;
    const skipRestore = operation.phase === "restoreIssue";
    operation.phase = "running";
    await this.#action(async () => {
      if (!request.queued && request.options.restorePoint && !skipRestore) {
        this.work = { title: operation.title, message: "Creating a restore point…" };
        try { await api.createRestorePoint(); }
        catch (error) {
          operation.restoreIssue = errorText(error);
          operation.phase = "restoreIssue";
          return;
        }
      }
      this.work = { title: operation.title, message: "Checking the selected installations…" };
      try {
        if (request.queued) await this.#runQueue(request, request.options.restorePoint && !skipRestore);
        else {
          const [app] = request.apps;
          const force = request.force === true;
          const job = await api.start(app.id, !force && !!(app.steamLocalRemoval || app.localFolderRemoval), !force && steamEntryOnly(app),
            request.options.autoCleanup, event => this.#recordProgress(event), force);
          operation.queueResults = [{ ...job, name: job.name || app.name, appId: job.appId ?? app.id }];
          this.#showResult(job);
        }
      } finally {
        this.work = null;
        if (operation.phase !== "restoreIssue") await this.refresh(false);
      }
    });
    if (operation.phase === "running") operation.phase = "finished";
  }

  async #runQueue(request: UninstallRequest, restorePoint: boolean) {
    const ids = request.apps.map(app => app.id);
    const localRemovals = request.apps.filter(app => app.steamLocalRemoval || app.localFolderRemoval).map(app => app.id);
    const steamEntries = request.apps.filter(steamEntryOnly).map(app => app.id);
    this.queueRunning = true;
    this.stopping = false;
    try {
      if (restorePoint && this.operation) this.work = { title: this.operation.title, message: "Creating a restore point…" };
      const { results, error, restoreIssue } = await api.batch(ids, localRemovals, steamEntries,
        request.options.autoCleanup, event => this.#recordProgress(event), restorePoint);
      if (restoreIssue && this.operation) {
        this.operation.restoreIssue = restoreIssue;
        this.operation.phase = "restoreIssue";
        return;
      }
      const names = new Map(request.apps.map(app => [app.id, app.name]));
      const removed = results.filter(job => job.status === "removed");
      const removedIds = new Set(removed.map(job => job.appId));
      this.queued = this.queued.filter(id => !removedIds.has(id));
      if (this.operation) this.operation.queueResults = results.map(job => ({ ...job, name: job.name || names.get(job.appId ?? "") || "Application" }));
      const outstanding = results.length - removed.length;
      const unprocessed = ids.length - results.length;
      this.result = `${removed.length} of ${ids.length} apps removed.`;
      if (outstanding) this.result += ` ${outstanding} ${outstanding === 1 ? "uninstall is" : "uninstalls are"} unfinished.`;
      if (unprocessed) this.result += ` ${unprocessed} ${unprocessed === 1 ? "app was" : "apps were"} left in the queue.`;
      const cleaned = results.reduce((count, job) => count + (job.cleanup?.removed ?? 0), 0);
      const review = results.filter(job => job.cleanup?.remaining || job.cleanup?.error).length;
      if (cleaned) this.result += ` Removed ${cleaned} ${cleaned === 1 ? "leftover" : "leftovers"} automatically.`;
      if (review) this.result += ` See cleanup details for ${review} ${review === 1 ? "app" : "apps"} in History.`;
      if (error) throw new Error(error);
    } finally {
      this.queueRunning = false;
      this.stopping = false;
      await this.refreshHistory();
    }
  }

  async cancelQueue() {
    if (!this.queueRunning || this.stopping) return;
    this.stopping = true;
    try { await api.cancelQueue(); }
    catch (error) { this.stopping = false; this.error = errorText(error); }
  }

  async backUpFolder(job: Job) {
    if (this.locked || !job.canBackUpFolder) return;
    const confirmed = await confirm({
      title: `Move ${job.name} to a recovery backup?`,
      message: "MYLE will move the program folder and its contents to local backup storage. You can restore it from History.",
      confirmLabel: "Move to backup",
    });
    if (!confirmed) return;
    await this.#action(async () => {
      const result = await api.backUpFolder(job.id);
      if (this.operation) {
        this.operation.queueResults = this.operation.queueResults.map(item => item.id === job.id ? { ...result, appId: job.appId } : item);
      }
      if (job.appId) this.queued = this.queued.filter(id => id !== job.appId);
      this.#showResult(result);
      await Promise.all([this.refresh(false), this.refreshHistory()]);
    });
  }

  #showPreview(preview: Preview) {
    this.preview = preview;
    this.selected = [];
  }

  closePreview() {
    this.preview = null;
    this.selected = [];
  }

  closeCleanup() {
    if (this.cleanupRun?.phase === "finished") this.cleanupRun = null;
  }

  async cleanLeftovers(jobIds?: string[]) {
    await this.#historyCleanup(jobIds, true);
  }

  async reviewFailedUninstall(jobId: string) {
    await this.#action(async () => {
      this.work = { title: "Check for leftovers", message: "Checking whether the app was removed…" };
      this.#showPreview(await api.preview(jobId));
      await this.refreshHistory();
    });
  }

  async inspectCleanup() {
    if (!this.cleanupRun?.canInspect) return;
    await this.#historyCleanup(this.#cleanupJobIds, false);
  }

  async #historyCleanup(jobIds: string[] | undefined, automatic: boolean) {
    if (this.locked) return;
    if (this.operation) this.dismissOperation();
    await this.#action(async () => {
      this.closePreview();
      this.#cleanupJobIds = jobIds;
      const title = "Leftover cleanup";
      this.cleanupRun = { title, phase: "scanning", message: "Checking uninstalled apps for leftovers." };
      try {
        const preview = await api.previewAll((progress) => this.#cleanupProgress("scanning", progress), jobIds);
        if (automatic) {
          let result: AppliedCleanup = { changes: [], remaining: 0, message: null };
          if (preview.findings.length) {
            this.cleanupRun = { title, phase: "cleaning", message: "Removing verified leftovers." };
            result = await api.applyAutomatic(preview.id, (progress) => this.#cleanupProgress("cleaning", progress));
          }
          await this.refreshHistory();
          this.#finishCleanup(title, result, preview.skippedApps ?? 0, true);
        } else {
          this.#showPreview(preview);
          this.cleanupRun = null;
        }
      } catch (error) {
        this.cleanupRun = { title, phase: "finished", message: "Cleanup could not finish.", issues: [errorText(error)] };
      }
    });
  }

  #cleanupProgress(phase: "scanning" | "cleaning", { checked, total }: ReviewProgress) {
    const run = this.cleanupRun;
    if (!total || run?.phase !== phase) return;
    run.progress = checked / total;
    run.message = phase === "scanning" ? `Checked ${checked} of ${total} apps.` : `Processed ${checked} of ${total} items.`;
  }

  #finishCleanup(title: string, { changes, remaining, message, kept: keptItems = [] }: AppliedCleanup, skippedApps = 0, canInspect = false) {
    const counts: NonNullable<CleanupRun["counts"]> = [];
    const outcomes = new Map<string, number>();
    for (const change of changes) outcomes.set(change.status, (outcomes.get(change.status) ?? 0) + 1);
    const count = (status: string) => outcomes.get(status) ?? 0;
    const removed = count("removed") + count("recycled") + count("backedUp");
    const failed = count("failed");
    const waiting = count("waitingForFiles");
    const scheduled = count("scheduled");
    const gone = count("alreadyGone");
    const kept = remaining + changes.length - removed - failed - waiting - scheduled - gone;
    if (removed) counts.push({ label: "Cleaned", value: removed, tone: "success" });
    if (kept) counts.push({ label: "Kept", value: kept });
    if (failed) counts.push({ label: "Couldn't clean", value: failed, tone: "warning" });
    if (waiting) counts.push({ label: "Waiting for files", value: waiting, tone: "warning" });
    if (scheduled) counts.push({ label: "Pending restart", value: scheduled });
    if (gone) counts.push({ label: "Already gone", value: gone });
    if (skippedApps) counts.push({ label: "Apps skipped", value: skippedApps, tone: "warning" });
    const issues = [...new Set([message, ...changes.filter((change) => ["failed", "changed", "protected", "kept"].includes(change.status)).map((change) => change.message)]
      .filter((issue): issue is string => !!issue))];
    // Each item as the backend answered: app, item and why it stayed or failed.
    const order: Record<CleanupDetail["status"], number> = { failed: 0, waiting: 1, kept: 2, scheduled: 3, alreadyGone: 4, cleaned: 5 };
    const details: CleanupDetail[] = [
      ...changes.map((change) => ({ app: change.app ?? null, item: change.label, status: detailStatus(change.status), reason: change.message })),
      ...keptItems.map((item) => ({ app: item.app, item: item.label, status: "kept" as const, reason: item.reason })),
    ].sort((a, b) => order[a.status] - order[b.status] || (a.app ?? "").localeCompare(b.app ?? ""));
    this.cleanupRun = {
      title, phase: "finished", counts, details, issues: issues.slice(0, 3), canInspect: canInspect && kept + failed + waiting > 0,
      message: failed || waiting || skippedApps || issues.length ? "Cleanup finished with items to check."
        : kept ? "Some leftovers need a separate check."
        : counts.length ? "Cleanup complete." : "No leftovers found.",
    };
  }

  get canRecheckOperation() {
    return this.operation?.phase === "finished" && !!this.operation.jobId
      && this.resultStatus !== null && recheckableStatuses.has(this.resultStatus);
  }

  async verifyOperation() {
    const id = this.operation?.jobId;
    const status = this.resultStatus;
    if (id && status && this.canRecheckOperation) {
      await this.verify({ id, name: this.resultTitle, status });
    }
  }

  async verify(job: Pick<Job, "id" | "name" | "status">) {
    if (this.locked || !recheckableStatuses.has(job.status)) return;
    this.operation = operationFor(job.name);
    this.operation.jobId = job.id;
    await this.#action(async () => {
      this.closePreview();
      this.resultStatus = job.status;
      this.resultTitle = job.name;
      this.work = { title: job.name, message: "Checking whether the app was removed…" };
      const checked = await api.recheck(job.id, event => this.#recordProgress(event));
      await this.refreshHistory();
      if (this.operation) this.operation.queueResults = [{ ...checked, name: checked.name || job.name }];
      this.#showResult(checked);
      if (checked.status === "removed") {
        try { if (!checked.cleanup) await this.#checkLeftovers(checked); }
        finally {
          this.work = null;
          await this.refresh(false);
        }
      }
    });
    if (this.operation?.phase === "running") this.operation.phase = "finished";
  }

  async stale(app: InstalledApp) {
    await this.#action(async () => this.#showPreview(await api.stale(app.id)));
  }

  select(id: string, checked: boolean) {
    const item = this.preview?.findings.find(f => f.id === id);
    if (this.locked || !item?.eligible) return;
    this.selected = checked ? [...new Set([...this.selected, id])] : this.selected.filter(value => value !== id);
  }

  /** Ticks or unticks several items at once, such as one kind of them. */
  selectMany(ids: string[], checked: boolean) {
    if (this.locked || !this.preview) return;
    const eligible = new Set(this.preview.findings.filter(finding => finding.eligible).map(finding => finding.id));
    const next = new Set(this.selected);
    for (const id of ids) {
      if (!checked) next.delete(id);
      else if (eligible.has(id)) next.add(id);
    }
    this.selected = [...next];
  }

  selectUserItems() {
    if (this.locked || !this.preview) return;
    this.selected = this.preview.findings.filter(finding => finding.eligible && !finding.needsAdmin).map(finding => finding.id);
  }

  selectAllCleanupItems() {
    if (this.locked || !this.preview) return;
    this.selected = this.preview.findings.filter(finding => finding.eligible).map(finding => finding.id);
  }

  clearCleanupSelection() {
    if (!this.locked) this.selected = [];
  }

  async apply() {
    const preview = this.preview;
    const selected = [...this.selected];
    if (!preview || this.locked || !selected.length) return;
    const ids = new Set(selected);
    const findings = preview.findings.filter(finding => ids.has(finding.id));
    const details = ["MYLE sends files to the Recycle Bin and backs up Registry entries. If Windows refuses to recycle an item, MYLE can move it to a local backup you can restore from History."];
    if (findings.some(finding => finding.containsPersonalData)) {
      details.push("Your selection includes items that may contain saved app data or settings.");
    }
    if (findings.some(finding => finding.needsAdmin)) {
      details.push("Windows may ask for administrator approval. MYLE can still remove items your account can access if you decline.");
    }
    if (!await confirm({
      title: "Remove selected leftovers?",
      message: details.join("\n\n"),
      confirmLabel: "Remove selected", danger: true,
    })) return;
    await this.#action(async () => {
      if (this.preview?.id !== preview.id) return;
      this.closePreview();
      const title = preview.name;
      this.cleanupRun = { title, phase: "cleaning", message: "Removing selected leftovers." };
      try {
        const result = await api.apply(preview.id, selected);
        await this.refresh(false);
        await this.refreshHistory();
        this.#finishCleanup(title, result);
      } catch (error) {
        await this.refreshHistory();
        this.cleanupRun = { title, phase: "finished", message: "Cleanup could not finish.", issues: [errorText(error)] };
      }
    });
  }

  async restore(id: string) {
    const label = this.history.changes.find(change => change.id === id)?.label;
    if (this.locked || !await confirm({
      title: "Restore this item?",
      message: (label ? label + "\n\n" : "") + "MYLE restores the backup to its original location if that location is free. Windows may ask for administrator approval for a machine-wide item.",
      confirmLabel: "Restore",
    })) return;
    await this.#action(async () => {
      const restored = await api.restore(id);
      await this.refreshHistory();
      if (restored.status !== "restored") throw new Error(`Couldn't restore ${restored.label}. ${restored.message ?? ""}`.trim());
      this.resultTitle = restored.label;
      // A note such as "Takes effect after Windows restarts." follows a restore that worked.
      this.result = ["Restored.", restored.message].filter(Boolean).join(" ");
    });
  }

  async open(tool: WindowsTool) {
    try { await api.open(tool); }
    catch (error) { this.error = errorText(error); }
  }

  async refreshMonitor(includeLogs = true) {
    const request = ++this.#monitorRequest;
    this.monitorRefreshing = true;
    try {
      const status = await api.monitorStatus();
      if (request !== this.#monitorRequest) return;
      const changed = this.monitor?.tracking !== status.tracking || this.monitor?.active !== status.active;
      this.monitor = status;
      if (includeLogs && (!this.monitorLogsLoaded || changed || this.tab === "monitor")) {
        const logs = await api.monitorLogs();
        if (request !== this.#monitorRequest) return;
        this.logs = logs;
        this.monitorLogsLoaded = true;
      }
      this.monitorReadError = "";
    } catch (error) {
      if (request === this.#monitorRequest) this.monitorReadError = errorText(error);
    } finally {
      if (request === this.#monitorRequest) this.monitorRefreshing = false;
    }
  }

  async startMonitor(automatic: boolean) {
    if (this.monitorBusy || this.monitor?.active || this.monitor?.starting) return;
    this.monitorAction = "start";
    this.monitorActionError = "";
    try {
      const status = await api.monitorStart(automatic);
      ++this.#monitorRequest;
      this.monitorRefreshing = false;
      this.monitor = status;
      this.monitorReadError = "";
    }
    catch (error) { this.monitorActionError = errorText(error); }
    finally { this.monitorAction = null; }
  }

  async stopMonitor() {
    if (this.monitorBusy) return;
    this.monitorAction = "stop";
    this.monitorActionError = "";
    try { await api.monitorStop(); await this.refreshMonitor(); }
    catch (error) { this.monitorActionError = errorText(error); }
    finally { this.monitorAction = null; }
  }
}

export const uninstallState = new UninstallState();

/** A cleanup change's status as the summary groups it. */
function detailStatus(status: string): CleanupDetail["status"] {
  switch (status) {
    case "removed": case "recycled": case "backedUp": return "cleaned";
    case "alreadyGone": return "alreadyGone";
    case "scheduled": return "scheduled";
    case "waitingForFiles": return "waiting";
    case "failed": return "failed";
    default: return "kept";
  }
}
