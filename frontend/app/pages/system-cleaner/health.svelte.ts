// Software Health: what the scans in backend/src/cleaner/health/ found, and the changes offered for it. Every one of them can be taken back.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { CleanupDetail, CleanupRun } from "../../../lib/components/CleanupDialog.svelte";
import { confirm } from "../../../lib/confirm.svelte";
import { errorMessage } from "../../../lib/errors";
import { readJson, writeJson } from "../../../lib/storage";
import { toast } from "../../../lib/toast.svelte";
import { cleanerApi, formatSize } from "./api";
import { healthActivity } from "./health-activity.svelte";
import {
  areOpen, cleanable, CLEANUP_MODULES, cleanupPlan, inOrder, items, MODULES, named, needsNoQuestion, programsOf, switchable, type BatchItem,
} from "./health-model";

export type HealthModule =
  | "leftovers" | "broken" | "redundant" | "hibernation"
  | "permissions" | "notifications" | "installers" | "suspicious";
export type HealthAction =
  | "recycle" | "forceClean" | "deleteKey" | "disable" | "enable" | "manual"
  | "revoke" | "allow" | "mute" | "unmute" | "block" | "open";
/** What has to happen first: its program closes, or MYLE runs as administrator. */
type Blocked = { kind: "program"; name: string } | { kind: "admin" };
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
  blocked?: Blocked | null;
}
interface ModuleReport { module: HealthModule; findings: Finding[]; error: string | null }
interface RestoreEntry { id: string; at: number; module: string; title: string; undo: { kind: string } }
type ApplyStatus = "cleaned" | "alreadyGone" | "kept" | "failed";
/** One finding's outcome as the backend reports it; `ok` means cleaned or already gone. */
interface ApplyResult {
  id: string; ok: boolean; status?: ApplyStatus; message: string | null; title?: string; app?: string | null;
  /** What stays but is different now: a switch that was used, something that turned out to be blocked. */
  changed?: Finding[];
}
/** The status of a result, for replies without one (a lost reply is a failure). */
const resultStatus = (result: ApplyResult): ApplyStatus => result.status ?? (result.ok ? "cleaned" : "failed");
interface BatchProgress { done: number; total: number; current: string }
type HealthEvent =
  | { event: "started"; data: { module: HealthModule } }
  | { event: "step"; data: { module: HealthModule; fraction: number } }
  | { event: "result"; data: { report: ModuleReport } };
export const ACTION_LABELS: Record<HealthAction, string> = {
  recycle: "Move to the Recycle Bin", forceClean: "Remove it all", deleteKey: "Remove the entry",
  disable: "Turn off", enable: "Turn on", manual: "Start only when needed", revoke: "Block", allow: "Allow",
  mute: "Mute", unmute: "Unmute", block: "Block", open: "Open in the browser",
};
/** Before something is cleaned that is not surely left over, or that a program has open. */
export interface Question { rows: Finding[]; programs: string[]; answer: (choice: "all" | "rest" | null) => void }

export const healthApi = {
  scan: async (modules: HealthModule[], onEvent: (event: HealthEvent) => void) => {
    const channel = new Channel<HealthEvent>(); channel.onmessage = onEvent;
    return invoke<ModuleReport[]>("cleaner_health_scan", { modules, onEvent: channel });
  },
  /** `closePrograms`: the ones the user agreed to close, by name. */
  batch: async (items: BatchItem[], onEvent: (event: BatchProgress) => void, automatic: boolean, closePrograms: string[]) => {
    const channel = new Channel<BatchProgress>(); channel.onmessage = onEvent;
    return invoke<ApplyResult[]>("cleaner_health_apply_batch", { items, onEvent: channel, automatic, closePrograms });
  },
  /** The findings whose program was closed or opened since they were last looked at. */
  recheck: () => invoke<Finding[]>("cleaner_health_recheck"),
  restoreList: () => invoke<RestoreEntry[]>("cleaner_health_restore_list"),
  undo: (id: string) => invoke<void>("cleaner_health_restore", { id }),
  reveal: (path: string) => invoke<void>("cleaner_health_reveal", { path }),
};

/** How often it looks whether the programs in the way are still open. */
const LOOK_EVERY = 3_000;
/** MYLE restarts as administrator for a cleanup: the new copy scans by itself if it opens this soon. */
const RESUME_KEY = "myle.system-cleaner.resume";
const RESUME_WITHIN = 3 * 60_000;
const TITLE = "Software cleanup";

