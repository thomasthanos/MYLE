// Software Health: the eight scans in backend/src/cleaner/health/, their findings, and the reversible changes offered for them.
import { Channel, invoke } from "@tauri-apps/api/core";
import { healthActivity } from "./health-activity.svelte";
import { confirm } from "../../../lib/confirm.svelte";
import { toast } from "../../../lib/toast.svelte";
import type { CleanupDetail, CleanupRun } from "../../../lib/components/CleanupDialog.svelte";
import { formatSize, cleanerApi } from "./api";
import { automaticCleanupPlan, CLEANUP_MODULES, type BatchItem } from "./health-model";
import { errorMessage } from "../../../lib/errors";
export type HealthModule =
  | "leftovers" | "broken" | "redundant" | "hibernation"
  | "permissions" | "notifications" | "installers" | "suspicious";
export type HealthAction =
  | "recycle" | "forceClean" | "deleteKey" | "disable" | "enable" | "manual"
  | "revoke" | "allow" | "mute" | "unmute" | "block" | "open";
export interface Finding {
  id: string;
  module: HealthModule;
  title: string;
  /** The app the item belongs to, when the scan could tell. */
  app?: string | null;
  /** What ties the item to the app and supports the decision, one line each. */
  evidence?: string[];
  detail: string;
  path: string | null;
  size: number | null;
  confidence: number | null;
  enabled: boolean | null;
  flags: string[];
  actions: HealthAction[];
  cleanupAction: HealthAction | null;
  recommended: boolean;
  reviewReason: string | null;
}
interface ModuleReport { module: HealthModule; findings: Finding[]; error: string | null }
interface RestoreEntry { id: string; at: number; module: string; title: string; undo: { kind: string } }
type ApplyStatus = "cleaned" | "alreadyGone" | "kept" | "failed";
/** One finding's outcome as the backend reports it; `ok` means cleaned or already gone. */
interface ApplyResult { id: string; ok: boolean; status?: ApplyStatus; message: string | null; title?: string; app?: string | null }
/** The status of a result, for replies without one (a lost reply is a failure). */
const resultStatus = (result: ApplyResult): ApplyStatus => result.status ?? (result.ok ? "cleaned" : "failed");
interface BatchProgress { done: number; total: number; current: string }
type HealthEvent =
  | { event: "started"; data: { module: HealthModule } }
  | { event: "step"; data: { module: HealthModule; fraction: number } }
  | { event: "result"; data: { report: ModuleReport } };
