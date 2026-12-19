import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";
import { checkUninstallLabel, cleanupOutcomeCopy, uninstallOutcomeCopy } from "../../frontend/app/pages/uninstall-apps/result-copy.ts";

const source = readFileSync(new URL("../../frontend/app/pages/uninstall-apps/state.svelte.ts", import.meta.url), "utf8")
  .replace(/^import .*\r?\n/gm, "")
  .replace(/^export /gm, "");
const executable = transpileModule(source + "\nglobalThis.state = uninstallState;", {
  compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext },
}).outputText;
const settleSizes = () => new Promise(resolve => setImmediate(resolve));

function harness({ blocked = false, measured = [], batchResult = [], runBatch, readSizes, readHistory, start, preview, previewAll, recheck, apply, applyAutomatic, backUpFolder, confirm = async () => true, createRestorePoint, monitorStatus, monitorLogs, stored = {} } = {}) {
  const calls = { list: 0, history: 0, sizes: 0 };
  const actions = [];
  const inventory = { apps: [{ id: "app", canUninstall: true, sizePending: true }], storeError: null, sizeScanId: "initial" };
  let now = 0;
  let list = () => Promise.resolve(inventory);
  const sandbox = vm.createContext({
    $state: (value) => value,
    $derived: (value) => value,
    performance: { now: () => now },
    readJson: (key, fallback) => stored[key] ? JSON.parse(stored[key]) : fallback,
    writeJson: (key, value) => { stored[key] = JSON.stringify(value); },
    operationGate: { lockedFor: () => blocked, begin: () => !blocked, end: () => {} },
    confirm,
    uninstallOutcomeCopy,
    api: {
      list: (onDesktop) => { calls.list++; return list(onDesktop); },
      history: async () => { calls.history++; return readHistory?.() ?? { jobs: [], changes: [] }; },
      sizes: async (...args) => { calls.sizes++; return readSizes?.(...args) ?? measured; },
      start,
      preview,
      previewAll,
      recheck,
      apply,
      applyAutomatic,
      backUpFolder,
      createRestorePoint,
      monitorStatus,
      monitorLogs,
      batch: async (ids, localRemovals, steamEntries, autoCleanup, report, restorePoint) => {
        actions.push(["batch", [...ids], [...localRemovals], [...steamEntries], autoCleanup]);
        if (runBatch) return runBatch({ ids, autoCleanup, report, restorePoint });
        return { results: batchResult, error: null };
      },
    },
  });
  vm.runInContext(executable, sandbox);
  Object.defineProperty(sandbox.state, "locked", { get: () => sandbox.state.busy || blocked });
  return {
    state: sandbox.state,
    inventory,
    calls,
    actions,
    advance: (ms) => { now += ms; },
    replaceList: (next) => { list = next; },
  };
}

test("saved uninstall results explain what users can do about blocked removal", () => {
  assert.deepEqual(uninstallOutcomeCopy({
    status: "failed",
    message: "Could not run the uninstaller: In use by NVIDIA Broadcast, Microsoft Edge",
  }), {
    label: "Files in use",
    message: "Close NVIDIA Broadcast and Microsoft Edge, then try uninstalling again.",
  });
  assert.equal(uninstallOutcomeCopy({
    status: "failed",
    message: "Could not run the uninstaller: Another installed app uses this folder. It was kept.",
  }).label, "Shared folder kept");
  assert.equal(uninstallOutcomeCopy({
    status: "awaitingLauncher",
    message: "Finish uninstalling in Steam, then choose Check again.",
  }).message, "Finish uninstalling in Steam, then check the uninstall status here.");
  assert.equal(checkUninstallLabel("stillInstalled"), "Check uninstall status");
  assert.equal(checkUninstallLabel("rebootRequired"), "Check after restart");
});

