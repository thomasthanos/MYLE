import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";
// The real page state, with only the native calls and the browser bits Node does not have replaced; see the Game Saves tests for the same pattern.
const storage = new Map();
Object.defineProperty(globalThis, "localStorage", {
  configurable: true,
  value: {
    getItem: (key) => storage.get(key) ?? null,
    setItem: (key, value) => storage.set(key, value),
  },
});
Object.defineProperty(globalThis, "isTauri", { configurable: true, value: true });
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier === "svelte/reactivity") {
      return next(new URL("../../node_modules/svelte/src/reactivity/index-client.js", import.meta.url).href, context);
    }
    if (specifier.startsWith(".") && context.parentURL) {
      const base = new URL(specifier, context.parentURL);
      for (const suffix of [".ts", ".svelte.ts"]) {
        if (existsSync(fileURLToPath(base) + suffix)) return next(base.href + suffix, context);
      }
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".svelte.ts")) return next(url, context);
    const source = transpileModule(readFileSync(fileURLToPath(url), "utf8"), {
      compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext },
    }).outputText;
    return {
      format: "module",
      source: compileModule(source, { filename: fileURLToPath(url), generate: "client" }).js.code,
      shortCircuit: true,
    };
  },
});
const { projectBackupsState: state } = await import("../../frontend/app/pages/project-backups/state.svelte.ts");
const { projectBackupsApi: api } = await import("../../frontend/app/pages/project-backups/api.ts");
const { badges } = await import("../../frontend/lib/badges.svelte.ts");
const { toast } = await import("../../frontend/lib/toast.svelte.ts");
const { nav } = await import("../../frontend/lib/nav.svelte.ts");
hooks.deregister();
const DAY = 86_400_000;
const now = Date.UTC(2026, 9, 8, 12, 0, 0);
const project = (id, extra = {}) => ({
  id,
  name: id,
  appName: id,
  sourcePath: `H:\\Projects\\${id}`,
  closeApp: null,
  extraExclusions: [],
  keep: [],
  lastBackup: null,
  lastResult: null,
  ...extra,
});
const backedUp = (id, daysAgo, zipSize = 1_000) =>
  project(id, {
    lastBackup: { name: `${id}_D1_V1`, createdAt: now - daysAgo * DAY, fileCount: 3, zipSize },
    lastResult: { at: now - daysAgo * DAY, ok: true, cancelled: false, code: null, error: null },
  });
