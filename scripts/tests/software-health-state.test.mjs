// What Software Health does with its findings, with a backend that answers from here: `node --test scripts/tests/`.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { compileModule } from "svelte/compiler";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";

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
const { cleanerApi } = await import("../../frontend/app/pages/system-cleaner/api.ts");
const { confirmState } = await import("../../frontend/lib/confirm.svelte.ts");
const { toast } = await import("../../frontend/lib/toast.svelte.ts");
hooks.deregister();

const discord = { kind: "program", name: "Discord" }, steam = { kind: "program", name: "Steam" }, admin = { kind: "admin" };
const row = (id, extra = {}) => ({ id, module: "redundant", title: id, app: null, evidence: [], detail: "cache", path: "C:\\cache\\" + id, size: 50, enabled: null, confidence: 90, flags: [], actions: ["recycle"], cleanupAction: "recycle", recommended: true, reviewReason: null, blocked: null, ...extra });
const look = (id, extra) => row(id, { recommended: false, reviewReason: "Look inside first.", ...extra });
const toggle = (id, extra) => row(id, { module: "permissions", flags: ["Camera"], actions: ["revoke"], cleanupAction: null, recommended: false, enabled: true, size: null, ...extra });
const ALL = ["leftovers", "broken", "redundant", "hibernation", "permissions", "notifications", "installers", "suspicious"];
const done = (item, more) => ({ id: item.id, ok: true, status: "cleaned", message: null, title: item.id, app: null, changed: [], ...more });
const stayed = (item, message, more) => ({ id: item.id, ok: false, status: "kept", message, title: item.id, app: null, changed: [], ...more });

let state, calls, rows, scans;
test.beforeEach(() => {
  state = new HealthState(); calls = []; scans = []; rows = [row("a"), look("b")];
  cleanerApi.isElevated = async () => false;
  healthApi.scan = async (modules, onEvent) => {
    scans.push(modules);
    const reports = (modules.length ? modules : ALL).map((module) => ({ module, findings: rows.filter((f) => f.module === module), error: null }));
    for (const report of reports) onEvent({ event: "result", data: { report } });
    return reports;
  };
  healthApi.restoreList = async () => [];
  healthApi.recheck = async () => [];
  healthApi.batch = async (items, onEvent, automatic, closePrograms) => { calls.push({ ids: items.map((i) => i.id), automatic, closePrograms }); return items.map((i) => done(i)); };
});
test.afterEach(() => { if (confirmState.current) confirmState.answer(false); while (toast.visible.length) toast.dismiss(toast.visible[0].id); });
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));
const present = () => state.findings.map((f) => f.id).sort();