export const MODULES: { id: HealthModule; title: string; hint: string }[] = [
  { id: "leftovers", title: "Uninstallation leftovers", hint: "Folders and registry entries of software that is gone." },
  { id: "broken", title: "Broken uninstalls", hint: "Programs listed in Windows whose uninstaller or folder is missing." },
  { id: "redundant", title: "Redundant files", hint: "Caches, crash dumps and logs of known apps." },
  { id: "hibernation", title: "Software hibernation", hint: "Startup entries, auto services and busy background processes." },
  { id: "permissions", title: "Software permissions", hint: "Apps allowed to use camera, microphone, location or run in background." },
  { id: "notifications", title: "Disturbing notifications", hint: "App and browser site notifications." },
  { id: "installers", title: "Installation files", hint: "Old setup files in Temp and Downloads (7-day rule)." },
  { id: "suspicious", title: "Suspicious software & extensions", hint: "Side-loaded extensions, unsigned startup programs and tasks." },
];
export const ACTION_LABELS: Record<HealthAction, string> = {
  recycle: "Move to Recycle Bin", forceClean: "Force clean", deleteKey: "Remove entry",
  disable: "Disable", enable: "Enable", manual: "Set to Manual", revoke: "Block access", allow: "Allow access",
  mute: "Mute", unmute: "Unmute", block: "Block", open: "Open in browser",
};
/** What each action does, for the preview dialog. */
const ACTION_NOTES: Partial<Record<HealthAction, string>> = {
  recycle: "Files go to the Recycle Bin and can be restored from there.",
  forceClean: "The registry entry is exported to a .reg backup first; its leftover folders go to the Recycle Bin.",
  deleteKey: "The registry entry is exported to a .reg backup first and can be restored.",
  manual: "Windows asks for administrator approval. The service then starts only when needed; restore puts it back.",
  block: "The browser must be closed. Restore puts the permission back.",
};
export const healthApi = {
  scan: async (modules: HealthModule[], onEvent: (event: HealthEvent) => void) => {
    const channel = new Channel<HealthEvent>(); channel.onmessage = onEvent;
    return invoke<ModuleReport[]>("cleaner_health_scan", { modules, onEvent: channel });
  },
  batch: async (items: BatchItem[], onEvent: (event: BatchProgress) => void, automatic = false) => {
    const channel = new Channel<BatchProgress>(); channel.onmessage = onEvent;
    return invoke<ApplyResult[]>("cleaner_health_apply_batch", { items, onEvent: channel, automatic });
  },
  restoreList: () => invoke<RestoreEntry[]>("cleaner_health_restore_list"),
  undo: (id: string) => invoke<void>("cleaner_health_restore", { id }),
  reveal: (path: string) => invoke<void>("cleaner_health_reveal", { path }),
};
export class HealthState {
  reports = $state<Record<string, ModuleReport>>({});
  get scanning() { return healthActivity.scanning; }
  set scanning(value: boolean) { healthActivity.scanning = value; }
  current = $state("");
  done = $state(0);
  total = $state(0);
  get busy() { return healthActivity.busy; }
  set busy(value: boolean) { healthActivity.busy = value; }
  selected = $state<Set<string>>(new Set());
  restore = $state<RestoreEntry[]>([]);
  failures = $state<Record<string, string>>({});
  /** Why the backend kept an item at the last change, by finding id. */
  kept = $state<Record<string, string>>({});
  overrides = $state<Record<string, HealthAction>>({});
  operation = $state<BatchProgress | null>(null);
  lastResults = $state<ApplyResult[]>([]);
  cleanupRun = $state<CleanupRun | null>(null);
  #seen = new Set<string>();
  #seenModules = new Map<string, HealthModule>();
  #attempts = new Map<string, BatchItem>();
  /** The findings of the last batch, for the summary's details. */
  #known = new Map<string, Finding>();
  get findings() { return Object.values(this.reports).flatMap((r) => r.findings); }
  get picked() { return this.findings.filter((f) => this.selected.has(f.id)); }
  get count() {
    return Object.values(this.reports).reduce((n, r) => n + r.findings.length, 0);
  }
  /** Per module while a scan runs: 0..1, or 1 once its result is in. */
  progress = $state<Record<string, number>>({});
  /** Modules that are scanning right now. */
  running = $state<Set<string>>(new Set());
  /** Overall 0..1: finished modules plus how far the running ones are. */
  get fraction() {
    const ids = Object.keys(this.progress);
    if (!ids.length) return 0;
    return ids.reduce((n, id) => n + this.progress[id], 0) / ids.length;
  }
  appElevated = $state<boolean | null>(null);

  async checkElevated() {
    this.appElevated = await cleanerApi.isElevated().catch(() => false);
  }

  async relaunchElevated() {
    try {
      await cleanerApi.relaunchElevated();
    } catch (e) {
      const err = errorMessage(e);
      if (err.includes("declined")) toast.info("Administrator approval was declined.");
      else toast.error(`Could not restart as administrator: ${err}`);
    }
  }