test("saved cleanup issues distinguish a rescan, a live executable and a protected key from a failed deletion", () => {
  for (const [message, status] of [
    ["The Registry key changed. Preview again before removing anything.", "changed"],
    ["The executable is present again or could not be checked. Scan again.", "waitingForFiles"],
    ["The Registry key TypeLib is shared by Windows or other programs.", "protected"],
    ["The administrator cleanup could not be verified.", "failed"],
  ]) {
    assert.equal(cleanupOutcomeCopy({ status: "failed", message }).status, status);
  }
});

test("cleanup retains partial results and reports already-gone and scheduled items separately", async () => {
  const { state } = harness({
    apply: async (id, selected) => {
      assert.equal(id, "preview");
      assert.deepEqual([...selected], ["one", "two", "three", "four", "five"]);
      return {
        changes: [{ status: "recycled" }, { status: "alreadyGone" }, { status: "scheduled" }, { status: "waitingForFiles" }],
        remaining: 1,
        message: "The app was detected again. The remaining items were kept.",
      };
    },
  });
  state.preview = { id: "preview", name: "Fixture", findings: ["one", "two", "three", "four", "five"].map(id => ({ id, eligible: true })) };
  state.selectUserItems();
  await state.apply();
  assert.equal(state.error, "");
  assert.equal(state.cleanupRun.phase, "finished");
  assert.deepEqual(Array.from(state.cleanupRun.counts, ({ label, value }) => [label, value]), [
    ["Cleaned", 1], ["Kept", 1], ["Waiting for files", 1], ["Pending restart", 1], ["Already gone", 1],
  ]);
  assert.match(state.cleanupRun.issues[0], /The app was detected again/);
  assert.equal(state.tab, "installed");
});

test("selecting user cleanup items excludes items that need administrator approval", () => {
  const { state } = harness();
  state.preview = { findings: [
    { id: "user", eligible: true },
    { id: "machine", eligible: true, needsAdmin: true },
    { id: "review", eligible: false },
  ] };
  state.select("machine", true);
  state.selectUserItems();
  assert.deepEqual([...state.selected], ["user"]);
  state.select("machine", true);
  assert.deepEqual([...state.selected], ["user", "machine"]);
  state.clearCleanupSelection();
  assert.equal(state.selected.length, 0);
});

test("history cleanup opens the progress dialog and applies its fresh scan automatically", async () => {
  let resolvePreview;
  let resolveApply;
  const removed = [];
  let scans = 0;
  const kept = [{ id: "profile", eligible: true, containsPersonalData: true }];
  const { state } = harness({
    confirm: () => assert.fail("automatic cleanup already started from its button"),
    previewAll: (report, jobs) => {
      assert.deepEqual(jobs, ["job"]);
      if (++scans > 1) return Promise.resolve({ id: "kept", name: "Leftovers", findings: kept });
      report({ checked: 1, total: 2 });
      return new Promise(resolve => { resolvePreview = resolve; });
    },
    applyAutomatic: async (id, report) => {
      removed.push(id);
      report({ checked: 1, total: 2 });
      return new Promise(resolve => { resolveApply = resolve; });
    },
  });
  const cleanup = state.cleanLeftovers(["job"]);
  assert.equal(state.cleanupRun.phase, "scanning");
  assert.equal(state.cleanupRun.message, "Checked 1 of 2 apps.");
  await state.cleanLeftovers(["job"]);
  assert.equal(scans, 1);
  resolvePreview({ id: "history", name: "History leftovers", findings: [
    { id: "cache", eligible: true, level: "veryGood" },
    ...kept,
  ] });
  await settleSizes();
  assert.equal(state.cleanupRun.phase, "cleaning");
  assert.equal(state.cleanupRun.progress, 0.5);
  resolveApply({ changes: [{ status: "recycled" }], remaining: 1, message: null });
  await cleanup;
  assert.deepEqual(removed, ["history"]);
  assert.equal(state.preview, null);
  assert.equal(state.cleanupRun.phase, "finished");
  assert.equal(state.cleanupRun.canInspect, true);
  assert.deepEqual(Array.from(state.cleanupRun.counts, ({ label, value }) => [label, value]), [["Cleaned", 1], ["Kept", 1]]);
  await state.inspectCleanup();
  assert.equal(state.cleanupRun, null);
  assert.equal(state.preview.id, "kept");
  assert.equal(state.selected.length, 0);
  assert.deepEqual(removed, ["history"]);
});