test("a scan chooses what is surely left over, also what only waits for its program, and leaves later choices alone", async () => {
  rows = [row("a"), look("b"), row("logs", { blocked: discord }), row("machine", { blocked: admin })];
  assert.equal(state.scannedAt, null);
  await state.scan();
  assert.deepEqual([...state.selected].sort(), ["a", "logs"]);
  assert.ok(state.scannedAt);
  state.toggle("a"); state.toggle("logs"); await state.scan();
  assert.equal(state.selected.size, 0);
});
test("what is surely left over goes without a question", async () => {
  await state.scan(); await state.clean();
  assert.deepEqual(calls, [{ ids: ["a"], automatic: true, closePrograms: [] }]);
  assert.equal(state.question, null);
  assert.deepEqual(present(), ["b"]);
  assert.equal(state.cleanupRun.message, "Done. 50 B went to the Recycle Bin.");
  assert.equal(scans.length, 1, "the answer says it all: no new scan");
  state.closeCleanup();
  assert.equal(state.cleanupRun, null);
});
test("anything else is asked about first, and a no changes nothing", async () => {
  await state.scan(); state.toggle("b");
  const work = state.clean(); await tick();
  assert.deepEqual(state.question.rows.map((f) => f.id), ["a", "b"]);
  assert.equal(state.busy, true);
  await state.scan(); await state.scanAndClean(); await state.undo({ id: "undo", title: "old", module: "redundant", at: 0, undo: { kind: "text" } });
  assert.equal(scans.length, 1, "nothing else starts while it asks");
  state.question.answer(null); await work;
  assert.equal(calls.length, 0);
  assert.equal(state.busy, false);
  assert.equal(state.question, null);
  assert.deepEqual([...state.selected].sort(), ["a", "b"]);
});
test("open programs are named, and close only when the user says so", async () => {
  rows = [row("a"), row("logs", { blocked: discord }), row("web", { blocked: steam })];
  await state.scan();
  let work = state.clean(); await tick();
  assert.deepEqual(state.question.programs, ["Discord", "Steam"]);
  state.question.answer("rest"); await work;
  assert.deepEqual(calls.pop(), { ids: ["a"], automatic: false, closePrograms: [] });
  assert.deepEqual(present(), ["logs", "web"]);
  work = state.clean(); await tick();
  state.question.answer("all"); await work;
  assert.deepEqual(calls.pop(), { ids: ["logs", "web"], automatic: false, closePrograms: ["Discord", "Steam"] });
  assert.deepEqual(present(), []);
});
test("a program that does not close leaves its things in the list, with the reason, until it is gone", async () => {
  rows = [row("logs", { blocked: discord })];
  await state.scan();
  healthApi.batch = async (items) => items.map((i) => stayed(i, "Discord did not close.", { changed: [rows[0]] }));
  const work = state.clean(); await tick();
  state.question.answer("all"); await work;
  assert.equal(state.failures.logs, "Discord did not close.");
  assert.deepEqual(state.cleanupRun.issues, ["Discord did not close."]);
  assert.equal(state.cleanupRun.message, "Done, with something to check.");
  assert.equal(state.selected.has("logs"), true, "the same button tries again");
  // The user closes it by hand: the page notices, and nothing stands in the way any more.
  Object.assign(globalThis, { window: new EventTarget(), document: { hidden: false } });
  healthApi.recheck = async () => [row("logs")];
  const stop = state.watch(); await tick(); stop();
  delete globalThis.window; delete globalThis.document;
  assert.equal(state.findings[0].blocked, null);
  assert.equal(state.failures.logs, undefined);
});
test("nobody looks at the programs while the window is hidden, or when there is nothing to look at", async () => {
  let looks = 0;
  healthApi.recheck = async () => { looks++; return []; };
  Object.assign(globalThis, { window: new EventTarget(), document: { hidden: true } });
  rows = [row("logs", { blocked: discord })]; await state.scan();
  state.watch()();
  document.hidden = false;
  rows = [toggle("zoom")]; await state.scan();
  state.watch()();
  assert.equal(looks, 0);
  rows = [row("cache")]; await state.scan();
  state.watch()(); await tick();
  delete globalThis.window; delete globalThis.document;
  assert.equal(looks, 1, "a cache whose program may be opened again");
});
test("what could not go stays chosen, and the next try clears what was said about it", async () => {
  await state.scan(); state.toggle("b");
  healthApi.batch = async (items) => items.map((i) => (i.id === "a" ? done(i) : { ...stayed(i, "Notepad has it open."), status: "failed" }));
  let work = state.clean(); await tick(); state.question.answer("all"); await work;
  assert.deepEqual([...state.selected], ["b"]);
  assert.deepEqual(state.failures, { b: "Notepad has it open." });
  healthApi.batch = async (items) => items.map((i) => done(i));
  work = state.clean(); await tick(); state.question.answer("all"); await work;
  assert.deepEqual(state.failures, {});
  assert.equal(state.selected.size, 0);
});
test("something that turns out to need an administrator is said once, and not tried again", async () => {
  rows = [look("old")];
  await state.scan(); state.toggle("old");
  healthApi.batch = async (items) => items.map((i) => stayed(i, "Only an administrator can do this.", { changed: [look("old", { blocked: admin })] }));
  const work = state.clean(); await tick(); state.question.answer("all"); await work;
  assert.deepEqual(state.findings[0].blocked, admin);
  assert.deepEqual(state.picked, []);
  await state.clean();
  assert.equal(state.question, null);
});
test("without an answer only a new scan tells how things are", async () => {
  await state.scan();
  healthApi.batch = async () => { throw new Error("Reply lost"); };
  await state.clean();
  assert.deepEqual(scans.at(-1), ["redundant"]);
  assert.equal(state.selected.has("a"), true);
  assert.equal(state.failures.a, "Reply lost");
  assert.equal(state.busy, false);
});
test("a scan that fails for a moment keeps the choices and what was said until the next one", async () => {
  await state.scan(); state.toggle("b"); state.failures = { b: "Locked" };
  const scan = healthApi.scan;
  healthApi.scan = async () => [{ module: "redundant", findings: [], error: "Cannot read cache" }];
  await state.scan(["redundant"]);
  assert.deepEqual([...state.selected].sort(), ["a", "b"]);
  healthApi.scan = scan;
  await state.scan();
  assert.deepEqual(state.picked.map((f) => f.id).sort(), ["a", "b"]);
  assert.equal(state.failures.b, "Locked");
  rows = [];
  await state.scan();
  assert.deepEqual([state.selected.size, state.failures], [0, {}], "gone for good");
});

