import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";
import { readFileSync } from "node:fs";

const startup = globalThis.__preloadStartup = {
  shown: Promise.resolve(),
  visible: true,
  minimized: false,
};
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (context.parentURL?.endsWith("/app/preload.ts")) {
      if (specifier === "../lib/startup") {
        return stub("export const whenShown = () => globalThis.__preloadStartup.shown;");
      }
      if (specifier === "@tauri-apps/api/window") {
        return stub(`export const getCurrentWindow = () => ({
          isVisible: async () => globalThis.__preloadStartup.visible,
          isMinimized: async () => globalThis.__preloadStartup.minimized,
        });`);
      }
      if (specifier === "@tauri-apps/api/core") return stub("export const isTauri = () => true;");
      if (specifier.startsWith("./pages/")) {
        return stub(`export const creativeState = {}, gameSavesState = {}, appsState = {}, spotifyHubState = {},
          maintenanceState = {}, iconSources = () => [];`);
      }
    }
    return next(specifier, context);
  },
});
function stub(source) {
  return { url: `data:text/javascript,${encodeURIComponent(source)}`, shortCircuit: true };
}
const preload = await import("../../frontend/app/preload.ts");
hooks.deregister();

const tick = () => new Promise((resolve) => setImmediate(resolve));

function setup(t) {
  const pending = new Map();
  let nextId = 0;
  const window = new EventTarget();
  const document = Object.assign(new EventTarget(), { visibilityState: "visible" });
  Object.assign(window, {
    requestIdleCallback: (callback) => { pending.set(++nextId, callback); return nextId; },
    cancelIdleCallback: (id) => pending.delete(id),
  });
  Object.assign(globalThis, { window, document });
  Object.assign(startup, { shown: Promise.resolve(), visible: true, minimized: false });
  t.after(() => { delete globalThis.window; delete globalThis.document; });
  return {
    window,
    pending,
    async idle() {
      const callbacks = [...pending.values()];
      pending.clear();
      callbacks.forEach((callback) => callback());
      await tick();
    },
  };
}

test("background preload waits until the startup handover and an idle turn", async (t) => {
  const desktop = setup(t);
  let show;
  startup.shown = new Promise((resolve) => { show = resolve; });
  const work = t.mock.fn();
  t.after(preload.schedulePreload(work));
  await tick();
  assert.equal(desktop.pending.size, 0);
  show();
  await tick();
  assert.equal(work.mock.callCount(), 0);
  await desktop.idle();
  assert.equal(work.mock.callCount(), 1);
});

test("a heavier preload stays out of the first moments and can still be turned off", async (t) => {
  const desktop = setup(t);
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const work = t.mock.fn();
  const dropped = t.mock.fn();
  t.after(preload.schedulePreload(work, 15_000));
  const cancel = preload.schedulePreload(dropped, 15_000);
  await tick();
  desktop.window.dispatchEvent(new Event("focus"));
  t.mock.timers.tick(14_999);
  await desktop.idle();
  assert.equal(work.mock.callCount(), 0);
  cancel();
  t.mock.timers.tick(1);
  await desktop.idle();
  assert.equal(work.mock.callCount(), 1);
  assert.equal(dropped.mock.callCount(), 0);
});

test("startup in the tray waits for the window to be opened", async (t) => {
  const desktop = setup(t);
  startup.visible = false;
  const work = t.mock.fn();
  t.after(preload.schedulePreload(work));
  await tick();
  await desktop.idle();
  assert.equal(work.mock.callCount(), 0);
  startup.visible = true;
  desktop.window.dispatchEvent(new Event("focus"));
  await desktop.idle();
  assert.equal(work.mock.callCount(), 1);
  desktop.window.dispatchEvent(new Event("focus"));
  await desktop.idle();
  assert.equal(work.mock.callCount(), 1);
});

test("turning off a preload cancels its queued work and signals active work", async (t) => {
  const desktop = setup(t);
  const work = t.mock.fn();
  const cancel = preload.schedulePreload(work);
  await tick();
  cancel();
  await desktop.idle();
  assert.equal(work.mock.callCount(), 0);

  const stopActive = preload.schedulePreload(work);
  await tick();
  await desktop.idle();
  const [signal] = work.mock.calls[0].arguments;
  assert.equal(signal.aborted, false);
  stopActive();
  assert.equal(signal.aborted, true);
});

test("a window that fades in has something to paint from its first frame", () => {
  // Chromium holds a page's first paint back for half a second while everything in it is fully transparent.
  const read = (path) => readFileSync(new URL("../../frontend/" + path, import.meta.url), "utf8");
  assert.match(read("app/App.svelte"), /\.shell\.waiting \{ opacity: 0\.0[1-9]; \}/);
  assert.match(read("notice/Notice.svelte"), /@keyframes enter \{ from \{[^}]*opacity: 0\.0[1-9];/);
});