test("checking an earlier failed uninstall opens the findings without selecting or removing them", async () => {
  const findings = [{ id: "steam-folder", eligible: true }];
  const { state, calls } = harness({
    preview: async id => {
      assert.equal(id, "failed-obs-job");
      return { id: "review", name: "OBS Studio", findings };
    },
    apply: async () => assert.fail("the user has not selected any leftovers"),
    applyAutomatic: async () => assert.fail("the check must be preview only"),
  });
  await state.reviewFailedUninstall("failed-obs-job");
  assert.equal(state.error, "");
  assert.equal(state.preview.findings, findings);
  assert.equal(state.selected.length, 0);
  assert.equal(calls.history, 1);
});

test("the visible app checkbox preserves selections outside the current view", () => {
  const { state } = harness();
  state.queueMany(["hidden", "visible-one", "visible-two"], true);
  state.queueMany(["visible-one", "visible-two"], false);
  assert.deepEqual([...state.queued], ["hidden"]);
  state.queueMany(["visible-one", "visible-two"], true);
  assert.deepEqual([...state.queued], ["hidden", "visible-one", "visible-two"]);
});

test("a recovered monitor status clears the warning while preserving saved captures", async () => {
  let unavailable = false;
  let logReads = 0;
  const { state } = harness({
    monitorStatus: async () => {
      if (unavailable) throw new Error("Monitor connection interrupted");
      return { active: true, tracking: 1 };
    },
    monitorLogs: async () => { logReads++; return [{ id: "capture" }]; },
  });
  await state.refreshMonitor();
  unavailable = true;
  await state.refreshMonitor();
  assert.match(state.monitorReadError, /Monitor connection interrupted/);
  unavailable = false;
  await state.refreshMonitor();
  assert.equal(state.monitorReadError, "");
  assert.equal(state.logs[0].id, "capture");
  assert.equal(logReads, 1);
});

test("the uninstall panel rechecks a pending removal and opens its leftover review", async () => {
  const { state } = harness({
    start: async () => ({ id: "job", name: "Fixture", status: "stillInstalled", message: "Windows still lists this installation." }),
    recheck: async id => {
      assert.equal(id, "job");
      return { id, name: "Fixture", status: "removed", message: "Windows no longer lists this installation." };
    },
    preview: async id => {
      assert.equal(id, "job");
      return { id: "preview", name: "Fixture", findings: [{ id: "file", eligible: true }] };
    },
  });
  state.start({ id: "app", name: "Fixture", canUninstall: true });
  await state.confirmOperation();
  assert.equal(state.operation.jobId, "job");
  assert.equal(state.resultStatus, "stillInstalled");
  await state.verifyOperation();
  assert.equal(state.resultStatus, "removed");
  assert.equal(state.operation.phase, "finished");
  assert.equal(state.operation.review.id, "preview");
});

