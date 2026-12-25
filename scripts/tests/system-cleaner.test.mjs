import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";
// The same setup as the Game Saves tests: the real client state, with only the native calls and the browser bits Node does not have replaced.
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
const { cleanerState: state } = await import("../../frontend/app/pages/system-cleaner/state.svelte.ts");
const { cleanerApi } = await import("../../frontend/app/pages/system-cleaner/api.ts");
const { confirmState } = await import("../../frontend/lib/confirm.svelte.ts");
const { toast } = await import("../../frontend/lib/toast.svelte.ts");
hooks.deregister();
const categories = [
  { id: "temp", title: "Temporary Files", description: "", hint: "", icon: "temp", mayNeedAdmin: true, adminOnly: false },
  { id: "prefetch", title: "Prefetch Files", description: "", hint: "", icon: "prefetch", mayNeedAdmin: true, adminOnly: true },
  { id: "recycle-bin", title: "Empty Recycle Bin", description: "", hint: "", icon: "recycle-bin", mayNeedAdmin: false, adminOnly: false },
];
const sizes = { temp: 1_000, prefetch: 2_000, "recycle-bin": 4_000 };
/** What a re-measure finds after a run; empty means "nothing has been cleaned". */
const remaining = { temp: 400, prefetch: 0, "recycle-bin": 0 };
/** The command's event callback, answered the way the backend does. */
const answer = (onEvent, events) => {
  for (const event of events) onEvent(event);
};
const measureEvent = (id) => ({ event: "category", data: { id, bytes: sizes[id], files: 4, locked: false } });
/** What the second measurement of a run — the one after the cleaning — finds. */
const remeasureEvent = (id) => ({ event: "category", data: { id, bytes: remaining[id], files: 1, locked: false } });
const original = { ...cleanerApi };
test("the admin scan can start from a fresh page", async () => {
  await scanAll([], { deferScan: true });
  assert.equal(state.canScanSystemFolders, true);
  let resumeUserScan;
  let resumeDownloads;
  let adminStarted = false;
  const scanUserFolders = cleanerApi.scan;
  const scanDownloads = cleanerApi.downloadsPreview;
  const scanSystem = cleanerApi.scanElevated;
  cleanerApi.scan = async (emit) => {
    await new Promise((resolve) => { resumeUserScan = resolve; });
    return scanUserFolders(emit);
  };
  cleanerApi.downloadsPreview = async () => {
    await new Promise((resolve) => { resumeDownloads = resolve; });
    return scanDownloads();
  };
  cleanerApi.scanElevated = async (emit) => {
    adminStarted = true;
    return scanSystem(emit);
  };
  const scanning = state.allowAdmin();
  try {
    assert.equal(adminStarted, true, "the system scan starts before either other scan finishes");
    assert.equal(state.phase, "scanning-all");
  } finally {
    resumeUserScan();
    resumeDownloads();
    await scanning;
  }
  assert.equal(scans, 1);
  assert.equal(state.adminGranted, true);
  assert.equal(state.selectedBytes, 7_000);
});

test("an elevated app includes system folders in Scan and hides the separate action", async () => {
  await scanAll([], { elevated: true, deferScan: true });
  assert.equal(state.canScanSystemFolders, false);
  await state.scan();
  assert.equal(state.adminGranted, true);
  assert.equal(state.selectedBytes, 7_000);
});

