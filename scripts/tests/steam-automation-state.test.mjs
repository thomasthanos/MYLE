import assert from "node:assert/strict";
import test from "node:test";
import { registerHooks } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { transpileModule, ScriptTarget, ModuleKind } from "typescript";
import { compileModule } from "svelte/compiler";
// The page's real state, with only the native calls replaced.
const hooks = registerHooks({
  resolve(specifier, context, next) {
    if (specifier.startsWith(".") && context.parentURL) {
      const base = new URL(specifier, context.parentURL);
      for (const suffix of [".ts", ".svelte.ts"]) if (existsSync(fileURLToPath(base) + suffix)) return next(base.href + suffix, context);
    }
    return next(specifier, context);
  },
  load(url, context, next) {
    if (!url.endsWith(".svelte.ts")) return next(url, context);
    const { outputText } = transpileModule(readFileSync(fileURLToPath(url), "utf8"), { compilerOptions: { target: ScriptTarget.ESNext, module: ModuleKind.ESNext } });
    return { format: "module", source: compileModule(outputText, { filename: fileURLToPath(url), generate: "client" }).js.code, shortCircuit: true };
  },
});
const { steamAutomationState: state } = await import("../../frontend/app/pages/steam-automation/state.svelte.ts");
const { steamAutomationApi: api } = await import("../../frontend/app/pages/steam-automation/api.ts");
hooks.deregister();
const original = { ...api };
const settings = { paused: false, idleGames: [], favorites: [], achievementGames: [], cardBlacklist: [], lockedAssets: [] };
const status = { ready: true, manual: [], started: { idle: false, farm: false, achievements: false }, inventory: { waitingConfirmation: 0 } };
const settle = (ms = 0) => new Promise((resolve) => setTimeout(resolve, ms));
test.beforeEach(() => {
  Object.assign(api, original);
  api.status = async () => status;
  state.settings = { ...settings };
  state.error = state.settingsError = state.actionError = null;
});
test("changes reach the backend one at a time and in order, even when the first is slow", async () => {
  const calls = [];
  let running = 0, most = 0, wait = 20;
  const slow = (name) => async (value) => {
    most = Math.max(most, ++running);
    await settle((wait = Math.max(0, wait - 10))); // the first takes the longest
    running--;
    calls.push([name, name === "settings" ? value.favorites.length : value]);
  };
  api.setSettings = slow("settings");
  api.pause = slow("pause");
  state.toggleFavorite(1);
  state.toggleFavorite(2);
  await state.setPaused(true);
  assert.deepEqual(calls, [["settings", 1], ["settings", 2], ["pause", true]]);
  assert.equal(most, 1);
  assert.deepEqual(state.settings.favorites.length, 2);
});
test("one change that fails says so and does not stop the next", async () => {
  api.pause = async () => { throw new Error("The settings could not be saved."); };
  let started = null;
  api.setStarted = async (feature, on) => { started = [feature, on]; };
  await state.setPaused(true);
  assert.equal(state.actionError, "The settings could not be saved.");
  await state.setStarted("farm", true);
  assert.deepEqual(started, ["farm", true]);
  assert.equal(state.actionError, null);
});
test("settings that could not be read stay an error until Try again brings them", async () => {
  state.settings = null;
  api.settings = async () => { throw new Error("The settings file could not be read."); };
  await state.retry();
  assert.equal(state.settingsError, "The settings file could not be read.");
  await state.refresh();
  assert.equal(state.settingsError, "The settings file could not be read.", "a status that does come does not hide it");
  api.settings = async () => settings;
  await state.retry();
  assert.equal(state.settingsError, null);
  assert.deepEqual(state.settings, settings);
});