test("a stale Steam entry has immediate visible progress and no empty review panel", async () => {
  let send;
  let finish;
  const { state } = harness({
    start: (id, local, entryOnly, autoCleanup, report) => {
      assert.equal(id, "bombanana");
      assert.equal(local, true);
      assert.equal(entryOnly, true);
      assert.equal(autoCleanup, true);
      send = report;
      return new Promise(resolve => { finish = resolve; });
    },
    preview: async () => assert.fail("the uninstall command already cleaned up"),
  });
  state.start({ id: "bombanana", name: "BOMBANANA!", canUninstall: true,
    steamStatus: "noFiles", steamLocalRemoval: true });
  assert.equal(state.operation.phase, "confirm");
  assert.equal(state.operation.request.label, "Remove Steam entry");
  assert.equal(send, undefined);
  const removal = state.confirmOperation();
  await settleSizes();
  assert.equal(state.work.title, "BOMBANANA!");
  assert.match(state.work.message, /checking/i);
  send({ kind: "started", appName: "BOMBANANA!", jobId: "job", action: "steamEntry" });
  assert.match(state.work.message, /Windows entry/i);
  send({ kind: "scanningLeftovers", appName: "BOMBANANA!" });
  assert.match(state.work.message, /scanning for leftovers/i);
  const cache = { key: "cache-1", label: "C:/example/GPUCache/data", category: "cache", sizeBytes: 16, status: "found" };
  send({ kind: "leftoversFound", jobId: "job", total: 1, complete: false, findings: [cache] });
  assert.equal(state.operation.totalFound, 1);
  assert.equal(state.operation.findings[0].category, "cache");
  send({ kind: "leftoversFound", jobId: "old-job", total: 99, complete: true, findings: [] });
  assert.equal(state.operation.totalFound, 1);
  send({ kind: "leftoversFound", jobId: "job", total: 1, complete: true, findings: [cache] });
  send({ kind: "cleaningLeftovers", appName: "BOMBANANA!" });
  assert.match(state.work.message, /removing verified leftovers/i);
  send({ kind: "leftoverHandled", jobId: "job", key: "cache-1", status: "recycled" });
  assert.equal(state.operation.findings[0].status, "recycled");
  finish({ id: "job", name: "BOMBANANA!", status: "removed", message: "MYLE removed the outdated Windows entry for this Steam app. The game files were already gone.", cleanup: { removed: 1, remaining: 0, failed: 0 } });
  await removal;
  assert.equal(state.work, null);
  assert.equal(state.preview, null);
  assert.equal(state.resultStatus, "removed");
  assert.equal(state.operation.phase, "finished");
  assert.equal(state.operation.findings[0].status, "recycled");
  assert.match(state.result, /files were already gone/i);
  assert.match(state.result, /1 leftover removed automatically/);
});

test("installed Steam apps continue to open Steam and offer verified leftovers after removal", async () => {
  let finish;
  const { state } = harness({
    start: (_id, local, entryOnly, autoCleanup, report) => {
      assert.equal(local, false);
      assert.equal(entryOnly, false);
      assert.equal(autoCleanup, true);
      report({ kind: "started", appName: "Sample Game", jobId: "job", action: "steam" });
      report({ kind: "waitingForSteam", appName: "Sample Game" });
      return new Promise(resolve => { finish = resolve; });
    },
    preview: async () => assert.fail("review uses the remaining findings from this uninstall"),
  });
  state.start({ id: "steam", name: "Sample Game", canUninstall: true, steamStatus: "installed" });
  const removal = state.confirmOperation();
  await settleSizes();
  assert.match(state.work.message, /finish.*Steam/i);
  assert.equal(state.preview, null);
  finish({ id: "job", name: "Sample Game", status: "removed", message: "The installation was removed.", cleanup: { removed: 0, remaining: 1, failed: 0, preview: { id: "preview", name: "Sample Game", findings: [{ id: "file", eligible: true }] } } });
  await removal;
  assert.equal(state.preview, null);
  state.reviewOperation();
  assert.equal(state.preview.findings.length, 1);
});

test("an opted-in restore point runs before uninstall and the review-only choice reaches Windows", async () => {
  const sequence = [];
  const { state } = harness({
    createRestorePoint: async () => { sequence.push("restore point"); },
    start: async (_id, _local, _entryOnly, autoCleanup) => {
      sequence.push("uninstall");
      assert.equal(autoCleanup, false);
      return { id: "job", name: "Sample", status: "removed", message: "Removed." };
    },
  });
  state.start({ id: "sample", name: "Sample", sizeBytes: 1200, canUninstall: true });
  assert.equal(state.operation.request.apps[0].name, "Sample");
  assert.equal(state.operation.request.apps[0].sizeBytes, 1200);
  state.operation.request.options.restorePoint = true;
  state.operation.request.options.autoCleanup = false;
  await state.confirmOperation();
  assert.deepEqual(sequence, ["restore point", "uninstall"]);
});

