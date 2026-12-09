import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith(".") && context.parentURL) {
      const base = new URL(specifier, context.parentURL);
      for (const suffix of [".ts", ".svelte.ts"]) if (existsSync(fileURLToPath(base) + suffix)) return next(base.href + suffix, context);
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".ts")) return next(url, context);
    const source = transpileModule(readFileSync(fileURLToPath(url), "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } }).outputText;
    return { format: "module", source: url.endsWith(".svelte.ts") ? compileModule(source, { filename: fileURLToPath(url), generate: "client" }).js.code : source, shortCircuit: true };
  },
});
const { HealthState, healthApi } = await import("../../frontend/app/pages/system-cleaner/health.svelte.ts");
const { confirmState } = await import("../../frontend/lib/confirm.svelte.ts");
const { toast } = await import("../../frontend/lib/toast.svelte.ts");
hooks.deregister();
const row = (id, recommended = true) => ({ id, module: "redundant", title: id, detail: "cache", path: "C:\\cache\\" + id, size: 50, enabled: null, confidence: 90, flags: [], actions: ["recycle"], cleanupAction: "recycle", recommended, reviewReason: null });
const report = (findings) => ({ module: "redundant", findings, error: null });
let state, calls, rows;
test.beforeEach(() => {
  state = new HealthState(); calls = []; rows = [row("a"), row("b", false)];
  healthApi.scan = async (modules, onEvent) => { const r = report(rows); onEvent({ event: "result", data: { report: r } }); return [r]; };
  healthApi.restoreList = async () => [];
  healthApi.batch = async (items, onEvent) => { calls.push(items); return items.map(i => ({ id: i.id, ok: true, message: null })); };
});
test.afterEach(() => { if (confirmState.current) confirmState.answer(false); while (toast.visible.length) toast.dismiss(toast.visible[0].id); });
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
test("fresh scans select recommended while subsequent scans preserve deliberate deselection", async () => {
  await state.scan(); assert.deepEqual([...state.selected], ["a"]);
  state.toggle("a"); await state.scan(); assert.equal(state.selected.size, 0);
});
test("cancelling the batch preview performs no native changes and releases the operation", async () => {
  await state.scan(); const work = state.applyBatch([{ id: "a", action: "recycle" }]);
  await tick(); assert.equal(state.busy, true); confirmState.answer(false); await work;
  assert.equal(calls.length, 0); assert.equal(state.busy, false); assert.equal(state.selected.has("a"), true);
});
test("partial batch failure keeps failed items selected and retry clears stale errors", async () => {
  await state.scan(); state.toggle("b");
  healthApi.batch = async (items) => { calls.push(items); return items.map(i => ({ id: i.id, ok: i.id === "a", message: i.id === "b" ? "Close the app" : null })); };
  const work = state.applyBatch([{ id: "a", action: "recycle" }, { id: "b", action: "recycle" }]);
  await tick(); confirmState.answer(true); await work;
  assert.deepEqual([...state.selected], ["b"]); assert.equal(state.failures.b, "Close the app"); assert.equal(state.failures.a, undefined);
  healthApi.batch = async (items) => items.map(i => ({ id: i.id, ok: true, message: null }));
  const retry = state.retryFailed(); await tick(); confirmState.answer(true); await retry;
  assert.equal(state.failures.b, undefined); assert.equal(state.selected.size, 0);
});
test("scan and restore cannot race an open batch preview", async () => {
  await state.scan(); let scans = 0, restores = 0;
  healthApi.scan = async () => { scans++; return []; }; healthApi.undo = async () => { restores++; };
  const work = state.applyBatch([{ id: "a", action: "recycle" }]); await tick();
  await state.scan(); await state.undo({ id: "undo", title: "old", module: "redundant", at: 0, undo: { kind: "text" } });
  assert.equal(scans, 0); assert.equal(restores, 0); confirmState.answer(false); await work;
});
test("a lost batch reply refreshes affected categories and keeps unresolved selections", async () => {
  await state.scan(); let rescans = 0, histories = 0;
  healthApi.scan = async () => { rescans++; return [report(rows)]; };
  healthApi.restoreList = async () => { histories++; return []; };
  healthApi.batch = async () => { throw new Error("Reply lost"); };
  const work = state.applyBatch([{ id: "a", action: "recycle" }]);
  await tick(); confirmState.answer(true); await work;
  assert.equal(rescans, 1); assert.equal(histories, 1);
  assert.equal(state.selected.has("a"), true); assert.equal(state.lastResults[0].ok, false);
});
test("retry includes failures from earlier batches as well as the latest batch", async () => {
  await state.scan();
  healthApi.batch = async items => items.map(i => ({ id: i.id, ok: false, message: "Locked" }));
  for (const id of ["a", "b"]) {
    const work = state.applyBatch([{ id, action: "recycle" }]); await tick(); confirmState.answer(true); await work;
  }
  healthApi.batch = async items => { calls.push(items); return items.map(i => ({ id: i.id, ok: true, message: null })); };
  const retry = state.retryFailed(); await tick(); confirmState.answer(true); await retry;
  assert.deepEqual(calls[0].map(i => i.id).sort(), ["a", "b"]);
});
test("a transient module scan error preserves deliberate and failed selections until recovery", async () => {
  await state.scan(); state.toggle("b"); state.failures.b = "Locked";
  healthApi.scan = async () => [{ module: "redundant", findings: [], error: "Cannot read cache" }];
  await state.scan(); assert.deepEqual([...state.selected].sort(), ["a", "b"]);
  healthApi.scan = async () => [report(rows)];
  await state.scan(); assert.deepEqual(state.picked.map(f => f.id).sort(), ["a", "b"]);
  assert.equal(state.failures.b, "Locked");
});
test("Scan and clean uses fresh verified results while the popup owns the operation", async () => {
  await state.scan();
  let releaseScan;
  healthApi.scan = async () => await new Promise((resolve) => { releaseScan = resolve; });
  healthApi.batch = async (items, onEvent, automatic) => {
    assert.equal(state.cleanupRun.phase, "cleaning");
    assert.equal(automatic, true);
    calls.push(items);
    // The backend decides: the cache goes, the installer in Downloads stays.
    return items.map(({ id }) => id === "setup"
      ? { id, ok: false, status: "kept", message: "Installers in your Downloads folder stay.", title: id, app: null }
      : { id, ok: true, status: "cleaned", message: null, title: id, app: null });
  };
  const run = state.scanAndClean();
  assert.equal(state.cleanupRun.phase, "scanning");
  await state.scanAndClean();
  state.closeCleanup();
  assert.equal(state.cleanupRun.phase, "scanning");
  releaseScan([
    report([row("freshCache")]),
    { module: "leftovers", findings: [{ ...row("partial"), module: "leftovers" }], error: "Cannot check installation paths" },
    { module: "installers", findings: [{ ...row("setup"), module: "installers", flags: ["Downloads"] }], error: null },
    { module: "broken", findings: [], error: null },
  ]);
  await run;
  assert.equal(state.busy, false);
  assert.equal(confirmState.current, null);
  // Every finding of a complete scan goes to the backend; the one whose scan failed does not.
  assert.deepEqual(calls, [[{ id: "freshCache", action: "auto" }, { id: "setup", action: "auto" }]]);
  assert.deepEqual(state.cleanupRun.counts.map(({ label, value }) => [label, value]), [["Cleaned", 1], ["Kept", 1]]);
  assert.match(state.cleanupRun.issues[0], /Cannot check installation paths/);
  assert.deepEqual(state.cleanupRun.details.map(({ item, status, reason }) => [item, status, reason]), [
    ["setup", "kept", "Installers in your Downloads folder stay."], ["freshCache", "cleaned", null],
  ]);
  assert.equal(state.kept.setup, "Installers in your Downloads folder stay.");
  assert.equal(state.failures.setup, undefined);
  state.closeCleanup();
  assert.equal(state.cleanupRun, null);
});