test("Scan and clean cleans a fresh scan, and offers to close what was in the way", async () => {
  let release;
  const report = (module, findings, error = null) => ({ module, findings, error });
  healthApi.scan = () => new Promise((resolve) => { release = resolve; });
  healthApi.batch = async (items, onEvent, automatic, closePrograms) => {
    calls.push({ items, automatic, closePrograms });
    return items.map((i) => ({ cache: done(i), logs: stayed(i, "Discord is open and uses it."), setup: stayed(i, "You downloaded it yourself.") })[i.id]);
  };
  const run = state.scanAndClean();
  assert.equal(state.cleanupRun.phase, "scanning");
  await state.scanAndClean(); state.closeCleanup();
  assert.equal(state.cleanupRun.phase, "scanning", "one at a time, and it stays until it is over");
  release([
    report("redundant", [row("cache"), row("logs", { blocked: discord })]),
    report("leftovers", [row("partial", { module: "leftovers" })], "Cannot check installation paths"),
    report("installers", [look("setup", { module: "installers", flags: ["Downloads"] })]),
    report("broken", []),
  ]);
  await run;
  // Every finding of a complete scan goes to the backend, which decides; the one whose scan failed does not.
  assert.deepEqual(calls, [{ items: [{ id: "cache", action: "auto" }, { id: "logs", action: "auto" }, { id: "setup", action: "auto" }], automatic: true, closePrograms: [] }]);
  assert.equal(confirmState.current, null);
  assert.equal(state.busy, false);
  assert.deepEqual(state.cleanupRun.counts.map(({ label, value }) => [label, value]), [["Cleaned", 1], ["Stayed", 2]]);
  assert.deepEqual(state.cleanupRun.details.map(({ item, status }) => [item, status]), [["logs", "kept"], ["setup", "kept"], ["cache", "cleaned"]]);
  assert.match(state.cleanupRun.issues[0], /^Leftovers: Cannot check installation paths/);
  assert.match(state.cleanupRun.issues[1], /MYLE can close it for you/);
  assert.deepEqual(state.failures, {}, "nobody asked for these by hand");
  assert.deepEqual(state.waiting.map((f) => f.id), ["logs"]);
  assert.equal(state.selected.has("logs"), true, "ready for the button at the top");
  healthApi.batch = async (items, onEvent, automatic, closePrograms) => { calls.push({ ids: items.map((i) => i.id), automatic, closePrograms }); return items.map((i) => done(i)); };
  await state.closeAndClean();
  assert.deepEqual(calls.at(-1), { ids: ["logs"], automatic: false, closePrograms: ["Discord"] });
  assert.equal(state.cleanupRun.message, "Done. 50 B went to the Recycle Bin.");
  assert.deepEqual(state.waiting, []);
});
test("the summary says what happened: a program in the way, nothing sure, nothing at all", async () => {
  rows = [row("logs", { blocked: discord }), row("web", { blocked: steam, size: 2048 })];
  healthApi.batch = async (items) => items.map((i) => stayed(i, "It is open."));
  await state.scanAndClean();
  assert.equal(state.cleanupRun.message, "Discord and Steam are open, so 2.0 KB stayed.");
  rows = [look("folder", { module: "leftovers" })];
  await state.scanAndClean();
  assert.match(state.cleanupRun.message, /^Nothing was surely left over/);
  rows = [];
  await state.scanAndClean();
  assert.equal(state.cleanupRun.message, "Nothing is left over on this PC.");
  assert.deepEqual(state.cleanupRun.counts, []);
});
test("already gone, stayed and failed are counted apart, each with its program and reason", async () => {
  rows = [row("gone"), row("vm", { module: "leftovers", title: "VMware settings", app: "VMware", blocked: admin }), row("locked")];
  healthApi.batch = async (items) => items.map((i) => ({
    gone: done(i, { status: "alreadyGone" }), vm: stayed(i, "Only an administrator can do this.", { title: "VMware settings", app: "VMware" }), locked: { ...stayed(i, "Notepad has it open."), status: "failed" },
  })[i.id]);
  await state.scanAndClean();
  assert.deepEqual(state.cleanupRun.counts.map(({ label, value }) => [label, value]), [["Already gone", 1], ["Stayed", 1], ["Couldn't clean", 1]]);
  assert.equal(state.cleanupRun.message, "Done, with something to check.");
  assert.deepEqual(state.cleanupRun.issues, ["Notepad has it open."]);
  assert.deepEqual(state.cleanupRun.details.map(({ app, status }) => [app, status]), [[null, "failed"], ["VMware", "kept"], [null, "alreadyGone"]]);
  assert.deepEqual(present(), ["locked", "vm"]);
  assert.deepEqual(Object.keys(state.failures), ["locked"]);
});
test("a scan that cannot run ends the cleanup, and nothing old is cleaned instead", async () => {
  await state.scan();
  healthApi.scan = async () => { throw new Error("Scanner unavailable"); };
  await state.scanAndClean();
  assert.equal(calls.length, 0);
  assert.equal(state.busy, false);
  assert.equal(state.cleanupRun.phase, "finished");
  assert.match(state.cleanupRun.issues[0], /Scanner unavailable/);
});