test("a failed restore point pauses before any uninstaller starts", async () => {
  const { state } = harness({
    createRestorePoint: async () => { throw new Error("System Protection is off."); },
    start: async () => assert.fail("the user cancelled after the restore point failed"),
  });
  state.start({ id: "sample", name: "Sample", sizeBytes: null, canUninstall: true });
  state.operation.request.options.restorePoint = true;
  await state.confirmOperation();
  assert.equal(state.operation.phase, "restoreIssue");
  assert.match(state.operation.restoreIssue, /System Protection is off/);
  state.dismissOperation();
  assert.equal(state.operation, null);
});

test("the queue requests the restore point and automatic cleanup in one native call", async () => {
  const calls = [];
  const { state } = harness({
    createRestorePoint: async () => assert.fail("a queue must not ask for independent restore approval"),
    runBatch: async ({ ids, autoCleanup, restorePoint }) => {
      calls.push({ ids: [...ids], autoCleanup, restorePoint });
      return { results: [], error: null };
    },
  });
  state.apps = [{ id: "first", name: "First", canUninstall: true }, { id: "second", name: "Second", canUninstall: true }];
  state.queued = ["first", "second"];
  state.batch({ restorePoint: true, autoCleanup: true });
  await state.confirmOperation();
  assert.deepEqual(calls, [{ ids: ["first", "second"], autoCleanup: true, restorePoint: true }]);
});

test("a failed queue restore point waits for explicit confirmation before retrying", async () => {
  const calls = [];
  const { state } = harness({
    runBatch: async ({ restorePoint }) => {
      calls.push(restorePoint);
      return { results: [], error: null, restoreIssue: restorePoint ? "System Protection is off." : undefined };
    },
  });
  state.apps = [{ id: "first", name: "First", canUninstall: true }];
  state.queued = ["first"];
  state.batch({ restorePoint: true, autoCleanup: true });
  await state.confirmOperation();
  assert.deepEqual(calls, [true]);
  assert.equal(state.operation.phase, "restoreIssue");
  assert.match(state.operation.restoreIssue, /System Protection is off/);
  await state.confirmOperation();
  assert.deepEqual(calls, [true, false]);
});

test("a folder above the Recycle Bin limit needs explicit confirmation before moving to backup", async () => {
  const sent = [];
  let approved = false;
  const { state } = harness({
    confirm: async () => approved,
    backUpFolder: async (id) => {
      sent.push(id);
      return { id, name: "Example", status: "removed", message: "The Recycle Bin couldn't take this item. MYLE moved it to a local backup." };
    },
  });
  const job = { id: "history-job", appId: "app", name: "Example", status: "failed", canBackUpFolder: true };
  await state.backUpFolder({ ...job, canBackUpFolder: false });
  await state.backUpFolder(job);
  assert.deepEqual(sent, []);
  approved = true;
  await state.backUpFolder(job);
  assert.deepEqual(sent, ["history-job"]);
  assert.equal(state.resultStatus, "removed");
  assert.match(state.result, /local backup/);
});

test("idle preload reads the list and leaves the folders until the page opens", async () => {
  const { state, calls } = harness({ measured: [{ appId: "app", sizeBytes: 1024, sizeSource: "installFolder" }] });
  await state.preload();
  assert.equal(state.apps.length, 1);
  assert.equal(state.apps[0].sizePending, true);
  assert.deepEqual(calls, { list: 1, history: 0, sizes: 0 });
  await state.load();
  await settleSizes();
  assert.equal(state.apps[0].sizeBytes, 1024);
  await state.load();
  assert.deepEqual(calls, { list: 1, history: 0, sizes: 1 });
});