test("a failed fresh scan finishes the pop-up without cleaning from cached results", async () => {
  await state.scan();
  healthApi.scan = async () => { throw new Error("Scanner unavailable"); };
  await state.scanAndClean();
  assert.equal(calls.length, 0);
  assert.equal(state.busy, false);
  assert.equal(state.cleanupRun.phase, "finished");
  assert.match(state.cleanupRun.issues[0], /Scanner unavailable/);
});

const allModules = (findings) => ["redundant", "leftovers", "broken", "installers"].map((module) => ({
  module, error: null, findings: findings.filter((f) => f.module === module),
}));

test("already gone, kept and failed items are counted apart, each with its app and reason", async () => {
  const vmware = { ...row("vm"), module: "leftovers", title: "VMware Workstation: COM interface registrations", app: "VMware Workstation" };
  let present = [row("gone"), vmware, row("locked")];
  healthApi.scan = async () => allModules(present);
  healthApi.batch = async (items) => { calls.push(items); present = present.filter((f) => f.id !== "gone"); return [
    { id: "gone", ok: true, status: "alreadyGone", message: null, title: "gone", app: null },
    { id: "vm", ok: false, status: "kept", message: "Needs administrator: restart MYLE as administrator.", title: vmware.title, app: "VMware Workstation" },
    { id: "locked", ok: false, status: "failed", message: "Open in another program.", title: "locked", app: null },
  ]; };
  await state.scanAndClean();
  assert.deepEqual(state.cleanupRun.counts.map(({ label, value }) => [label, value]), [["Already gone", 1], ["Kept", 1], ["Couldn't clean", 1]]);
  assert.equal(state.cleanupRun.message, "Cleanup finished with items to check.");
  assert.deepEqual(state.cleanupRun.issues, ["Open in another program."]);
  assert.deepEqual(state.cleanupRun.details.map(({ app, status }) => [app, status]), [[null, "failed"], ["VMware Workstation", "kept"], [null, "alreadyGone"]]);
  // The gone item leaves the list, the kept one stays with its reason, the failed one stays selected.
  assert.equal(state.findings.some((f) => f.id === "gone"), false);
  assert.match(state.kept.vm, /Needs administrator/);
  assert.equal(state.failures.locked, "Open in another program.");
  assert.equal(state.selected.has("locked"), true);
});

test("an empty scan and an all-kept cleanup each say what happened", async () => {
  healthApi.scan = async () => allModules([]);
  await state.scanAndClean();
  assert.equal(calls.length, 0);
  assert.deepEqual(state.cleanupRun.counts, []);
  assert.equal(state.cleanupRun.message, "No leftovers or temporary files found.");
  state.closeCleanup();
  healthApi.scan = async () => allModules([{ ...row("folder"), module: "leftovers", recommended: false }]);
  healthApi.batch = async (items) => items.map(({ id }) => ({ id, ok: false, status: "kept", message: "Found by its name only.", title: id, app: null }));
  await state.scanAndClean();
  assert.deepEqual(state.cleanupRun.counts.map(({ label, value }) => [label, value]), [["Kept", 1]]);
  assert.match(state.cleanupRun.message, /Nothing could be cleaned automatically/);
  assert.deepEqual(state.cleanupRun.issues, []);
});