export class HealthState {
  reports = $state<Record<string, ModuleReport>>({});
  get scanning() { return healthActivity.scanning; }
  set scanning(value: boolean) { healthActivity.scanning = value; }
  get busy() { return healthActivity.busy; }
  set busy(value: boolean) { healthActivity.busy = value; }
  /** When a scan last came to its end; until then there is nothing to show. */
  scannedAt = $state<number | null>(null);
  selected = $state<Set<string>>(new Set());
  restore = $state<RestoreEntry[]>([]);
  /** Why something stayed although it was to go, by finding. */
  failures = $state<Record<string, string>>({});
  overrides = $state<Record<string, HealthAction>>({});
  operation = $state<BatchProgress | null>(null);
  lastResults = $state<ApplyResult[]>([]);
  cleanupRun = $state<CleanupRun | null>(null);
  question = $state<Question | null>(null);
  appElevated = $state<boolean | null>(null);
  /** Per scan while they run: 0..1, or 1 once its result is in. */
  progress = $state<Record<string, number>>({});
  running = $state<Set<string>>(new Set());
  #seen = new Set<string>();
  #seenModules = new Map<string, HealthModule>();
  /** The findings of the last change, for its summary. */
  #known = new Map<string, Finding>();

  findings = $derived(Object.values(this.reports).flatMap((report) => report.findings));
  /** What the button would clean. */
  picked = $derived(this.findings.filter((f) => this.selected.has(f.id) && cleanable(f)));
  /** Would go, if its program was closed. */
  waiting = $derived(this.findings.filter((f) => f.recommended && f.blocked?.kind === "program" && cleanable(f)));
  /** Overall 0..1: the finished scans, and how far the running ones are. */
  get fraction() {
    const parts = Object.values(this.progress);
    return parts.length ? parts.reduce((sum, part) => sum + part, 0) / parts.length : 0;
  }

  async checkElevated() {
    this.appElevated = await cleanerApi.isElevated().catch(() => false);
  }

  async relaunchElevated() {
    writeJson(RESUME_KEY, Date.now());
    try {
      await cleanerApi.relaunchElevated();
    } catch (e) {
      writeJson(RESUME_KEY, 0);
      const reason = errorMessage(e);
      if (reason.includes("declined")) toast.info("Administrator approval was declined.");
      else toast.error(`Could not restart as administrator: ${reason}`);
    }
  }
  /** The page was opened: goes on with the cleanup MYLE restarted for. */
  async resume() {
    const asked = readJson(RESUME_KEY, 0, (value) => typeof value === "number");
    if (asked) writeJson(RESUME_KEY, 0);
    await Promise.all([this.checkElevated(), this.loadRestore()]);
    if (asked && Date.now() - asked < RESUME_WITHIN && this.appElevated && this.scannedAt === null) await this.scan([...CLEANUP_MODULES]);
  }