test("measured sizes are kept across lists and starts, and Refresh checks them behind what it shows", async () => {
  const stored = {};
  const skipped = [];
  let bytes = 1024;
  const options = { stored, readSizes: async (_scan, _report, skip) => {
    skipped.push([...skip]);
    return ["app", "second"].filter(id => !skip.includes(id)).map(appId => ({ appId, sizeBytes: bytes, sizeSource: "installFolder" }));
  } };
  const apps = (...ids) => ids.map(id => ({ id, canUninstall: true, sizeBytes: null, sizeSource: null, sizePending: true }));
  const first = harness(options);
  first.inventory.apps = apps("app");
  await first.state.load();
  await settleSizes();

  // The next start, with one app more: only that one is measured.
  const next = harness(options);
  next.replaceList(async () => ({ apps: apps("app", "second"), sizeScanId: "next" }));
  bytes = 4096;
  await next.state.load();
  assert.equal(next.state.apps[0].sizeBytes, 1024);
  assert.equal(next.state.apps[0].sizePending, false);
  await settleSizes();
  assert.deepEqual(skipped, [[], ["app"]]);
  assert.equal(next.state.apps[1].sizeBytes, 4096);

  // After an uninstall nothing is measured again; Refresh measures, with the old sizes on screen.
  next.replaceList(async () => ({ apps: apps("app", "second"), sizeScanId: "after" }));
  await next.state.refresh(false);
  await settleSizes();
  assert.equal(skipped.length, 2);
  next.replaceList(async () => ({ apps: apps("app", "second"), sizeScanId: "fresh" }));
  await next.state.refresh();
  assert.equal(next.state.apps[0].sizeBytes, 1024);
  await settleSizes();
  assert.deepEqual(skipped[2], []);
  assert.equal(next.state.apps[0].sizeBytes, 4096);
  assert.deepEqual(Object.keys(JSON.parse(stored["myle.uninstall.sizes"])), ["app", "second"]);
});

test("the list opens without waiting for history and refresh discards results from the old scan", async () => {
  const scans = new Map();
  const { state, inventory, replaceList } = harness({
    readHistory: () => new Promise(() => {}),
    readSizes: (id, report) => new Promise(resolve => scans.set(id, { report, resolve })),
  });
  await state.load();
  await settleSizes();
  assert.equal(state.apps.length, 1);
  assert.equal(state.historyLoading, false);
  void state.refreshHistory();
  assert.equal(state.historyLoading, true);
  assert.ok(scans.has("initial"));

  replaceList(async () => ({ ...inventory, sizeScanId: "refreshed", apps: [{ id: "app", sizePending: true }] }));
  await state.refresh();
  const oldSize = { appId: "app", sizeBytes: 1024, sizeSource: "installFolder" };
  scans.get("initial").report(oldSize);
  scans.get("initial").resolve([oldSize]);
  await settleSizes();
  assert.equal(state.apps[0].sizePending, true);
  scans.get("refreshed").resolve([{ ...oldSize, sizeBytes: 2048 }]);
  await settleSizes();
  assert.equal(state.apps[0].sizeBytes, 2048);
});

test("opening during preload shares the inventory request", async () => {
  const { state, calls, inventory, replaceList } = harness();
  let release;
  replaceList(() => new Promise(resolve => { release = resolve; }));
  const preload = state.preload();
  const opening = state.load();
  assert.equal(calls.list, 1);
  assert.equal(state.loading, true);
  release(inventory);
  await Promise.all([preload, opening]);
  assert.deepEqual(calls, { list: 1, history: 0, sizes: 1 });
  assert.equal(state.loading, false);
});

test("desktop preview renders before Store inventory and does not become an actionable list", async () => {
  const { state, inventory, calls, replaceList } = harness();
  let release;
  let sendPreview;
  replaceList(onDesktop => new Promise(resolve => {
    release = resolve;
    sendPreview = onDesktop;
  }));
  const initial = state.load();
  sendPreview([{ id: "app", canUninstall: false }]);
  assert.equal(state.desktopPreview.length, 1);
  assert.equal(state.apps.length, 0);
  assert.equal(state.checked, false);
  assert.equal(calls.sizes, 0);

  release(inventory);
  await initial;
  sendPreview([{ id: "old" }]);
  assert.equal(state.desktopPreview.length, 0);
  assert.equal(state.apps[0].canUninstall, true);
  assert.equal(state.checked, true);
});