  async scan(modules: HealthModule[] = []) {
    if (this.scanning || this.busy) return;
    await this.#scan(modules, true);
  }
  async #scan(modules: HealthModule[], recommend: boolean, reportInDialog = false): Promise<ModuleReport[]> {
    void this.checkElevated();
    const ids = modules.length ? modules : MODULES.map((m) => m.id);
    this.scanning = true;
    this.total = ids.length;
    this.done = 0;
    this.progress = Object.fromEntries(ids.map((id) => [id, 0]));
    this.running = new Set();
    const completed = new Set<string>();
    const receive = (e: HealthEvent) => {
      if (e.event === "started") {
        this.running = new Set([...this.running, e.data.module]);
      } else if (e.event === "step") {
        // Never backwards, and never full before the result.
        const now = this.progress[e.data.module] ?? 0;
        this.progress = { ...this.progress, [e.data.module]: Math.max(now, Math.min(0.95, e.data.fraction)) };
      } else if (e.event === "result") {
        const r = e.data.report;
        this.reports = { ...this.reports, [r.module]: r };
        this.progress = { ...this.progress, [r.module]: 1 };
        const running = new Set(this.running);
        running.delete(r.module);
        this.running = running;
        completed.add(r.module);
        this.done = completed.size;
        this.current = [...running][0] ?? "";
      }
    };
    try {
      const reports = await healthApi.scan(modules, receive);
      for (const report of reports) receive({ event: "result", data: { report } });
      const successful = new Set([...completed].filter(id => !this.reports[id]?.error));
      const oldModules = new Map(this.#seenModules);
      const keep = new Set(this.findings.map((f) => f.id));
      this.selected = new Set([...this.selected].filter((id) => keep.has(id) || !successful.has(oldModules.get(id) ?? "")));
      for (const f of this.findings) {
        if (recommend && !this.#seen.has(f.id) && f.recommended && f.cleanupAction) this.selected.add(f.id);
        this.#seen.add(f.id);
        this.#seenModules.set(f.id, f.module);
      }
      this.selected = new Set(this.selected);
      return reports;
    } catch (e) {
      if (reportInDialog) throw e;
      toast.error(`Software Health scan failed: ${e}`);
      return [];
    } finally {
      this.scanning = false;
      this.current = "";
      this.running = new Set();
      await this.loadRestore();
    }
  }
  toggle(id: string) {
    if (this.busy || this.scanning) return;
    const next = new Set(this.selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    this.selected = next;
  }
  /** Compatibility entry point; mixed lists use applyBatch. */
  async apply(module: HealthModule, action: HealthAction, items: Finding[]) {
    await this.applyBatch(items.filter((f) => f.module === module && f.actions.includes(action)).map((f) => ({ id: f.id, action })));
  }
  async applyBatch(requests: BatchItem[]) {
    await this.#applySelected(requests, false);
  }

  async cleanSelected(requests: BatchItem[]) {
    await this.#applySelected(requests, true);
  }

  async #applySelected(requests: BatchItem[], showDialog: boolean) {
    if (!requests.length || this.busy || this.scanning) return;
    const byId = new Map(this.findings.map((f) => [f.id, f]));
    const items = [...new Map(requests.filter((i) => i.action !== "auto" && byId.get(i.id)?.actions.includes(i.action)).map((i) => [i.id, i])).values()];
    if (!items.length) return;
    const eligible = showDialog
      ? new Set(automaticCleanupPlan(this.findings.filter((f) => !this.reports[f.module]?.error)).map((i) => i.id))
      : new Set<string>();
    const automatic = items.every((i) => i.action === "recycle" && eligible.has(i.id));

    // Hold the lock through confirmation and the refresh for the affected modules.
    this.busy = true;
    try {
      if (!automatic && items.some((i) => i.action !== "open") && !await this.#confirmBatch(items, byId)) return;
      if (showDialog) this.cleanupRun = { title: "Software cleanup", phase: "cleaning", message: "Preparing changes." };
      await this.#executeBatch(items, byId, automatic, showDialog);
      if (showDialog) this.#finishCleanup();
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }

  async scanAndClean() {
    if (this.busy || this.scanning) return;
    this.busy = true;
    this.lastResults = [];
    this.cleanupRun = { title: "Software cleanup", phase: "scanning", message: "Checking for leftovers and temporary files." };
    try {
      const reports = await this.#scan([...CLEANUP_MODULES], false, true);
      const byModule = new Map(reports.map((report) => [report.module, report]));
      const issues = MODULES.filter((module) => CLEANUP_MODULES.has(module.id)).flatMap((module) => {
        const report = byModule.get(module.id);
        const reason = report ? report.error : "No scan result received.";
        return reason ? [`${module.title} — ${reason}`] : [];
      });
      // Every finding of a complete scan goes to the backend, which checks each
      // one again, cleans what it can prove and says why it keeps the rest.
      const found = reports.filter((report) => CLEANUP_MODULES.has(report.module) && !report.error).flatMap((report) => report.findings);
      const items: BatchItem[] = found.map((f) => ({ id: f.id, action: "auto" }));
      if (items.length) {
        this.cleanupRun = { title: "Software cleanup", phase: "cleaning", message: "Checking each item again and cleaning what is verified." };
        await this.#executeBatch(items, new Map(found.map((f) => [f.id, f])), true, true);
      }
      this.#finishCleanup(issues);
    } catch (error) {
      this.cleanupRun = { title: "Software cleanup", phase: "finished", message: "Cleanup could not finish.", issues: [errorMessage(error)] };
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }

  closeCleanup() {
    if (this.cleanupRun?.phase !== "finished") return;
    this.cleanupRun = null;
    this.lastResults = [];
  }

  /** The pop-up's summary, counted from the backend's answer for each item. */
  #finishCleanup(scanIssues: string[] = []) {
    const results = this.lastResults;
    const tally = (status: ApplyStatus) => results.filter((r) => resultStatus(r) === status).length;
    const [cleaned, gone, kept, failed] = (["cleaned", "alreadyGone", "kept", "failed"] as const).map(tally);
    const counts: NonNullable<CleanupRun["counts"]> = [];
    if (cleaned) counts.push({ label: "Cleaned", value: cleaned, tone: "success" });
    if (gone) counts.push({ label: "Already gone", value: gone });
    if (kept) counts.push({ label: "Kept", value: kept });
    if (failed) counts.push({ label: "Couldn't clean", value: failed, tone: "warning" });
    const order: Record<ApplyStatus, number> = { failed: 0, kept: 1, alreadyGone: 2, cleaned: 3 };
    const details: CleanupDetail[] = results
      .map((r) => ({ app: r.app ?? this.#known.get(r.id)?.app ?? null, item: r.title ?? this.#known.get(r.id)?.title ?? "Item", status: resultStatus(r), reason: r.message }))
      .sort((a, b) => order[a.status] - order[b.status] || (a.app ?? "").localeCompare(b.app ?? "") || a.item.localeCompare(b.item));
    const failures = results.filter((r) => resultStatus(r) === "failed").flatMap((r) => r.message ? [r.message] : []);
    const issues = [...new Set([...scanIssues, ...failures])].slice(0, 4);
    this.cleanupRun = {
      title: "Software cleanup", phase: "finished", counts, issues, details,
      message: failed || scanIssues.length ? "Cleanup finished with items to check."
        : cleaned || gone ? (kept ? "Cleanup complete. Some items were kept; the details say why." : "Cleanup complete.")
        : results.length ? "Nothing could be cleaned automatically. The details say why each item was kept."
        : "No leftovers or temporary files found.",
    };
  }

  #confirmBatch(items: BatchItem[], byId: ReadonlyMap<string, Finding>) {
    const groups = new Map<HealthAction, Finding[]>();
    for (const item of items) {
      if (item.action === "auto") continue;
      const rows = groups.get(item.action) ?? [];
      rows.push(byId.get(item.id)!);
      groups.set(item.action, rows);
    }
    const bytes = items.reduce((n, i) => n + (byId.get(i.id)?.size ?? 0), 0);
    const hasAdminItems = items.some((i) => byId.get(i.id)?.flags.some((flag) => flag.toLowerCase().includes("admin")));
    const adminWarning = this.appElevated === false && hasAdminItems
      ? "\n\nSome items require administrator privileges."
      : "";
    const message = [...groups].map(([action, rows]) => {
      const names = rows.map((f) => {
        const capability = f.module === "permissions" && f.flags[0] ? ` (${f.flags[0]})` : "";
        return `• ${f.title}${capability}${f.path ? ` — ${f.path}` : ""}`;
      });
      return [`${ACTION_LABELS[action]} (${rows.length})`, ACTION_NOTES[action] ?? "Changes are recorded for restore.", ...names].join("\n");
    }).join("\n\n");
    return confirm({
      title: `Apply changes to ${items.length} ${items.length === 1 ? "item" : "items"}?`,
      message: `${message}${bytes ? `\n\nSelected files total ${formatSize(bytes)}.` : ""}${adminWarning}`,
      confirmLabel: "Apply changes", danger: items.some((i) => i.action === "forceClean"),
    });
  }

  async #executeBatch(items: BatchItem[], byId: ReadonlyMap<string, Finding>, automatic: boolean, showDialog: boolean) {
    for (const item of items) this.#attempts.set(item.id, item);
    this.#known = new Map(items.flatMap((item) => byId.has(item.id) ? [[item.id, byId.get(item.id)!]] : []));
    this.operation = { done: 0, total: items.length, current: "Preparing changes." };
    let receivingProgress = true;
    try {
      const results = await healthApi.batch(items, (progress) => {
        if (receivingProgress) this.operation = progress;
      }, automatic);
      // A missing native result must never be counted as successful.
      const received = new Map(results.map((r) => [r.id, r]));
      this.lastResults = items.map((i) => received.get(i.id) ?? { id: i.id, ok: false, message: "No result received. Scan again before retrying." });
    } catch (error) {
      this.lastResults = items.map((item) => ({ id: item.id, ok: false, message: errorMessage(error) }));
    } finally {
      receivingProgress = false;
    }

    const failures = { ...this.failures };
    const keptReasons = { ...this.kept };
    const selected = new Set(this.selected);
    const succeededIds = new Set<string>();
    for (const result of this.lastResults) {
      const status = resultStatus(result);
      if (result.ok) {
        succeededIds.add(result.id);
        delete failures[result.id];
        delete keptReasons[result.id];
        selected.delete(result.id);
      } else if (status === "kept") {
        // Left in place on purpose: not a failure, and the row says why.
        delete failures[result.id];
        keptReasons[result.id] = result.message ?? "Kept.";
      } else {
        failures[result.id] = result.message ?? "Failed";
        selected.add(result.id);
      }
    }
    this.failures = failures;
    this.kept = keptReasons;
    this.selected = selected;
    if (succeededIds.size) {
      this.reports = Object.fromEntries(Object.entries(this.reports).map(([id, report]) => [
        id, { ...report, findings: report.findings.filter((f) => !succeededIds.has(f.id)) },
      ]));
    }
    const failed = this.lastResults.filter((r) => resultStatus(r) === "failed");
    const keptResults = this.lastResults.filter((r) => resultStatus(r) === "kept");
    if (!showDialog && keptResults.length) {
      toast.info(`${keptResults.length} ${keptResults.length === 1 ? "item was" : "items were"} kept. ${keptResults[0].message ?? ""}`.trim());
    }
    if (!showDialog) {
      if (succeededIds.size) toast.success(`${succeededIds.size} selected ${succeededIds.size === 1 ? "item" : "items"} completed.`);
      if (failed.length) toast.error(`${failed.length} could not be changed. ${failed[0].message ?? ""}`);
    }

    const modules = [...new Set(items.filter((i) => i.action !== "open").map((i) => byId.get(i.id)!.module))];
    this.operation = null;
    if (modules.length && (!automatic || failed.length)) {
      if (this.cleanupRun) this.cleanupRun.message = "Updating results.";
      await this.#scan(modules, false);
    } else if (modules.length) {
      await this.loadRestore();
    }
  }

  async retryFailed() { await this.applyBatch([...this.#attempts.values()].filter((i) => !!this.failures[i.id])); }
  async loadRestore() {
    this.restore = await healthApi.restoreList().catch(() => []);
  }
  async undo(entry: RestoreEntry) {
    if (this.busy || this.scanning || entry.undo.kind === "recycled") return;
    this.busy = true;
    try {
      await healthApi.undo(entry.id);
      toast.success(`Restored: ${entry.title}`);
      await this.#scan([entry.module as HealthModule], false);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      this.busy = false;
    }
    await this.loadRestore();
  }
}
export const health = new HealthState();
void health.checkElevated();