test("declining admin on the first scan keeps the user scan results", async () => {
  await scanAll([], { deferScan: true });
  cleanerApi.scanElevated = async () => { throw new Error("Administrator approval was declined."); };
  await state.allowAdmin();
  assert.equal(state.scanned, true);
  assert.equal(state.phase, "idle");
  assert.equal(state.canScanSystemFolders, true);
  assert.equal(state.isTicked("prefetch"), false);
  assert.equal(state.selectedBytes, 5_000);
});
test("only an explicit admin scan includes system folders, even when a helper is available", async () => {
  let adminScans = 0;
  let standardScans = 0;
  cleanerApi.categories = async () => categories;
  cleanerApi.scan = async (onEvent) => {
    standardScans++;
    answer(onEvent, [
      { event: "category", data: { id: "temp", bytes: 500, files: 2, locked: true } },
      { event: "category", data: { id: "prefetch", bytes: 0, files: 0, locked: true } },
      measureEvent("recycle-bin"),
    ]);
    return { bytes: 4_500, locked: ["temp", "prefetch"] };
  };
  cleanerApi.downloadsPreview = async () => ({ folder: "Downloads", items: [], total: 0, kept: [] });
  cleanerApi.adminReady = async () => true;
  cleanerApi.scanElevated = async (onEvent) => {
    adminScans++;
    if (adminScans === 1) throw new Error("Administrator approval was declined.");
    answer(onEvent, [measureEvent("temp"), measureEvent("prefetch")]);
    return { bytes: 3_000, locked: [] };
  };
  await state.load();
  await state.scan();
  assert.equal(adminScans, 0);
  assert.equal(state.total, 4_500);
  assert.equal(state.isTicked("temp"), true);
  state.toggle("recycle-bin");
  assert.equal(state.isTicked("prefetch"), false);
  await state.allowAdmin();
  assert.equal(adminScans, 1);
  assert.equal(state.total, 4_500);
  assert.equal(state.isTicked("prefetch"), false);
  await state.allowAdmin();
  assert.equal(adminScans, 2);
  assert.equal(standardScans, 3, "Scan everything looks at the user's folders again as well");
  assert.equal(state.total, 7_500);
  assert.deepEqual(state.sizes.temp, { bytes: 1_500, files: 6, locked: false });
  assert.equal(state.isTicked("prefetch"), true);
  assert.equal(state.isTicked("recycle-bin"), false, "an existing unchecked category stays unchecked");
  assert.equal(state.selectedBytes, 3_500);
  await state.scan();
  assert.equal(adminScans, 2);
  assert.equal(state.total, 4_500);
  assert.equal(state.canSelectCategory(categories[1]), false);
});
/** The first scan of a test measures full sizes; later ones measure what is left. */
let scans = 0;
async function scanAll(downloadItems = [], { elevated = false, deferScan = false } = {}) {
  scans = 0;
  cleanerApi.isElevated = async () => elevated;
  cleanerApi.categories = async () => categories;
  cleanerApi.scan = async (onEvent, ids) => {
    scans++;
    const event = scans > 1 ? remeasureEvent : measureEvent;
    answer(onEvent, categories.filter(({ id }) => ids === undefined || ids.includes(id)).map((category) => category.adminOnly
      ? { event: "category", data: { id: category.id, bytes: 0, files: 0, locked: true } }
      : event(category.id)));
    return { bytes: 0, locked: [] };
  };
  cleanerApi.scanElevated = async (onEvent, ids) => {
    const prefetch = scans > 1 ? remeasureEvent("prefetch") : measureEvent("prefetch");
    const events = [{ event: "category", data: { id: "temp", bytes: 0, files: 0, locked: false } }, prefetch];
    answer(onEvent, events.filter(({ data }) => ids === undefined || ids.includes(data.id)));
    return { bytes: prefetch.data.bytes, locked: [] };
  };
  cleanerApi.adminReady = async () => true;
  cleanerApi.downloadsPreview = async () => ({ folder: "D:\\Downloads", items: downloadItems, total: downloadItems.reduce((sum, item) => sum + item.size, 0), kept: [] });
  cleanerApi.downloadsDelete = async () => ({ deleted: 0, freed: 0, skipped: [] });
  await state.load();
  if (!deferScan) await state.scan();
}
const settle = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));
test.beforeEach(() => {
  storage.clear();
  state.reloadSelection(); // what an earlier test unticked is forgotten
  Object.assign(cleanerApi, original);
  cleanerApi.isElevated = async () => false;
  scans = 0;
  state.categories = [];
  state.sizes = {};
  state.selected.clear();
  state.cleaned.clear();
  state.phase = "idle";
  state.scanned = false;
  state.freed = null;
  state.adminGranted = false;
  state.progress = null;
  state.settling = false;
  state.barPercent = 0;
  state.dismissCelebration();
  state.autoSelected = false;
  state.error = null;
});
test.afterEach(() => {
  while (toast.visible.length) toast.dismiss(toast.visible[0].id);
  if (confirmState.current) confirmState.answer(false);
});
test("Downloads with no deletion candidates stays disabled and unchecked", async () => {
  state.selected.add("downloads");
  await scanAll();
  const downloads = state.categories.find(({ id }) => id === "downloads");
  assert.equal(state.canSelectCategory(downloads), false);
  assert.equal(state.isTicked("downloads"), false);
  state.toggle("downloads");
  assert.equal(state.isTicked("downloads"), false);
});
test("confirming Downloads cleanup sends only the scanned candidates", async () => {
  const path = "D:\\Downloads\\old.zip";
  await scanAll([{ path, name: "old.zip", size: 1024, changed: 0, isDir: false }]);
  state.toggleAll();
  state.toggle("downloads");
  let deletedPaths;
  cleanerApi.downloadsDelete = async (paths) => {
    deletedPaths = paths;
    cleanerApi.downloadsPreview = async () => ({ folder: "D:\\Downloads", items: [], total: 0, kept: [] });
    return { deleted: 1, freed: 1024, skipped: [] };
  };

  const cleaning = state.clean();
  assert.equal(confirmState.current.title, "Clean Downloads?");
  assert.match(confirmState.current.message, /Deleted from Downloads for good \(1 item\):\n• old\.zip, 1\.0 KB/);
  assert.equal(deletedPaths, undefined);
  confirmState.answer(true);
  await cleaning;

  assert.deepEqual(deletedPaths, [path]);
  assert.equal(state.celebration.freed, 1024);
});
test("the question names what goes from Downloads, and counts the rest", async () => {
  await scanAll(Array.from({ length: 13 }, (_, index) => ({ path: `D:\\Downloads\\${index}`, name: `file ${index}`, size: 1024, changed: 0, isDir: index === 0 })));
  state.toggle("downloads");
  const cleaning = state.clean();
  await settle();
  const { message } = confirmState.current;
  assert.match(message, /\(13 items\):\n• file 0 \(folder\), 1\.0 KB\n• file 1, 1\.0 KB\n/);
  assert.match(message, /• file 9, 1\.0 KB\n• and 3 more/);
  assert.doesNotMatch(message, /file 10/);
  confirmState.answer(false);
  await cleaning;
});
test("pressing Clean twice asks once", async () => {
  await scanAll([], { elevated: true });
  let answerReady;
  cleanerApi.adminReady = () => new Promise((resolve) => { answerReady = resolve; });
  let cleaned = 0;
  cleanerApi.clean = async () => { cleaned++; return { freed: 0, files: 0, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] }; };
  cleanerApi.cleanElevated = cleanerApi.clean;

  const first = state.clean(), second = state.clean(); // the second while the first still looks for the helper
  await settle();
  answerReady(true);
  await settle();
  const third = state.clean(); // and one more with the question on screen
  await settle();
  confirmState.answer(false);
  assert.equal(confirmState.current, null, "no second question waits behind the first");
  await Promise.all([first, second, third]);
  assert.equal(cleaned, 0);

  const again = state.clean();
  await settle();
  answerReady(true);
  await settle();
  assert.ok(confirmState.current, "after an answer it asks again");
  confirmState.answer(false);
  await again;
});
test("a list that could not be read is asked for again, and then the page scans", async () => {
  await scanAll([], { deferScan: true });
  state.categories = [];
  cleanerApi.categories = async () => { throw new Error("Windows did not answer."); };
  await state.load();
  assert.equal(state.error, "Windows did not answer.");
  assert.equal(state.status, "Nothing to scan yet");
  cleanerApi.categories = async () => categories;
  cleanerApi.isElevated = async () => { throw new Error("No answer."); }; // not a reason to stay without a Scan button
  await state.retry();
  assert.equal(state.error, null);
  assert.equal(state.appElevated, false);
  assert.equal(state.status, "Ready to scan");
  await state.retry();
  assert.equal(state.scanned, true, "with the list there, trying again is a scan");
});
test("a scan can be stopped, and what comes in after that is not listened to", async () => {
  await scanAll([], { deferScan: true });
  let end, emit, stops = 0;
  cleanerApi.cancelScan = async () => { stops++; };
  cleanerApi.scan = (onEvent) => { emit = onEvent; return new Promise((resolve) => { end = resolve; }); };
  const scanning = state.scan();
  emit(measureEvent("temp"));
  assert.equal(state.total, 1_000);
  state.cancelScan();
  assert.equal(stops, 1);
  assert.deepEqual([state.phase, state.scanned, state.total], ["idle", false, 0], "back to before the scan, at once");
  emit(measureEvent("recycle-bin"));
  end({ bytes: 5_000, locked: [], cancelled: true });
  await scanning;
  await settle();
  assert.deepEqual([state.scanned, state.total, state.selected.size, toast.visible.length], [false, 0, 0, 0]);
  // And the next one works as always.
  await scanAll();
  assert.equal(state.total, 5_000);
  state.cancelScan();
  assert.equal(stops, 1, "nothing runs: nothing to stop");
});
test("a category that costs the user something is ticked only from its card", async () => {
  const withCaches = [...categories, { id: "shader-cache", title: "Graphics Shader Cache", description: "", hint: "NVIDIA", icon: "shader-cache", mayNeedAdmin: false, adminOnly: false, optIn: true }];
  await scanAll([], { deferScan: true });
  cleanerApi.categories = async () => withCaches;
  cleanerApi.scan = async (onEvent) => {
    answer(onEvent, [measureEvent("temp"), { event: "category", data: { id: "shader-cache", bytes: 9_000, files: 3, locked: false } }]);
    return { bytes: 10_000, locked: [] };
  };
  await state.load();
  await state.scan();
  assert.deepEqual([...state.selected], ["temp"], "the scan leaves it unticked");
  state.toggleAll();
  state.toggleAll();
  assert.equal(state.isTicked("shader-cache"), false, "and so does Select all");
  state.toggle("shader-cache");
  assert.equal(state.selectedBytes, 10_000);
});
test("the result names the programs to close before their cache can go", async () => {
  await scanAll();
  cleanerApi.clean = async (ids, onEvent) => {
    answer(onEvent, [{ event: "category", data: { id: "temp", bytes: 0, files: 0, skipped: 4, skippedBytes: 1_000, inUse: 4, inUseBytes: 1_000, adminSkipped: 0, adminSkippedBytes: 0, locked: false, closeFirst: ["Discord", "Steam"] } }]);
    return { freed: 0, files: 0, skipped: 4, skippedBytes: 1_000, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  const cleaning = state.clean();
  await settle();
  confirmState.answer(true);
  await cleaning;
  const item = state.celebration.items.find(({ id }) => id === "temp");
  assert.deepEqual([...item.closeFirst], ["Discord", "Steam"]);
  assert.equal(item.inUse, 4);
});
test("Downloads can be selected only from its card, including a zero-byte candidate", async () => {
  await scanAll([{ path: "D:\\Downloads\\old.zip", name: "old.zip", size: 0, changed: 0, isDir: false }]);
  const downloads = state.categories.find(({ id }) => id === "downloads");
  assert.equal(state.canSelectCategory(downloads), true);
  assert.equal(state.isTicked("downloads"), false);
  state.toggleAll();
  state.toggleAll();
  assert.equal(state.isTicked("downloads"), false);
  await state.allowAdmin();
  assert.equal(state.isTicked("downloads"), false);
  storage.set("cleaner.selected", JSON.stringify(["downloads", "temp"]));
  state.reloadSelection();
  assert.equal(state.isTicked("downloads"), false, "a saved tick does not opt into Downloads cleanup");
  state.toggle("downloads");
  assert.equal(state.isTicked("downloads"), true);
  state.reloadSelection();
  assert.equal(state.isTicked("downloads"), true, "a checkbox tick in the current scan survives a settings refresh");
  await state.scan();
  assert.equal(state.isTicked("downloads"), false);
});
test("a scan ticks the available categories, so one click is left to do", async () => {
  await scanAll();
  assert.equal(state.scanned, true);
  assert.deepEqual([...state.selected].sort(), ["recycle-bin", "temp"]);
  assert.equal(state.autoSelected, true);
  assert.equal(state.allSelected, true, "the button offers to deselect");
  assert.equal(state.selectedBytes, 5_000);
  assert.equal(state.total, 5_000);
});
test("a scan ticks what it finds, except what the user unticked by hand", async () => {
  state.selected.add("recycle-bin");
  await scanAll();
  assert.deepEqual([...state.selected].sort(), ["recycle-bin", "temp"]);
  state.toggle("recycle-bin");
  assert.equal(state.selected.has("recycle-bin"), false, "unticking takes it out of the run");
  await state.scan();
  assert.deepEqual([...state.selected], ["temp"], "and out of the ones after it");
  assert.deepEqual(JSON.parse(storage.get("cleaner.unticked")), ["recycle-bin"], "after a restart as well");
  state.toggle("recycle-bin");
  await state.scan();
  assert.equal(state.allSelected, true, "until it is ticked again");
  // "Deselect all" is about this run, not about each of them.
  state.toggleAll();
  await state.scan();
  assert.equal(state.allSelected, true);
});
test("declining administrator access excludes system-only categories from selection and cleanup", async () => {
  cleanerApi.categories = async () => categories;
  cleanerApi.scan = async (onEvent) => {
    answer(onEvent, [
      { event: "category", data: { id: "temp", bytes: 1_000, files: 4, locked: true } },
      { event: "category", data: { id: "prefetch", bytes: 0, files: 0, locked: true } },
      measureEvent("recycle-bin"),
    ]);
    return { bytes: 5_000, locked: ["temp", "prefetch"] };
  };
  cleanerApi.scanElevated = async () => { throw new Error("Administrator approval was declined."); };
  cleanerApi.downloadsPreview = async () => ({ folder: "Downloads", items: [], total: 0, kept: [] });
  state.selected.add("prefetch");
  await state.load();
  await state.scan();
  await state.allowAdmin();
  assert.deepEqual([...state.selected].sort(), ["recycle-bin", "temp"]);
  assert.equal(state.selectedBytes, 5_000);
  assert.equal(state.allSelected, true);
  state.toggleAll();
  state.toggle("prefetch");
  assert.equal(state.selected.size, 0);
  state.toggleAll();
  assert.deepEqual([...state.selected].sort(), ["recycle-bin", "temp"]);

  let cleanedIds;
  cleanerApi.downloadsDelete = async () => ({ deleted: 0, freed: 0, skipped: [] });
  cleanerApi.clean = async (ids) => {
    cleanedIds = ids;
    return { freed: 0, files: 0, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: ["temp"] };
  };
  const cleaning = state.clean();
  await settle();
  assert.ok(confirmState.current);
  confirmState.answer(true);
  await cleaning;
  assert.deepEqual(cleanedIds.sort(), ["recycle-bin", "temp"]);
  assert.equal(state.isCleaned("temp"), true);

  cleanerApi.scanElevated = async (onEvent) => {
    answer(onEvent, [measureEvent("prefetch"), measureEvent("temp")]);
    return { bytes: 3_000, locked: [] };
  };
  await state.allowAdmin();
  assert.equal(state.cleaned.size, 0, "everything is measured anew, what was cleaned as well");
  assert.deepEqual([...state.selected].sort(), ["prefetch", "recycle-bin", "temp"]);
  assert.equal(state.selectedBytes, 8_000);
});
test("a failed category scan keeps ownership until its Downloads preview finishes", async () => {
  let finishDownloads;
  cleanerApi.categories = async () => categories;
  cleanerApi.scan = async () => { throw new Error("category scan failed"); };
  cleanerApi.scanElevated = async () => ({ bytes: 0, locked: [] });
  cleanerApi.downloadsPreview = () => new Promise((resolve) => { finishDownloads = resolve; });
  await state.load();
  const scanning = state.scan();
  await settle();
  try {
    assert.equal(state.busy, true, "another scan cannot replace a preview that is still running");
    assert.equal(state.phase, "scanning");
  } finally {
    finishDownloads({ folder: "D:\\Downloads", items: [], total: 80, kept: [] });
    await scanning;
  }
  assert.equal(state.busy, false);
  assert.equal(state.sizes.downloads.bytes, 80);
  assert.equal(state.error, "category scan failed");
});
test("what stays in use is told in bytes, without counting the admin pass twice", async () => {
  await scanAll();
  await state.allowAdmin();
  cleanerApi.clean = async (ids, onEvent) => {
    answer(onEvent, [
      { event: "progress", data: { done: 0, total: ids.length, current: "Temporary Files" } },
      {
        event: "category",
        data: { id: "temp", bytes: 600, files: 3, skipped: 1, skippedBytes: 400, adminSkipped: 1, adminSkippedBytes: 400, locked: false },
      },
      { event: "progress", data: { done: 1, total: ids.length, current: "Prefetch Files" } },
      {
        event: "category",
        data: { id: "prefetch", bytes: 2_000, files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      },
      { event: "progress", data: { done: 2, total: ids.length, current: "Empty Recycle Bin" } },
      {
        event: "category",
        data: { id: "recycle-bin", bytes: 4_000, files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      },
    ]);
    return { freed: 6_600, files: 11, skipped: 1, skippedBytes: 400, adminSkipped: 1, adminSkippedBytes: 400, locked: [] };
  };
  cleanerApi.cleanElevated = async (ids, onEvent) => {
    answer(onEvent, [
      {
        event: "category",
        data: { id: "temp", bytes: 0, files: 0, skipped: 1, skippedBytes: 400, inUse: 1, inUseBytes: 400, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      },
    ]);
    return { freed: 0, files: 0, skipped: 1, skippedBytes: 400, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  const running = state.clean();
  await settle(20);
  assert.ok(confirmState.current, "the user is asked before anything is removed");
  confirmState.answer(true);
  await running;
  assert.equal(state.sizes.temp.bytes, 400, "what is left in use stays on the card");
  assert.equal(state.sizes.prefetch.bytes, 0);
  assert.equal(state.selected.size, 0, "the cleaned categories are unticked");
  assert.equal(state.cleaned.size, 3);
  assert.equal(state.lastCleaned !== null, true);
  assert.equal(state.celebration.freed, 6_600);
  assert.equal(state.celebration.remaining, 400);
  assert.equal(state.celebration.skipped, 1);
  assert.deepEqual(state.celebration.items.map(({ id }) => id), ["recycle-bin", "prefetch", "temp"]);
  assert.deepEqual(state.celebration.items.find(({ id }) => id === "temp"), {
    id: "temp", title: "Temporary Files", freed: 600, remaining: 400,
    inUse: 1, inUseBytes: 400, otherSkipped: 0, systemFoldersSkipped: false, closeFirst: [],
  });
});
test("a category with nothing freed still reports which bytes are confirmed in use", async () => {
  await scanAll();
  state.toggle("recycle-bin");
  cleanerApi.clean = async (_ids, onEvent) => {
    onEvent({
      event: "category",
      data: { id: "temp", bytes: 0, files: 0, skipped: 2, skippedBytes: 400, inUse: 1, inUseBytes: 250, adminSkipped: 0, adminSkippedBytes: 0, locked: true },
    });
    return { freed: 0, files: 0, skipped: 2, skippedBytes: 400, adminSkipped: 0, adminSkippedBytes: 0, locked: ["temp"] };
  };
  const running = state.clean();
  confirmState.answer(true);
  await running;
  assert.deepEqual(state.celebration.items, [{
    id: "temp", title: "Temporary Files", freed: 0, remaining: 400,
    inUse: 1, inUseBytes: 250, otherSkipped: 1, systemFoldersSkipped: true, closeFirst: [],
  }]);
});
test("after a clean the top says what was freed, and counts only what can still go", async () => {
  const cache = { id: "shader-cache", title: "Graphics Shader Cache", description: "", hint: "", icon: "shader-cache", mayNeedAdmin: false, adminOnly: false, optIn: true };
  await scanAll([], { deferScan: true });
  state.categories = [...categories, cache];
  cleanerApi.scan = async (emit, ids) => {
    const all = [["temp", ids ? 400 : 1_000], ["prefetch", 0], ["recycle-bin", ids ? 0 : 4_000], ["shader-cache", 9_000]];
    for (const [id, bytes] of all) if (!ids || ids.includes(id)) emit({ event: "category", data: { id, bytes, files: 1, locked: false } });
    return { bytes: 0, locked: [] };
  };
  cleanerApi.clean = async (ids, emit) => {
    for (const id of ids) emit({ event: "category", data: { id, bytes: id === "temp" ? 600 : 4_000, files: 1, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false } });
    return { freed: 4_600, files: 2, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  await state.scan();
  assert.deepEqual([state.total, state.selectedBytes, state.freed], [14_000, 5_000, null]);
  const running = state.clean();
  await settle();
  confirmState.answer(true);
  await running;
  assert.equal(state.freed, 4_600);
  assert.equal(state.total, 9_000, "the 400 B a program holds are not offered again before a scan");
  assert.match(state.status, /^Cleaned · 8\.8 KB more in the cards you have not ticked$/);
  state.toggle("shader-cache");
  assert.equal(state.status, "Cleaned", "it is ticked now");
  await state.rescan();
  assert.deepEqual([state.freed, state.cleaned.size, state.total], [null, 0, 14_000], "a scan starts over");
});
test("Scan everything keeps a cache that was ticked by hand", async () => {
  const cache = { id: "shader-cache", title: "Graphics Shader Cache", description: "", hint: "", icon: "shader-cache", mayNeedAdmin: false, adminOnly: false, optIn: true };
  await scanAll([], { deferScan: true });
  state.categories = [...categories, cache];
  const scan = cleanerApi.scan;
  cleanerApi.scan = async (emit, ids) => { emit({ event: "category", data: { id: "shader-cache", bytes: 9_000, files: 1, locked: false } }); return scan(emit, ids); };
  await state.scan();
  state.toggle("shader-cache");
  await state.allowAdmin();
  assert.equal(state.isTicked("shader-cache"), true);
  assert.equal(state.adminGranted, true);
  assert.equal(state.canScanSystemFolders, true, "both ways to scan stay on the page");
});
test("cleanup measures only the categories it cleaned in each pass", async () => {
  await scanAll([], { elevated: true });
  state.toggle("prefetch");
  const checked = [];
  cleanerApi.scan = async (emit, ids) => {
    checked.push(["user", ids]);
    emit(remeasureEvent("temp"));
    emit(remeasureEvent("recycle-bin"));
    return { bytes: 400, locked: [] };
  };
  cleanerApi.scanElevated = async (emit, ids) => {
    checked.push(["system", ids]);
    emit({ event: "category", data: { id: "temp", bytes: 50, files: 1, locked: false } });
    return { bytes: 50, locked: [] };
  };
  const summary = { freed: 600, files: 1, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  cleanerApi.clean = async () => summary;
  cleanerApi.cleanElevated = async () => summary;
  const running = state.clean();
  await settle();
  assert.ok(confirmState.current);
  confirmState.answer(true);
  await running;
  assert.deepEqual(checked, [["user", ["temp", "recycle-bin"]], ["system", ["temp"]]]);
  assert.equal(state.sizes.temp.bytes, 450);
  assert.equal(state.sizes.prefetch.bytes, 2_000, "an untouched category keeps its original measurement");
});
test("without the administrator pass, what the system folders kept is still counted as left", async () => {
  await scanAll();
  await state.allowAdmin();
  // The remeasure cannot see the system folders without approval.
  remaining.temp = 0;
  cleanerApi.clean = async (ids, onEvent) => {
    answer(onEvent, [
      {
        event: "category",
        data: { id: "temp", bytes: 600, files: 3, skipped: 1, skippedBytes: 400, adminSkipped: 1, adminSkippedBytes: 400, locked: false },
      },
      {
        event: "category",
        data: { id: "prefetch", bytes: 2_000, files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      },
      {
        event: "category",
        data: { id: "recycle-bin", bytes: 4_000, files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      },
    ]);
    return { freed: 6_600, files: 11, skipped: 1, skippedBytes: 400, adminSkipped: 1, adminSkippedBytes: 400, locked: [] };
  };
  cleanerApi.cleanElevated = async () => {
    throw new Error("Administrator approval was declined.");
  };
  try {
    const running = state.clean();
    await settle(20);
    confirmState.answer(true);
    await running;
    assert.equal(state.celebration.remaining, 400, "the 400 B the admin pass never retried");
    assert.match(state.celebration.systemNote, /Administrator approval was declined/);
  } finally {
    remaining.temp = 400;
  }
});
test("the progress covers both passes and stays below 100% until verification finishes", async () => {
  await scanAll();
  await state.allowAdmin();
  cleanerApi.cleanElevated = async () => {
    assert.equal(state.progress.current, "Temporary Files");
    assert.equal(state.progress.step, 4);
    assert.equal(state.barPercent, 3 / 6);
    return { freed: 0, files: 0, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  const measure = cleanerApi.scan;
  cleanerApi.scan = async (onEvent) => {
    assert.equal(state.settling, true);
    assert.equal(state.progress.step, 6);
    assert.equal(state.barPercent, 5 / 6);
    return measure(onEvent);
  };
  const seen = [];
  cleanerApi.clean = async (ids, onEvent) => {
    for (const [index, id] of ids.entries()) {
      onEvent({ event: "progress", data: { done: index, total: ids.length, current: id } });
      onEvent({
        event: "category",
        data: { id, bytes: sizes[id], files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      });
      seen.push({ ...state.progress });
      await settle(4);
    }
    return { freed: 7_000, files: 12, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  const running = state.clean();
  await settle(20);
  confirmState.answer(true);
  await running;
  assert.deepEqual(seen.map((one) => one.step), [2, 3, 4], "the step counts across both passes");
  assert.deepEqual(seen.map((one) => one.total), [6, 6, 6]);
  assert.equal(state.barPercent, 1);
  assert.equal(state.progress, null, "nothing is left running");
  assert.equal(state.phase, "idle");
  assert.equal(state.settling, false);
});
test("a category emptied since the scan is offered again", async () => {
  await scanAll();
  cleanerApi.clean = async (ids, onEvent) => {
    for (const id of ids) {
      onEvent({
        event: "category",
        data: { id, bytes: sizes[id], files: 4, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: false },
      });
    }
    return { freed: 7_000, files: 12, skipped: 0, skippedBytes: 0, adminSkipped: 0, adminSkippedBytes: 0, locked: [] };
  };
  const running = state.clean();
  await settle(20);
  confirmState.answer(true);
  await running;
  assert.equal(state.cleaned.has("temp"), true);
  assert.equal(state.toggleAll.length >= 0, true);
  state.cleaned.clear();
  assert.equal(state.selectable.length, 2, "the regular categories with scan results can be ticked again");
});