test("old or failed inventory is retried and Refresh always reads Windows again", async () => {
  const { state, calls, inventory, advance, replaceList } = harness();
  replaceList(() => Promise.reject(new Error("Windows inventory unavailable")));
  await state.preload();
  assert.equal(state.checked, false);
  replaceList(() => Promise.resolve(inventory));
  await state.load();
  assert.equal(state.apps.length, 1);
  assert.equal(calls.list, 2);
  advance(10 * 60_000);
  await state.load();
  assert.equal(calls.list, 3);
  await state.refresh();
  assert.equal(calls.list, 4);
});

test("idle preload skips an active operation from another page", async () => {
  const { state, calls } = harness({ blocked: true });
  await state.preload();
  assert.deepEqual(calls, { list: 0, history: 0, sizes: 0 });
});

test("the verified Adobe estimate stays visible alongside the measured install folder", async () => {
  const { state, inventory } = harness({
    measured: [{ appId: "app", sizeBytes: 5_821_585_547, sizeSource: "installFolder" }],
  });
  Object.assign(inventory.apps[0], { sizeBytes: 6_542_862_336, sizeSource: "adobeInstaller" });
  await state.load();
  await settleSizes();
  assert.equal(state.apps[0].sizeBytes, 6_542_862_336);
  assert.equal(state.apps[0].sizeSource, "adobeInstaller");
  assert.equal(state.apps[0].folderSizeBytes, 5_821_585_547);
  assert.equal(state.apps[0].sizePending, false);
});

test("an ordinary registry estimate or a smaller Adobe estimate yields to the measured folder", async () => {
  for (const [sizeSource, sizeBytes] of [["registry", 9_000], ["adobeInstaller", 100]]) {
    const { state, inventory } = harness({
      measured: [{ appId: "app", sizeBytes: 5_000, sizeSource: "installFolder" }],
    });
    Object.assign(inventory.apps[0], { sizeBytes, sizeSource });
    await state.load();
    await settleSizes();
    assert.equal(state.apps[0].sizeBytes, 5_000);
    assert.equal(state.apps[0].sizeSource, "installFolder");
  }
});

test("Steam folder rows use the normal app size scan", async () => {
  const { state, inventory, calls } = harness({
    measured: [{ appId: "steam-folder:sample", sizeBytes: 12345, sizeSource: "installFolder" }],
  });
  inventory.apps = [{ id: "steam-folder:sample", name: "Sample", location: "D:/SteamLibrary/steamapps/common/Sample",
    kind: "win32", steamStatus: "filesOnly", sizeBytes: null, sizePending: true, canUninstall: false }];
  await state.load();
  await settleSizes();
  assert.equal(calls.sizes, 1);
  assert.equal(state.apps[0].sizeBytes, 12345);
  assert.equal(state.apps[0].sizePending, false);
});

test("Steam estimates are replaced by measured sizes when game files are available", async () => {
  const { state, inventory } = harness({
    measured: [{ appId: "with-files", sizeBytes: 2048, sizeSource: "installFolder" }],
  });
  inventory.apps = [
    { id: "missing-files", sizeBytes: 1706158457, sizeSource: "steamEstimate", sizePending: false },
    { id: "with-files", sizeBytes: 1706158457, sizeSource: "steamEstimate", sizePending: true },
  ];
  await state.load();
  await settleSizes();
  assert.equal(state.apps[0].sizeBytes, 1706158457);
  assert.equal(state.apps[0].sizeSource, "steamEstimate");
  assert.equal(state.apps[1].sizeBytes, 2048);
  assert.equal(state.apps[1].sizeSource, "installFolder");
});