  /** While the page is in sight: a program that was in the way may be closed by now, or open again. */
  watch() {
    const look = async () => {
      if (document.hidden || this.busy || this.scanning || !this.findings.some((f) => f.blocked?.kind === "program" || f.module === "redundant")) return;
      const changed = await healthApi.recheck().catch(() => []);
      if (!this.busy && !this.scanning) this.#update(changed);
    };
    const timer = setInterval(look, LOOK_EVERY);
    window.addEventListener("focus", look);
    void look();
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", look);
    };
  }

  async scan(modules: HealthModule[] = []) {
    if (this.scanning || this.busy) return;
    this.lastResults = [];
    await this.#scan(modules, true);
  }
  async #scan(modules: HealthModule[], recommend: boolean, reportInDialog = false): Promise<ModuleReport[]> {
    void this.checkElevated();
    const ids = modules.length ? modules : MODULES.map((m) => m.id);
    this.scanning = true;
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
        this.reports = { ...this.reports, [r.module]: { ...r, findings: inOrder(r.findings) } };
        this.progress = { ...this.progress, [r.module]: 1 };
        this.running = new Set([...this.running].filter((id) => id !== r.module));
        completed.add(r.module);
      }
    };
    try {
      const reports = await healthApi.scan(modules, receive);
      for (const report of reports) receive({ event: "result", data: { report } });
      const successful = new Set([...completed].filter((id) => !this.reports[id]?.error));
      const oldModules = new Map(this.#seenModules);
      const present = new Set(this.findings.map((f) => f.id));
      // Gone for sure: its scan came through without it.
      const stays = (id: string) => present.has(id) || !successful.has(oldModules.get(id) ?? "");
      const selected = new Set([...this.selected].filter(stays));
      for (const f of this.findings) {
        if (recommend && !this.#seen.has(f.id) && f.recommended && cleanable(f)) selected.add(f.id);
        this.#seen.add(f.id);
        this.#seenModules.set(f.id, f.module);
      }
      this.selected = selected;
      this.failures = Object.fromEntries(Object.entries(this.failures).filter(([id]) => stays(id)));
      this.scannedAt = Date.now();
      return reports;
    } catch (e) {
      if (reportInDialog) throw e;
      toast.error(`Software Health could not scan: ${errorMessage(e)}`);
      return [];
    } finally {
      this.scanning = false;
      this.running = new Set();
      await this.loadRestore();
    }
  }

  toggle(id: string) {
    this.choose([id], !this.selected.has(id));
  }
  choose(ids: string[], on: boolean) {
    if (this.busy || this.scanning) return;
    const next = new Set(this.selected);
    for (const id of ids) if (on) next.add(id); else next.delete(id);
    this.selected = next;
  }

  /** Cleans what is chosen. It asks first when something in it is not surely left over, or when a program has to close. */
  async clean() {
    const plan = cleanupPlan(this.findings, this.selected, this.overrides);
    if (!plan.length || this.busy || this.scanning) return;
    // The question and what follows it are one operation: nothing else starts meanwhile.
    this.busy = true;
    try {
      const automatic = needsNoQuestion(this.findings, plan);
      const chosen = automatic ? { plan, programs: [] } : await this.#ask(plan);
      if (!chosen) return;
      this.cleanupRun = { title: TITLE, phase: "cleaning", message: "Getting ready…" };
      await this.#run(chosen.plan, automatic, chosen.programs);
      this.#finishCleanup();
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }
  /** The cleanup is over, but a program was in the way: closes it, and cleans what waited. */
  async closeAndClean() {
    const waiting = this.waiting, plan = cleanupPlan(waiting, new Set(waiting.map((f) => f.id)), this.overrides);
    if (!plan.length || this.busy || this.scanning) return;
    this.busy = true;
    this.cleanupRun = { title: TITLE, phase: "cleaning", message: "Getting ready…" };
    try {
      await this.#run(plan, false, programsOf(waiting));
      this.#finishCleanup();
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }
  /** What to clean, and the programs to close for it; null when the user thought better of it. */
  #ask(plan: BatchItem[]): Promise<{ plan: BatchItem[]; programs: string[] } | null> {
    const ids = new Set(plan.map((item) => item.id));
    const rows = inOrder(this.findings.filter((f) => ids.has(f.id))), programs = programsOf(rows);
    return new Promise((resolve) => {
      this.question = {
        rows,
        programs,
        answer: (choice) => {
          this.question = null;
          const waits = new Set(rows.filter((f) => f.blocked).map((f) => f.id));
          resolve(choice === "all" ? { plan, programs } : choice === "rest" ? { plan: plan.filter((item) => !waits.has(item.id)), programs: [] } : null);
        },
      };
    });
  }

  async scanAndClean() {
    if (this.busy || this.scanning) return;
    this.busy = true;
    this.lastResults = [];
    this.#known = new Map();
    this.cleanupRun = { title: TITLE, phase: "scanning", message: "Looking for what uninstalled programs left behind…" };
    try {
      const reports = await this.#scan([...CLEANUP_MODULES], true, true);
      const byModule = new Map(reports.map((report) => [report.module, report]));
      const issues = MODULES.filter((module) => CLEANUP_MODULES.has(module.id)).flatMap((module) => {
        const report = byModule.get(module.id);
        const reason = report ? report.error : "No scan result received.";
        return reason ? [`${module.title}: ${reason}`] : [];
      });
      // Every finding of a complete scan goes to the backend, which checks each one again, cleans what it can prove and says why it keeps the rest.
      const found = reports.filter((report) => CLEANUP_MODULES.has(report.module) && !report.error).flatMap((report) => report.findings);
      if (found.length) {
        this.cleanupRun = { title: TITLE, phase: "cleaning", message: "Checking each one again, and cleaning what is surely left over…" };
        await this.#run(found.map((f) => ({ id: f.id, action: "auto" })), true, []);
      }
      this.#finishCleanup(issues);
    } catch (error) {
      this.cleanupRun = { title: TITLE, phase: "finished", message: "The cleanup could not finish.", issues: [errorMessage(error)] };
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }

  closeCleanup() {
    if (this.cleanupRun?.phase === "finished") this.cleanupRun = null;
  }

  /** The pop-up's summary, counted from the backend's answer for each item. */
  #finishCleanup(scanIssues: string[] = []) {
    const results = this.lastResults;
    const tally = (status: ApplyStatus) => results.filter((r) => resultStatus(r) === status).length;
    const [cleaned, gone, kept, failed] = (["cleaned", "alreadyGone", "kept", "failed"] as const).map(tally);
    const counts: NonNullable<CleanupRun["counts"]> = [];
    if (cleaned) counts.push({ label: "Cleaned", value: cleaned, tone: "success" });
    if (gone) counts.push({ label: "Already gone", value: gone });
    if (kept) counts.push({ label: "Stayed", value: kept });
    if (failed) counts.push({ label: "Couldn't clean", value: failed, tone: "warning" });
    const order: Record<ApplyStatus, number> = { failed: 0, kept: 1, alreadyGone: 2, cleaned: 3 };
    const details: CleanupDetail[] = results
      .map((r) => ({ app: r.app ?? this.#known.get(r.id)?.app ?? null, item: r.title ?? this.#known.get(r.id)?.title ?? "Item", status: resultStatus(r), reason: r.message }))
      .sort((a, b) => order[a.status] - order[b.status] || (a.app ?? "").localeCompare(b.app ?? "") || a.item.localeCompare(b.item));
    const failures = results.filter((r) => resultStatus(r) === "failed").flatMap((r) => (r.message ? [r.message] : []));
    // One that did not close when it was asked to is a failure of its own, not something to offer again.
    const waiting = this.waiting.filter((f) => this.#known.has(f.id) && !this.failures[f.id]);
    const programs = programsOf(waiting);
    const refused = this.waiting.filter((f) => this.#known.has(f.id) && this.failures[f.id]).map((f) => this.failures[f.id]);
    const offer = programs.length ? [`MYLE can close ${programs.length === 1 ? "it" : "them"} for you. Save what you have open in ${programs.length === 1 ? "it" : "them"} first.`] : [];
    const issues = [...new Set([...scanIssues, ...failures, ...refused, ...offer])].slice(0, 5);
    const size = (rows: (Finding | undefined)[]) => rows.reduce((sum, f) => sum + (f?.size ?? 0), 0);
    const bytes = size(waiting), freed = size(results.filter((r) => resultStatus(r) === "cleaned").map((r) => this.#known.get(r.id)));
    const done = freed ? `Done. ${formatSize(freed)} went to the Recycle Bin.` : "Done.";
    this.cleanupRun = {
      title: TITLE, phase: "finished", counts, issues, details,
      message: failed || refused.length || scanIssues.length ? "Done, with something to check."
        : programs.length ? `${areOpen(programs)}, so ${bytes ? formatSize(bytes) : items(waiting.length)} stayed.`
        : cleaned || gone ? (kept ? `${done} What stayed is in the list, for you to decide.` : done)
        : results.length ? "Nothing was surely left over. What was found is in the list, for you to decide."
        : "Nothing is left over on this PC.",
    };
  }

  /** A switch or a button of one thing: done at once, for each of these can be switched back or is in the history. */
  async use(f: Finding, action: HealthAction) {
    if (this.busy || this.scanning || !f.actions.includes(action)) return;
    this.busy = true;
    try {
      const programs = action === "open" ? [] : programsOf([f]);
      if (programs.length && !await this.#mayClose(programs, `${ACTION_LABELS[action]} ${f.title}?`)) return;
      await this.#run([{ id: f.id, action }], false, programs);
      if (this.lastResults[0]?.ok) {
        if (action === "block") toast.success(`${f.title} is blocked. The history can take it back.`);
        if (action === "manual") toast.success(`${f.title} starts only when it is needed. The history can take it back.`);
      }
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }
  /** The same for a whole group, after a question. */
  async useAll(rows: Finding[], action: HealthAction, label: string) {
    const wanted = switchable(rows, action);
    if (!wanted.length || this.busy || this.scanning) return;
    this.busy = true;
    try {
      const shown = wanted.slice(0, 12).map((f) => f.title), more = wanted.length - shown.length;
      const names = more > 0 ? `${shown.join(", ")} and ${more} more` : named(shown);
      const programs = programsOf(wanted), title = `${label.replace("all", `all ${wanted.length}`)}?`;
      const message = `${names}.\n\nThe history can take each one back.`;
      if (!(programs.length ? await this.#mayClose(programs, title, message) : await confirm({ title, message, confirmLabel: label }))) return;
      await this.#run(wanted.map((f) => ({ id: f.id, action })), false, programs);
      const failed = this.lastResults.filter((r) => !r.ok).length;
      if (failed) toast.error(`${items(failed)} stayed as before. Each one says why.`);
    } finally {
      this.busy = false;
      this.operation = null;
    }
  }
  #mayClose(programs: string[], title: string, message = "") {
    const them = programs.length === 1 ? "it" : "them";
    return confirm({
      title, confirmLabel: `Close ${them} and go on`,
      message: `${areOpen(programs)}. MYLE has to close ${them} for this, so save what you have open in ${them} first.${message ? `\n\n${message}` : ""}`,
    });
  }

  async #run(requests: BatchItem[], automatic: boolean, closePrograms: string[]) {
    const byId = new Map(this.findings.map((f) => [f.id, f]));
    const asked = new Map(requests.map((item) => [item.id, item.action]));
    this.#known = new Map(requests.flatMap((item) => (byId.has(item.id) ? [[item.id, byId.get(item.id)!]] : [])));
    this.operation = { done: 0, total: requests.length, current: "" };
    let receivingProgress = true, lost = false;
    try {
      const results = await healthApi.batch(requests, (progress) => {
        if (receivingProgress) this.operation = progress;
      }, automatic, closePrograms);
      // A missing result must never be counted as a success.
      const received = new Map(results.map((r) => [r.id, r]));
      this.lastResults = requests.map((item) => received.get(item.id) ?? { id: item.id, ok: false, message: "No answer came back. Scan again to see how it is." });
    } catch (error) {
      lost = true;
      this.lastResults = requests.map((item) => ({ id: item.id, ok: false, message: errorMessage(error) }));
    } finally {
      receivingProgress = false;
    }

    const failures = { ...this.failures }, selected = new Set(this.selected), gone = new Set<string>();
    const changed = this.lastResults.flatMap((result) => result.changed ?? []);
    for (const result of this.lastResults) {
      delete failures[result.id];
      if (result.ok) {
        selected.delete(result.id);
        // A switch stays with its new face, and a page that was opened changes nothing.
        if (asked.get(result.id) !== "open" && !changed.some((f) => f.id === result.id)) gone.add(result.id);
      } else if (resultStatus(result) === "failed" || !automatic) {
        failures[result.id] = result.message ?? "It could not be done.";
      }
    }
    this.selected = selected;
    if (gone.size) {
      this.reports = Object.fromEntries(Object.entries(this.reports).map(([id, report]) => [
        id, { ...report, findings: report.findings.filter((f) => !gone.has(f.id)) },
      ]));
    }
    this.failures = failures;
    this.#update(changed.filter((f) => f.blocked || !failures[f.id]));
    // Without an answer only a new scan tells how things are.
    if (lost) await this.#scan([...new Set(requests.map((item) => byId.get(item.id)?.module).filter((id) => id !== undefined))], false);
    else await this.loadRestore();
  }
  /** Findings that are different now, in the place of the old ones. */
  #update(changed: Finding[]) {
    if (!changed.length) return;
    const now = new Map(changed.map((f) => [f.id, f]));
    this.reports = Object.fromEntries(Object.entries(this.reports).map(([id, report]) => [
      id, report.findings.some((f) => now.has(f.id)) ? { ...report, findings: report.findings.map((f) => now.get(f.id) ?? f) } : report,
    ]));
    // What stood in the way is gone, and so is what was said about it.
    if (changed.some((f) => !f.blocked && this.failures[f.id])) {
      this.failures = Object.fromEntries(Object.entries(this.failures).filter(([id]) => !now.has(id) || now.get(id)!.blocked));
    }
  }

  async loadRestore() {
    this.restore = await healthApi.restoreList().catch(() => []);
  }
  async undo(entry: RestoreEntry) {
    if (this.busy || this.scanning || entry.undo.kind === "recycled") return;
    this.busy = true;
    try {
      await healthApi.undo(entry.id);
      toast.success(`Restored: ${entry.title}`);
      if (this.reports[entry.module]) await this.#scan([entry.module as HealthModule], false);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      this.busy = false;
    }
    await this.loadRestore();
  }
}
export const health = new HealthState();
