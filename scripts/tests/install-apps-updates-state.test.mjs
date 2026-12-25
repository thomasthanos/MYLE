import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import vm from "node:vm";
import { ModuleKind, ScriptTarget, transpileModule } from "typescript";
import { compileModule } from "svelte/compiler";
import { autoUpdateCards } from "../../frontend/app/pages/install-apps/updates.ts";
import { CATEGORIES, categorize, isCategory } from "../../frontend/app/pages/install-apps/categories.ts";
const source = readFileSync(new URL("../../frontend/app/pages/install-apps/state.svelte.ts", import.meta.url), "utf8")
  .replace(/^import\.meta\.hot\?\.dispose\(stopPreferenceReload\);\r?\n/m, "");
const transpile = (text, module = ModuleKind.ESNext) => transpileModule(text, {
  compilerOptions: { target: ScriptTarget.ESNext, module },
}).outputText;
// The page state, with the vendored modules stubbed: the real check/selection logic runs.
const code = transpile(compileModule(transpile(source.replace(/^import[\s\S]*?;\r?\n/gm, "")) + "\nglobalThis.appsState = appsState;", {
  filename: "install-apps-test.svelte.js",
  generate: "client",
}).js.code, ModuleKind.CommonJS);
const require = createRequire(import.meta.url);
const APPS = [
  { id: "Spotify.Spotify", name: "Spotify", category: "Media", selfUpdating: true },
  { id: "Discord.Discord", name: "Discord", category: "Communication" },
];
const catalog = { packs: [], apps: APPS };
/** A check report with the same shape `apps_installed` returns. */
function report(updateCount = 20, custom = []) {
  const updates = [
    { id: "Spotify.Spotify", name: "Spotify", version: "Unknown", available: "1.2.80.4" },
    { id: "Discord.Discord", name: "Discord", version: "1.0.9258", available: "1.0.9259" },
    ...Array.from({ length: updateCount - 2 }, (_, index) => ({
      id: `Vendor.App${index}`,
      name: `Vendor App ${index}`,
      version: "1.0",
      available: "2.0",
    })),
  ];
  return {
    updates,
    winget: updates.map((u) => ({ id: u.id, name: u.name, version: u.version, available: u.available })),
    wingetError: null,
    custom,
  };
}
function harness(initial = report(), shown = Promise.resolve(), saved = new Map()) {
  const current = { report: initial, checks: 0, mark: "as it was" };
  const installs = [];
  const successes = [];
  const ptbPatches = [];
  const betterDiscordPatches = [];
  const context = vm.createContext({
    message: (error) => (error instanceof Error ? error.message : String(error)),
    require, exports: {}, console,
    isTauri: () => true,
    catalog,
    categorize,
    CATEGORIES,
    isCategory,
    autoUpdateCards,
    readJson: (key, fallback, valid) => { const value = saved.has(key) ? JSON.parse(saved.get(key)) : undefined; return value !== undefined && valid(value) ? value : fallback; },
    onStorageRestored: () => () => {},
    writeJson: (key, value) => saved.set(key, JSON.stringify(value)),
    toast: { info() {}, error() {}, success(content) { successes.push(content); } },
    confirm: async () => true,
    nav: { current: "install-apps" },
    operationGate: { lockedFor: () => false, begin: () => true, end: () => {} },
    whenShown: () => shown,
    window: { addEventListener() {} },
    document: { visibilityState: "visible", addEventListener() {} },
    SvelteSet: Set,
    setTimeout: () => 0,
    clearTimeout: () => {},
    api: {
      installedMark: async () => current.mark,
      installed: async () => { current.checks++; return current.report; },
      customCatalog: async () => [],
      search: async () => [],
      packageLinks: async () => ({ homepage: null, iconDomain: null }),
      installWinget: async (id, mode) => {
        installs.push([id, mode]);
        const update = current.report.updates.find((u) => u.id.toLowerCase() === id.toLowerCase());
        if (!update) return { result: "done", note: null };
        current.report.updates = current.report.updates.filter((u) => u !== update);
        current.report.winget = current.report.winget.map((p) => (p.id === update.id ? { ...p, version: update.available, available: null } : p));
        return { result: "done", note: null };
      },
      installCustom: async () => ({ result: "done", note: null }),
      cancel: async () => {},
      activate: async () => {},
      patchBetterDiscord: async (channel) => {
        betterDiscordPatches.push(channel);
        const status = current.report.custom.find((item) => item.id === "Custom.BetterDiscord");
        status.installed = true;
        if (channel === "stable") status.activated = true;
        else status.ptbPatched = true;
      },
      patchDiscordPtb: async (id) => {
        ptbPatches.push(id);
        const status = current.report.custom.find((item) => item.id === id);
        if (status) status.ptbPatched = true;
      },
      exportList: async () => true,
      importList: async () => null,
    },
  });
  vm.runInContext(code, context);
  return { state: context.appsState, nav: context.nav, current, checks: () => current.checks, installs, successes, ptbPatches, betterDiscordPatches, report: () => current.report, dropUpdate(id) {
    current.report.updates = current.report.updates.filter((u) => u.id !== id);
    current.report.winget = current.report.winget.filter((p) => p.id !== id);
  } };
}
const settle = () => new Promise((resolve) => setTimeout(resolve, 30));
test("leaving Install Apps before startup completes skips the automatic WinGet check", async () => {
  let handOver;
  const h = harness(report(), new Promise((resolve) => { handOver = resolve; }));
  const initializing = h.state.init();
  h.nav.current = "settings";
  handOver();
  await initializing;
  assert.equal(h.checks(), 0);
  h.nav.current = "install-apps";
  await h.state.init();
  assert.equal(h.checks(), 1);
});
test("winget is asked again only after something was installed or removed, or hours later", async () => {
  const saved = new Map();
  await harness(report(), undefined, saved).state.init();
  // The app is opened again: the last answer shows at once, with its updates.
  const again = harness(report(3), undefined, saved);
  assert.equal(again.state.updates.length, 20);
  await again.state.init();
  assert.deepEqual([again.checks(), again.state.checkedOnce, again.state.updates.length], [0, true, 20]);
  const changed = harness(report(3), undefined, saved);
  changed.current.mark = "one more program";
  await changed.state.init();
  assert.deepEqual([changed.checks(), changed.state.updates.length], [1, 3]);
  // "Refresh" always asks.
  await changed.state.checkInstalled(true);
  assert.equal(changed.checks(), 2);
  const at = JSON.parse(saved.get("myle.apps.checked"));
  saved.set("myle.apps.checked", JSON.stringify({ ...at, at: at.at - 5 * 60 * 60 * 1000 }));
  const later = harness(report(4), undefined, saved);
  later.current.mark = "one more program";
  await later.state.init();
  assert.equal(later.checks(), 1, "there may be updates by now");
  // An answer without winget is no answer to keep.
  const failed = harness({ ...report(2), wingetError: "winget is not available" }, undefined, saved);
  await failed.state.init();
  assert.equal(failed.checks(), 1);
  assert.equal(saved.get("myle.apps.checked"), "null");
});
test("without an answer from winget nothing is called not installed", async () => {
  const silent = { updates: [], winget: [], wingetError: "winget is not available", custom: [] };
  const app = { id: "Spotify.Spotify", name: "Spotify", source: "winget", category: "Media" };
  const other = { id: "Mozilla.Firefox", name: "Firefox", source: "winget", category: "Browsers" };
  // The first check of all fails: nobody knows, and the cards say so.
  const first = harness(silent);
  await first.state.checkInstalled();
  assert.deepEqual([first.state.statusOf(app), first.state.unknownLabel], ["unknown", "Not checked"]);
  // A later one fails: what winget said last stands.
  const later = harness(report(3));
  await later.state.checkInstalled();
  later.current.report = silent;
  await later.state.checkInstalled();
  assert.deepEqual([later.state.statusOf(app), later.state.statusOf(other), later.state.updates.length], ["update", "missing", 3]);
  assert.equal(later.state.wingetError, "winget is not available");
});
test("repeated Discord PTB requests apply the patch only once", async () => {
  const h = harness(report(20, [{
    id: "Custom.Vencord",
    installed: true,
    version: null,
    available: null,
    activated: true,
    ptbAvailable: true,
    ptbPatched: false,
  }]));
  const app = { id: "Custom.Vencord", name: "Vencord", source: "custom", category: "Communication" };
  await h.state.checkInstalled();
  await Promise.all([h.state.patchDiscordPtb(app), h.state.patchDiscordPtb(app)]);
  await h.state.patchDiscordPtb(app);
  assert.deepEqual(h.ptbPatches, ["Custom.Vencord"]);
  assert.equal(h.state.statuses["custom.vencord"].ptbPatched, true);
});
test("BetterDiscord can patch PTB from a fresh card and repatch it separately from Stable", async () => {
  const app = { id: "Custom.BetterDiscord", name: "BetterDiscord", source: "custom", category: "Communication" };
  const h = harness(report(20, [{
    id: app.id, installed: false, activated: false, stableAvailable: false, ptbAvailable: true, ptbPatched: false,
  }]));
  await h.state.checkInstalled();
  await h.state.patchBetterDiscord(app, "stable");
  await Promise.all([h.state.patchBetterDiscord(app, "ptb"), h.state.patchBetterDiscord(app, "ptb")]);
  await h.state.patchBetterDiscord(app, "ptb");
  assert.deepEqual(h.betterDiscordPatches, ["ptb", "ptb"]);
  assert.equal(h.state.statuses["custom.betterdiscord"].activated, false);
  assert.equal(h.state.statuses["custom.betterdiscord"].ptbPatched, true);
});
test("WinGet update cards are grouped by package family or recognizable product name", async () => {
  const cases = [
    ["Microsoft.DotNet.SDK.10", "Microsoft .NET SDK", "Development"],
    ["Microsoft.DotNet.DesktopRuntime.8", "Microsoft Windows Desktop Runtime", "System Components"],
    ["Microsoft.VCRedist.2015+.x64", "Microsoft Visual C++ Redistributable", "System Components"],
    ["CreativeTechnology.OpenAL", "OpenAL", "System Components"],
    ["OpenSCAD.OpenSCAD.Nightly", "OpenSCAD", "Design & 3D"],
    ["Roblox.Roblox", "Roblox Player", "Games"],
    ["IObit.DriverBooster", "Driver Booster", "Hardware"],
    ["xAI.GrokBot", "Grok Bot", "AI"],
    ["Google.Antigravity", "Antigravity", "Development"],
    ["Valve.Steam", "Steam", "Games"],
    ["Vendor.Opaque", "Arduino IDE 2.3", "Development"],
    ["Microsoft.Office", "Microsoft 365", "Productivity"],
    ["ONLYOFFICE.DesktopEditors", "ONLYOFFICE Desktop Editors", "Productivity"],
    ["Adobe.Acrobat.Reader.64-bit", "Adobe Acrobat Reader", "Productivity"],
    ["Adobe.CreativeCloud", "Adobe Creative Cloud", "Design & 3D"],
    ["DuckDuckGo.DesktopBrowser", "DuckDuckGo", "Browsers"],
    ["Ferdium.Ferdium", "Ferdium", "Communication"],
    ["NexusMods.Vortex", "Vortex", "Games"],
    ["Unity.UnityHub", "Unity Hub", "Development"],
    ["Tailscale.Tailscale", "Tailscale", "Networking & Remote Access"],
    ["WinSCP.WinSCP", "WinSCP", "Networking & Remote Access"],
    ["RustDesk.RustDesk", "RustDesk", "Networking & Remote Access"],
    ["Bitdefender.Bitdefender", "Bitdefender", "Security"],
    ["Microsoft.Sysinternals.Sigcheck", "Sigcheck", "Security"],
    ["Microsoft.Sysinternals.ProcessExplorer", "Process Explorer", "Utilities"],
    ["Microsoft.EdgeWebView2Runtime", "Microsoft Edge WebView2 Runtime", "System Components"],
    ["EclipseAdoptium.Temurin.21.JDK", "Eclipse Temurin JDK", "Development"],
    ["Amazon.AWSCLI", "AWS Command Line Interface", "Development"],
    ["yt-dlp.yt-dlp", "yt-dlp", "Media"],
    ["Corsair.iCUE.5", "Corsair iCUE", "Hardware"],
    ["Vendor.OpaquePdf", "PDFgear", "Productivity"],
    ["Vendor.Unknown", "Random Product", "Others"],
  ];
  const scan = report(2);
  scan.updates = cases.map(([id, name]) => ({ id, name, version: "1.0", available: "2.0" }));
  const { state } = harness(scan);
  await state.checkInstalled();
  state.filter = "updates";
  assert.equal(state.counts.updates, cases.length);
  for (const [id, , category] of cases) {
    assert.ok(state.groups.find(({ title }) => title === category)?.apps.some((app) => app.id === id), id);
  }
});
test("twenty winget updates become twenty cards in Updates", async () => {
  const { state } = harness();
  await state.checkInstalled();
  state.filter = "updates";
  assert.equal(state.counts.updates, 20, "the badge counts the cards it shows");
  assert.equal(state.visible.length, 20);
  assert.equal(state.autoUpdates.length, 18, "the two catalog apps keep their own cards");
  assert.equal(new Set(state.visible.map((app) => app.id.toLowerCase())).size, 20, "every package id once");
  const spotify = state.visible.find((app) => app.id === "Spotify.Spotify");
  assert.equal(spotify.name, "Spotify", "a known app keeps its catalog name");
  assert.equal(spotify.source, "winget");
  assert.equal(state.autoUpdates.find((app) => app.id === "Vendor.App0").name, "Vendor App 0");
});
test("unknown versions and self-updating apps are updates too", async () => {
  const { state } = harness();
  await state.checkInstalled();
  const spotify = state.all.find((app) => app.id === "Spotify.Spotify");
  assert.equal(spotify.selfUpdating, true);
  assert.equal(state.statusOf(spotify), "update", "winget's list wins over selfUpdating");
  assert.equal(state.statusInfo(spotify).version, "Unknown", "the unreadable current version is kept");
  const unknown = state.autoUpdates.find((app) => app.id === "Vendor.App1");
  assert.equal(state.statusOf(unknown), "update");
  const info = state.statusInfo(unknown);
  assert.equal(info.installed, true);
  assert.equal(info.version, "1.0");
  assert.equal(info.available, "2.0");
});
test("the check leaves every checkbox empty", async () => {
  const { state } = harness();
  await state.checkInstalled();
  assert.equal(state.selected.size, 0);
});
test("ticking one update card updates exactly that package id", async () => {
  const { state, installs } = harness();
  await state.checkInstalled();
  state.filter = "updates";
  const card = state.autoUpdates.find((app) => app.id === "Vendor.App3");
  state.toggle(card);
  assert.deepEqual([...state.selected], ["Vendor.App3"]);
  await state.installSelected();
  await settle();
  assert.deepEqual(installs, [["Vendor.App3", "upgrade"]]);
  state.filter = "updates";
  assert.ok(!state.visible.some((app) => app.id === "Vendor.App3"), "the updated card leaves the list");
  assert.equal(state.selected.size, 0);
});
test("a batch of updates produces one success notification", async () => {
  const { state, installs, successes } = harness(report(3));
  await state.checkInstalled();
  state.filter = "updates";
  state.checkAll();
  await state.installSelected();
  await settle();
  assert.equal(installs.length, 3);
  assert.equal(successes.length, 1);
  assert.equal(successes[0].title, "3 apps updated");
});
test("a recheck unticks updates that are no longer offered, so they cannot install", async () => {
  const { state, installs, dropUpdate } = harness();
  await state.checkInstalled();
  state.filter = "updates";
  const card = state.autoUpdates.find((app) => app.id === "Vendor.App4");
  state.toggle(card);
  assert.equal(state.selected.size, 1);
  dropUpdate("Vendor.App4");
  await state.checkInstalled();
  assert.equal(state.selected.size, 0, "the stale tick is dropped");
  await state.installSelected();
  await settle();
  assert.deepEqual(installs, [], "nothing is installed behind it");
});
test("pinned cards are not carded twice in Updates", async () => {
  const { state } = harness();
  await state.checkInstalled();
  state.pinned = [{ id: "Vendor.App5", name: "Vendor App 5", source: "catalog", category: "Others" }];
  state.filter = "updates";
  const ids = state.visible.map((app) => app.id).concat(state.visiblePinned.map((app) => app.id));
  assert.equal(ids.filter((id) => id === "Vendor.App5").length, 1);
  assert.equal(state.counts.updates, 20);
});
test("checkAll on the updates filter selects all visible updates, and is restricted from other filters", async () => {
  const { state } = harness();
  await state.checkInstalled();
  state.filter = "all";
  assert.equal(state.selectableVisible.length, 0);
  assert.equal(state.allVisibleChecked, false);
  state.checkAll();
  assert.equal(state.selected.size, 0, "checkAll does not select apps on the 'all' filter");

  state.filter = "updates";
  assert.equal(state.selectableVisible.length, 20);
  assert.equal(state.allVisibleChecked, false);
  state.checkAll();
  assert.equal(state.selected.size, 20);
  assert.equal(state.allVisibleChecked, true);
});