test("mixed selection shows failed apps, accounts for later removals, and preserves unfinished items", async () => {
  const { state, inventory, actions } = harness({ batchResult: [
    { id: "removed-1", appId: "app", status: "removed", cleanup: { removed: 2, remaining: 1 } },
    { id: "", appId: "steam", name: "", status: "failed", message: "The installation changed." },
    { id: "removed-2", appId: "stale", status: "removed" },
  ] });
  inventory.apps.push(
    { id: "steam", name: "Sample Game", canUninstall: true, steamStatus: "installed" },
    { id: "stale", name: "Old Game", canUninstall: true, steamStatus: "noFiles", steamLocalRemoval: true },
    { id: "obs", name: "OBS Studio", canUninstall: true, localFolderRemoval: true },
  );
  await state.load();
  state.queueMany(["app", "steam", "stale", "obs"], true);
  state.batch();
  assert.equal(actions.length, 0);
  await state.confirmOperation();
  assert.deepEqual(actions, [["batch", ["app", "steam", "stale", "obs"], ["stale", "obs"], ["stale"], true]]);
  assert.deepEqual([...state.queued], ["steam", "obs"]);
  assert.equal(state.operation.queueResults[1].name, "Sample Game");
  assert.match(state.result, /2 of 4 apps removed/);
  assert.match(state.result, /1 uninstall is unfinished.*1 app was left in the queue/);
  assert.match(state.result, /Removed 2 leftovers automatically/);
  assert.match(state.result, /See cleanup details for 1 app in History/);
});

test("ticking a group takes every eligible item in it and leaves the rest of the selection", async () => {
  const { state } = harness();
  state.preview = { id: "p", name: "App", findings: [
    { id: "a", eligible: true }, { id: "b", eligible: false }, { id: "c", eligible: true }, { id: "d", eligible: true },
  ] };
  state.select("d", true);
  state.selectMany(["a", "b", "c"], true);
  assert.deepEqual([...state.selected].sort(), ["a", "c", "d"]);
  state.selectMany(["a", "c"], false);
  assert.deepEqual([...state.selected], ["d"]);
});

test("a program without a Windows entry says its folder goes to the Recycle Bin, OBS keeps its own words", async () => {
  const { state } = harness();
  const folder = { id: "folder:c:\\tool:00", name: "Tool", canUninstall: true, localFolderRemoval: true };
  const obs = { id: "obs-folder:c:\\obs:00", name: "OBS Studio", canUninstall: true, localFolderRemoval: true };
  state.start(folder);
  assert.equal(state.operation.request.label, "Remove files");
  assert.match(state.operation.request.notices.join(" "), /no uninstaller for this program.*Recycle Bin/);
  assert.doesNotMatch(state.operation.request.notices.join(" "), /OBS/);
  state.dismissOperation();
  state.start(obs);
  assert.match(state.operation.request.notices.join(" "), /Shared OBS settings are kept/);
  assert.equal(state.operation.request.notices.length, 1);
});

test("leftover cleanup details name each app, item and reason from the backend's answer", async () => {
  const { state } = harness({
    previewAll: async () => ({ id: "history", name: "History leftovers", findings: [{ id: "cache", eligible: true, level: "veryGood" }, { id: "drv", eligible: true }] }),
    applyAutomatic: async () => ({
      changes: [
        { status: "recycled", label: "Cache", app: "Fixture App", message: null },
        { status: "failed", label: "Logs", app: "Fixture App", message: "Open in another program." },
      ],
      remaining: 1,
      message: null,
      kept: [{ app: "Fixture App", label: "fixturedrv", reason: "Kernel driver: MYLE never removes drivers on its own." }],
    }),
  });
  await state.cleanLeftovers(["job"]);
  assert.equal(state.cleanupRun.phase, "finished");
  assert.deepEqual(Array.from(state.cleanupRun.details, ({ app, item, status, reason }) => [app, item, status, reason]), [
    ["Fixture App", "Logs", "failed", "Open in another program."],
    ["Fixture App", "fixturedrv", "kept", "Kernel driver: MYLE never removes drivers on its own."],
    ["Fixture App", "Cache", "cleaned", null],
  ]);
  assert.deepEqual(Array.from(state.cleanupRun.counts, ({ label, value }) => [label, value]), [["Cleaned", 1], ["Kept", 1], ["Couldn't clean", 1]]);
});