test("a switch turns at once, stays where it is, and needs neither a question nor a scan", async () => {
  rows = [toggle("zoom"), toggle("chrome", { enabled: false, actions: ["allow"] })];
  await state.scan();
  healthApi.batch = async (items) => items.map((i) => done(i, { changed: [toggle("zoom", { enabled: false, actions: ["allow"] })] }));
  await state.use(state.findings.find((f) => f.id === "zoom"), "revoke");
  assert.deepEqual(state.findings.map((f) => [f.id, f.enabled]), [["zoom", false], ["chrome", false]]);
  assert.equal(scans.length, 1);
  await state.use(state.findings[0], "revoke");
  assert.equal(state.findings[0].enabled, false, "it only offers the way back now");
});
test("a page that is opened changes nothing, and a website that is blocked goes to the history", async () => {
  rows = [toggle("extension", { module: "suspicious", enabled: null, actions: ["open"], blocked: { kind: "program", name: "Google Chrome" } }), toggle("site", { module: "notifications", enabled: null, flags: ["Website"], actions: ["block"], blocked: { kind: "program", name: "Google Chrome" } })];
  await state.scan();
  const [site, extension] = ["site", "extension"].map((id) => state.findings.find((f) => f.id === id));
  await state.use(extension, "open");
  assert.equal(confirmState.current, null);
  assert.deepEqual(present(), ["extension", "site"]);
  let work = state.use(site, "block"); await tick();
  assert.match(confirmState.current.message, /^Google Chrome is open\. MYLE has to close it/);
  confirmState.answer(false); await work;
  assert.equal(calls.length, 1);
  work = state.use(site, "block"); await tick(); confirmState.answer(true); await work;
  assert.deepEqual(calls.at(-1), { ids: ["site"], automatic: false, closePrograms: ["Google Chrome"] });
  assert.deepEqual(present(), ["extension"]);
});
test("a whole group is asked about once, without the ones this account may not change", async () => {
  rows = [...Array.from({ length: 14 }, (_, i) => toggle("app" + i)), toggle("machine", { blocked: admin }), toggle("off", { enabled: false, actions: ["allow"] })];
  await state.scan();
  const work = state.useAll(state.findings, "revoke", "Block all"); await tick();
  assert.equal(confirmState.current.title, "Block all 14?");
  assert.match(confirmState.current.message, /and 2 more\./);
  confirmState.answer(true); await work;
  assert.equal(calls[0].ids.length, 14);
});
test("MYLE restarted as administrator goes on by itself, once", async () => {
  const kept = new Map();
  globalThis.localStorage = { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)), removeItem: (key) => kept.delete(key) };
  cleanerApi.relaunchElevated = async () => {};
  await state.relaunchElevated();
  // The new copy, with the rights.
  cleanerApi.isElevated = async () => true;
  const next = new HealthState(); await next.resume();
  assert.deepEqual(scans, [["leftovers", "broken", "redundant", "installers"]]);
  await new HealthState().resume();
  assert.equal(scans.length, 1);
  cleanerApi.relaunchElevated = async () => { throw "Administrator approval was declined."; };
  await state.relaunchElevated(); await new HealthState().resume();
  assert.equal(scans.length, 1, "declined: nothing to go on with");
  delete globalThis.localStorage;
});