function setup(projects, missing = []) {
  state.page = {
    ...state.page,
    settings: { ...state.page.settings, provider: "googleDrive", cloudFolder: "G:\\My Drive", projects },
    missingSources: missing,
    backupRoot: "G:\\My Drive\\Projects Backup",
    destinationError: null,
  };
  state.clock = now;
  // These age/group fixtures describe completed discovery. Reinstall cases below use a fresh state with no check results or local history at all.
  state.changes = Object.fromEntries(projects.filter((one) => !one.lastBackup).map((one) => [one.id, answer(one.id, "noBackup", now)]));
  state.query = "";
  state.filter = "all";
}
const keys = (groups) => groups.map((group) => group.key);
test.beforeEach(() => {
  setup([]);
});
test("a project is placed by what happened to it last", () => {
  setup(
    [
      backedUp("fresh", 1),
      backedUp("due", 10),
      backedUp("stale", 45),
      project("never"),
      project("moved"),
      project("failed", {
        lastBackup: { name: "failed_D1_V1", createdAt: now - 40 * DAY, fileCount: 1, zipSize: 10 },
        lastResult: { at: now - 2 * DAY, ok: false, cancelled: false, code: "CLOUD_NOT_READY", error: "not running" },
      }),
    ],
    ["moved"],
  );
  assert.equal(state.health(state.projects[0]), "ok");
  assert.equal(state.health(state.projects[1]), "due");
  assert.equal(state.health(state.projects[2]), "stale");
  assert.equal(state.health(state.projects[3]), "never");
  assert.equal(state.health(state.projects[4]), "missing");
  assert.equal(state.health(state.projects[5]), "failed");
  assert.equal(state.needsAttention(state.projects[0]), false);
  assert.equal(state.needsAttention(state.projects[1]), false, "ten days old is not a problem yet");
  assert.equal(state.needsAttention(state.projects[2]), true);
});
test("a cancelled attempt is told apart from a failed one", () => {
  setup([project("stopped", { lastResult: { at: now - 3_600_000, ok: false, cancelled: true, code: "CANCELLED", error: null } })]);
  assert.equal(state.health(state.projects[0]), "cancelled");
  assert.equal(state.needsAttention(state.projects[0]), true, "it has no backup at all");
  assert.deepEqual(keys(state.groups), ["never"], "…and it lands in the group that has no backup yet");
});
test("the summary counts what the page says about itself", () => {
  setup([
    backedUp("a", 1, 2_000),
    backedUp("b", 10, 3_000),
    backedUp("c", 60, 4_000),
    project("d"),
  ]);
  const summary = state.summary;
  assert.equal(summary.projects, 4);
  assert.equal(summary.ok, 2, "fresh and due count as up to date");
  assert.equal(summary.stale, 1);
  assert.equal(summary.never, 1);
  assert.equal(summary.attention, 2);
  assert.equal(summary.missing, 0);
  assert.equal(summary.backupBytes, 9_000, "every kept zip");
  assert.equal(summary.knownSizes, 3);
  assert.equal(summary.newest, now - DAY);
  assert.equal(summary.oldest, now - 60 * DAY);
});
test("the groups come in the order the user should read them", () => {
  setup(
    [
      backedUp("current", 1),
      backedUp("old", 40),
      project("waiting"),
      project("gone"),
      project("broken", { lastResult: { at: now - 60_000, ok: false, cancelled: false, code: "NO_FILES", error: "nothing to zip" } }),
    ],
    ["gone"],
  );
  assert.deepEqual(keys(state.groups), ["attention", "never", "stale", "ok", "missing"]);
  assert.deepEqual(state.groups.map((group) => group.projects.length), [1, 1, 1, 1, 1]);
  assert.equal(state.groups[0].projects[0].id, "broken");
  assert.equal(state.groups[4].projects[0].id, "gone");
});
test("a search filters inside the groups, not across them", () => {
  setup([backedUp("alpha", 1), backedUp("beta", 40), project("gamma")]);
  assert.equal(state.filtered.length, 3);
  state.query = "et";
  assert.deepEqual(state.filtered.map((one) => one.id), ["beta"]);
  assert.deepEqual(keys(state.groups), ["stale"], "an empty group is left out");
  state.query = "";
  state.setFilter("never");
  assert.deepEqual(state.groups.map((group) => group.projects[0].id), ["gamma"]);
  state.setFilter("all");
  assert.deepEqual(keys(state.groups), ["never", "stale", "ok"]);
});
const answer = (projectId, state, checkedAt, extra = {}) => ({
  projectId, state, backupId: null, added: 0, modified: 0, deleted: 0, unreadable: 0, files: [], checkedAt, message: null, ...extra,
});
const deferred = () => {
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
};
test("reinstalled projects stay unknown until their surviving backup folder is checked", () => {
  const reinstalled = new state.constructor();
  reinstalled.page = {
    ...state.page,
    settings: { ...state.page.settings, projects: [project("recovered-from-cloud-mirror")] },
    missingSources: [],
  };
  assert.equal(reinstalled.health(reinstalled.projects[0]), "unknown", "a missing local history record is not proof that the cloud has no backups");
  assert.equal(reinstalled.summary.never, 0);
});
test("failed discovery after reinstall does not claim that projects were never backed up", () => {
  const reinstalled = new state.constructor();
  reinstalled.page = {
    ...state.page,
    settings: { ...state.page.settings, projects: [project("offline"), project("damaged"), project("empty")] },
    missingSources: [],
  };
  reinstalled.applyChanges([
    answer("offline", "unreachable", now, { message: "Google Drive is not running" }),
    answer("damaged", "error", now, { message: "The newest archive cannot be read" }),
    answer("empty", "noBackup", now),
  ], false);
  assert.deepEqual(reinstalled.projects.map((one) => reinstalled.health(one)), ["unknown", "unknown", "never"]);
  assert.equal(reinstalled.summary.never, 1, "only a completed empty-history check establishes Never");
  assert.deepEqual(reinstalled.changedIds, ["empty"], "unknown projects are never automatically selected for backup");
});
test("a surviving archive recognized by detection cannot coexist with Never backed up", () => {
  const reinstalled = new state.constructor();
  reinstalled.page = {
    ...state.page,
    settings: { ...state.page.settings, projects: [project("same"), project("edited")] },
    missingSources: [],
  };
  reinstalled.applyChanges([
    answer("same", "upToDate", now, { backupId: "2026-10 Οκτώβριος/Same_D23_V12.zip" }),
    answer("edited", "changed", now, { backupId: "2026-10 Οκτώβριος/Edited_D23_V5.zip", modified: 1 }),
  ], false);
  assert.deepEqual(reinstalled.projects.map((one) => reinstalled.health(one)), ["backedUp", "backedUp"]);
  assert.equal(reinstalled.summary.never, 0);
  assert.deepEqual(reinstalled.changedIds, ["edited"], "existing content is compared, not marked clean merely because its local cache was lost");
});
test("a failed backup list after reinstall remains unknown until a successful retry", async () => {
  const original = api.list;
  const reinstalled = new state.constructor();
  api.list = async () => { throw new Error("Google Drive is unavailable"); };
  try {
    await reinstalled.loadBackups("offline");
    assert.equal(reinstalled.backupErrors?.offline, "Google Drive is unavailable", "a failed listing needs a persistent state distinct from an empty history");
    assert.equal(reinstalled.backups.offline, undefined, "failed discovery must not cache an empty list");
    api.list = async () => [];
    await reinstalled.loadBackups("offline");
    assert.equal(reinstalled.backupErrors.offline, undefined);
    assert.deepEqual(reinstalled.backups.offline, [], "only a successful retry can establish an empty history");
  } finally {
    api.list = original;
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});
test("a check started before a backup never replaces the answer after it", async () => {
  const original = api.changes;
  const pending = [];
  api.changes = () => {
    const call = deferred();
    pending.push(call);
    return call.promise;
  };
  try {
    state.changes = {};
    const stale = state.checkChanges(["A"]);
    // The backup of A ended: its check is always asked for, even while the older one still runs.
    const fresh = state.checkChanges(["A"], true);
    assert.equal(pending.length, 2, "the check after the backup is not dropped");
    pending[1].resolve([answer("A", "upToDate", 2_000)]);
    await fresh;
    pending[0].resolve([answer("A", "changed", 1_000, { modified: 1 })]);
    await stale;
    assert.equal(state.changes.A.state, "upToDate");
    assert.deepEqual([...state.checking], [], "nothing is shown as being checked any more");
  } finally {
    api.changes = original;
  }
});
test("a backups folder out of reach or a failed check is not a change", () => {
  state.page = { ...state.page, settings: { ...state.page.settings, projects: ["A", "B", "C", "D", "E"].map((id) => project(id)) } };
  state.changes = {};
  state.applyChanges([
    answer("A", "unreachable", 1, { message: "Is Google Drive running?" }),
    answer("B", "error", 1, { message: "not a readable zip" }),
    answer("C", "changed", 1, { modified: 2 }),
    answer("D", "noBackup", 1, { added: 4 }),
    answer("E", "upToDate", 1),
  ]);
  assert.deepEqual(state.changedIds, ["C", "D"], "Back up changed takes only what changed or has no backup");
  assert.equal(state.changedCount, 1);
  assert.equal(badges.of("project-backups"), 1, "the sidebar shows the changed projects");
});
test("more changed projects while another page is open are told once", () => {
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  state.page = { ...state.page, settings: { ...state.page.settings, projects: ["A", "B"].map((id) => project(id)) } };
  state.changes = {};
  state.applyChanges([answer("A", "upToDate", 10), answer("B", "upToDate", 10)]);
  nav.current = "install-apps";
  state.applyChanges([answer("A", "changed", 20, { modified: 1 })]);
  assert.equal(toast.visible.length, 1);
  assert.match(toast.visible[0].title, /1 project has changes not backed up yet/);
  // The same count again says nothing new.
  state.applyChanges([answer("A", "changed", 30, { modified: 2 })]);
  assert.equal(toast.visible[0].count, 1);
  assert.equal(badges.of("project-backups"), 1);
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
});
test("the three-day check reads every current project and reminds about unchanged pending work without backing up", async () => {
  const original = { getState: api.getState, changes: api.changes, backup: api.backup };
  const calls = [];
  setup([project("A"), project("B")]);
  state.changes = {};
  state.lastChangeCheck = null;
  state.operation = null;
  state.busy = null;
  state.checking = [];
  nav.current = "project-backups";
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  api.getState = async () => state.page;
  api.changes = async (ids, fresh) => {
    calls.push([ids, fresh]);
    return [answer("A", "changed", now, { modified: 1 }), answer("B", "upToDate", now)];
  };
  api.backup = async () => { throw new Error("the reminder must never create a backup"); };
  try {
    await state.checkScheduledChanges(now);
    assert.deepEqual(calls, [[["A", "B"], true]]);
    assert.equal(state.lastChangeCheck, now);
    assert.match(toast.visible[0].title, /3-day check: 1 project needs a backup/);
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
    await state.checkScheduledChanges(now + 3 * DAY - 1);
    assert.equal(calls.length, 1, "not due until the full three days have passed");
    await state.checkScheduledChanges(now + 3 * DAY);
    assert.equal(calls.length, 2);
    assert.equal(toast.visible.length, 1, "pending work is reminded about even with the same changed count");
  } finally {
    Object.assign(api, original);
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});
test("a three-day check skips a busy app, does not overlap and retries a failed native request", async () => {
  const original = { getState: api.getState, changes: api.changes };
  setup([project("A")]);
  state.lastChangeCheck = null;
  state.checking = [];
  state.operation = null;
  const pending = deferred();
  let calls = 0;
  api.getState = async () => state.page;
  api.changes = async () => { calls++; return pending.promise; };
  try {
    state.busy = "save";
    await state.checkScheduledChanges(now);
    assert.equal(calls, 0);
    state.busy = null;
    const first = state.checkScheduledChanges(now);
    await Promise.resolve();
    await state.checkScheduledChanges(now);
    assert.equal(calls, 1);
    pending.resolve([answer("A", "upToDate", now)]);
    await first;
    state.lastChangeCheck = null;
    api.changes = async () => { throw new Error("unavailable"); };
    await state.checkScheduledChanges(now);
    assert.equal(state.lastChangeCheck, null, "an unsuccessful request cannot postpone the next check for three days");
    api.changes = async () => [answer("A", "upToDate", now)];
    await state.checkScheduledChanges(now);
    assert.equal(state.lastChangeCheck, now);
    assert.deepEqual([...state.checking], []);
  } finally {
    Object.assign(api, original);
    state.busy = null;
  }
});
test("the three-day deadline survives restarting, and invalid or future dates recover", async () => {
  const original = { getState: api.getState, changes: api.changes };
  setup([project("A")]);
  state.lastChangeCheck = null;
  api.getState = async () => state.page;
  let calls = 0;
  api.changes = async () => { calls++; return [answer("A", "upToDate", now)]; };
  try {
    await state.checkScheduledChanges(now);
    const restarted = new state.constructor();
    assert.equal(restarted.lastChangeCheck, now);
    await restarted.checkScheduledChanges(now + DAY);
    assert.equal(calls, 1, "starting MYLE again does not start a new three-day interval");
    await restarted.checkScheduledChanges(now + 3 * DAY);
    assert.equal(calls, 2, "an overdue check runs on the next app start");
    restarted.lastChangeCheck = now + 365 * DAY;
    await restarted.checkScheduledChanges(now + 4 * DAY);
    assert.equal(calls, 3, "a backward clock change cannot postpone checks for a year");
    storage.set("myle.projectBackups.lastChangeCheck", '"invalid"');
    assert.equal(new state.constructor().lastChangeCheck, null);
  } finally {
    Object.assign(api, original);
    state.lastChangeCheck = null;
  }
});
test("the three-day reminder excludes unknown states, includes missing backups, and preserves a later check", async () => {
  const original = { getState: api.getState, changes: api.changes };
  setup([project("A"), project("B"), project("C")]);
  state.lastChangeCheck = null;
  state.changes = {};
  state.checking = [];
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  api.getState = async () => state.page;
  const pending = deferred();
  api.changes = async () => pending.promise;
  try {
    const checking = state.checkScheduledChanges(now);
    await Promise.resolve();
    state.checking.push("A");
    state.applyChanges([answer("A", "upToDate", now + 1)]);
    pending.resolve([
      answer("A", "changed", now, { modified: 1 }),
      answer("B", "unreachable", now),
      answer("C", "noBackup", now),
    ]);
    await checking;
    assert.equal(state.changes.A.state, "upToDate");
    assert.match(toast.visible[0].title, /3-day check: 1 project needs a backup/);
    assert.match(toast.visible[1].title, /1 project could not be fully checked/);
    assert.deepEqual([...state.checking], ["A"], "another overlapping check keeps its own progress entry");
  } finally {
    Object.assign(api, original);
    state.checking = [];
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});
test("the three-day check waits for the shared backup destination and keeps the backup history visible", async () => {
  setup([backedUp("A", 10), backedUp("B", 11)]);
  const checker = new state.constructor();
  checker.clock = now;
  const original = { getState: api.getState, changes: api.changes };
  const title = "Google Drive is unavailable for Project Backups.";
  const issue = "Could not reach G:\\My Drive\\Projects Backup.";
  const page = state.page;
  let destinationError = issue;
  let calls = 0;
  checker.lastChangeCheck = now - 3 * DAY;
  const startup = deferred();
  api.getState = async (waitForDrive) => {
    assert.equal(waitForDrive, true);
    await startup.promise;
    return { ...page, destinationError };
  };
  api.changes = async () => {
    calls++;
    return [answer("A", "upToDate", now), answer("B", "upToDate", now)];
  };
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  try {
    const checking = checker.checkScheduledChanges(now);
    await Promise.resolve();
    assert.equal(toast.visible.length, 0, "the reminder waits for Google Drive to mount");
    startup.resolve();
    await checking;
    assert.equal(calls, 0, "the archived files cannot be compared while the shared destination is offline");
    assert.equal(checker.lastChangeCheck, now - 3 * DAY, "an offline destination does not complete the scheduled check");
    assert.equal(checker.destinationError, issue);
    assert.equal(checker.summary.ok, 0);
    assert.equal(checker.health(checker.projects[0]), "unknown");
    assert.ok(checker.projects[0].lastBackup);
    assert.deepEqual(toast.visible.map(({ title }) => title), [title]);
    toast.dismiss(toast.visible[0].id);

    await checker.checkScheduledChanges(now + 60_000);
    assert.equal(toast.visible.length, 0, "the same outage does not repeat the reminder");
    destinationError = null;
    await checker.checkScheduledChanges(now + 120_000);
    assert.equal(calls, 1, "the comparison runs when the destination returns");
    assert.equal(checker.lastChangeCheck, now + 120_000);
    assert.equal(checker.destinationError, null);
    assert.equal(checker.summary.ok, 2);
  } finally {
    Object.assign(api, original);
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});

test("the page refreshes its destination once Google Drive finishes starting", async () => {
  const checker = new state.constructor();
  const original = api.getState;
  const page = state.page;
  const startup = deferred();
  const requests = [];
  api.getState = async (waitForDrive) => {
    requests.push(waitForDrive === true);
    return waitForDrive ? startup.promise : { ...page, driveStarting: true, destinationError: "Drive is mounting." };
  };
  try {
    const refreshing = checker.init();
    await Promise.resolve();
    assert.equal(checker.loading, false);
    assert.equal(checker.page.driveStarting, true);
    assert.deepEqual(requests, [false, true]);

    startup.resolve({ ...page, driveStarting: false, destinationError: null });
    await refreshing;
    assert.equal(checker.page.driveStarting, false);
    assert.equal(checker.destinationError, null);
  } finally {
    api.getState = original;
  }
});

test("a destination that disconnects during comparison defers the deadline", async () => {
  setup([backedUp("A", 1)]);
  const checker = new state.constructor();
  const original = { getState: api.getState, changes: api.changes };
  checker.lastChangeCheck = null;
  api.getState = async () => state.page;
  api.changes = async () => [answer("A", "destinationUnavailable", now, { message: "The backup drive disconnected." })];
  try {
    await checker.checkScheduledChanges(now);
    assert.equal(checker.lastChangeCheck, null);
    assert.equal(checker.destinationError, "The backup drive disconnected.");
    assert.equal(checker.health(checker.projects[0]), "unknown");
    assert.ok(toast.visible.every(({ title }) => !title.includes("could not be fully checked")));
  } finally {
    Object.assign(api, original);
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});
test("the three-day scheduler retries even when native watcher startup fails", async () => {
  const originalInterval = globalThis.setInterval;
  const freshState = new state.constructor();
  let tick;
  let checks = 0;
  globalThis.setInterval = (callback, milliseconds) => {
    assert.equal(milliseconds, 60_000);
    tick = callback;
    return 123;
  };
  freshState.checkScheduledChanges = async () => { checks++; };
  try {
    // No native event bridge in Node: listen() fails just as an unavailable event bridge can at startup; scheduled checks must still be armed.
    await freshState.startDetection();
    assert.equal(checks, 1, "an overdue check is attempted at startup");
    assert.equal(typeof tick, "function", "a startup failure does not lose all future attempts");
    tick();
    assert.equal(checks, 2);
  } finally {
    globalThis.setInterval = originalInterval;
  }
});
test("backing up the changes asks for an increment, Back up all does not", async () => {
  const original = { backup: api.backup, getState: api.getState, changes: api.changes };
  const asked = [];
  api.backup = async (ids, _onEvent, incremental) => {
    asked.push([ids, incremental]);
    return { results: [], cancelled: false, settings: state.page.settings };
  };
  api.getState = async () => state.page;
  api.changes = async () => [];
  try {
    state.page = { ...state.page, settings: { ...state.page.settings, provider: "googleDrive", projects: [project("A")] } };
    await state.backup(["A"], true);
    await state.backup(["A"]);
    assert.deepEqual(asked, [[["A"], true], [["A"], false]]);
  } finally {
    Object.assign(api, original);
  }
});
test("a restore names what it was put together from", async () => {
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  const original = { restore: api.restore, pickFolder: api.pickFolder };
  api.pickFolder = async () => "D:\\Restored";
  api.restore = async (projectId, folder) => ({ folder, files: 12, bytes: 4096, from: ["A_D5_V12", "increment-V12-1", "increment-V12-2"] });
  try {
    await state.restore(project("A"));
    assert.match(toast.visible[0].title, /A: 12 files restored and checked from A_D5_V12 and 2 increments\./);
  } finally {
    Object.assign(api, original);
    while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  }
});

test("an older page refresh cannot restore settings after a newer refresh", async () => {
  const original = api.getState;
  const fresh = new state.constructor();
  const first = deferred();
  api.getState = () => first.promise;
  try {
    const older = fresh.refresh();
    api.getState = async () => ({ ...fresh.page, settings: { ...fresh.page.settings, projects: [project("new")] } });
    await fresh.refresh();
    first.resolve({ ...fresh.page, settings: { ...fresh.page.settings, projects: [project("old")] } });
    await older;
    assert.deepEqual(fresh.projects.map(project => project.id), ["new"]);
  } finally { api.getState = original; }
});

test("a page reply captured before saving exclusions cannot revert the saved choice", async () => {
  const original = { getState: api.getState, setExclusions: api.setExclusions };
  const fresh = new state.constructor(); const pending = deferred();
  const oldPage = JSON.parse(JSON.stringify(fresh.page));
  api.getState = () => pending.promise;
  api.setExclusions = async () => ({ ...fresh.page.settings, exclusions: ["new-choice"] });
  try {
    const reading = fresh.refresh();
    await fresh.setExclusions(["new-choice"], true, false);
    pending.resolve(oldPage); await reading;
    assert.deepEqual([...fresh.page.settings.exclusions], ["new-choice"]);
  } finally { Object.assign(api, original); }
});

test("a superseded backup listing cannot clear a newer listing's progress", async () => {
  const original = api.list;
  const fresh = new state.constructor();
  const first = deferred(), second = deferred();
  api.list = () => first.promise;
  try {
    const older = fresh.loadBackups("A");
    api.list = () => second.promise;
    const newer = fresh.loadBackups("A");
    first.resolve([]); await older;
    assert.equal(fresh.backupsLoading, "A");
    second.resolve([]); await newer;
    assert.equal(fresh.backupsLoading, null);
  } finally { second.resolve([]); api.list = original; }
});

test("an older backup listing cannot overwrite a refreshed history", async () => {
  const original = api.list;
  const fresh = new state.constructor(); const pending = deferred();
  api.list = () => pending.promise;
  try {
    const older = fresh.loadBackups("A");
    api.list = async () => [{ id: "current", name: "current", monthFolder: "10-2026", year: 2026, month: 10, version: 1, day: 29, kind: "zip", size: 100, modified: now, broken: false }];
    await fresh.loadBackups("A");
    pending.resolve([]); await older;
    assert.equal(fresh.backups.A[0]?.id, "current");
  } finally { api.list = original; }
});

test("an obsolete listing failure cannot make a successful history unknown", async () => {
  const original = api.list;
  const fresh = new state.constructor(); const pending = deferred();
  api.list = () => pending.promise;
  try {
    const older = fresh.loadBackups("A");
    api.list = async () => [];
    await fresh.loadBackups("A");
    pending.reject(new Error("old failed listing")); await older;
    assert.equal(fresh.backupErrors.A, undefined);
  } finally { api.list = original; }
});
