import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { AUTOMATIC, choices, standing } from "../../frontend/app/pages/touch-dashboard/model.ts";
import { dragged, leaveFocus, tellTouchFromMouse } from "../../frontend/touch-dashboard/touch.ts";

const frontend = new URL("../../frontend/", import.meta.url);
const hooks = registerHooks({
  resolve(specifier, context, next) {
    return next(context.parentURL?.startsWith(frontend.href) && specifier.startsWith(".") && !specifier.endsWith(".ts") ? `${specifier}.ts` : specifier, context);
  },
});
const { level, line, panels, text, warmth } = await import(new URL("touch-dashboard/readings.ts", frontend));
hooks.deregister();

const volume = { min: 0, max: 200, rest: 100 };

test("a drag changes the value by how far the finger went, not by where it went down", () => {
  assert.equal(dragged(60, 0, 600, volume), 60, "a finger that only rests changes nothing");
  assert.equal(dragged(60, 60, 600, volume), 80);
  assert.equal(dragged(60, -60, 600, volume), 40);
  assert.equal(dragged(60, 5000, 600, volume), 200);
  assert.equal(dragged(60, -5000, 600, volume), 0);
  assert.equal(dragged(60, 100, 0, volume), 60, "a card that is not on screen");
});
test("a drag rests on 100% and leaves it again", () => {
  assert.equal(dragged(60, 111, 600, volume), 100, "97%");
  assert.equal(dragged(60, 130, 600, volume), 100, "103%");
  assert.equal(dragged(60, 135, 600, volume), 105);
  assert.equal(dragged(100, 3, 600, volume), 100, "a finger is never quite still");
  assert.equal(dragged(0, 299, 600, { min: 0, max: 200 }), 100, "without a rest, just the nearest number");
});
test("a press leaves the focus alone, except while something is typed", () => {
  const listeners = new Map();
  globalThis.document = {
    addEventListener: (type, listener) => listeners.set(type, listener),
    removeEventListener: (type, listener) => { if (listeners.get(type) === listener) listeners.delete(type); },
  };
  let editing = false;
  const stop = leaveFocus(() => editing);
  const prevented = (type) => {
    let called = false;
    listeners.get(type)({ preventDefault: () => { called = true; } });
    return called;
  };
  assert.equal(prevented("mousedown"), true);
  assert.equal(prevented("contextmenu"), true);
  editing = true;
  assert.equal(prevented("mousedown"), false);
  assert.equal(prevented("contextmenu"), true, "a long press is never a right click");
  stop();
  assert.equal(listeners.size, 0);
  delete globalThis.document;
});
test("a button that was touched does not stay lit, and a mouse still lights it", () => {
  const listeners = {};
  globalThis.document = { addEventListener: (type, listener) => { listeners[type] = listener; }, removeEventListener: (type) => { delete listeners[type]; } };
  const root = { dataset: {} };
  const stop = tellTouchFromMouse(root);
  assert.ok("touched" in root.dataset, "before the first touch");
  listeners.pointermove({ pointerType: "mouse" });
  assert.ok(!("touched" in root.dataset));
  listeners.pointerdown({ pointerType: "touch" });
  assert.ok("touched" in root.dataset);
  stop();
  assert.deepEqual(listeners, {});
  delete globalThis.document;
});
test("the page says how the dashboard stands, and what comes next", () => {
  const panel = { id: "panel", touch: true, x: -4864, y: 996, width: 1024, height: 600 };
  const game = { id: "game", touch: false, x: 0, y: 0, width: 3840, height: 2160 };
  const status = { open: false, away: null, screens: [panel, game], screen: "panel", asks: false, chosen: null, openWithWindows: false };
  assert.match(standing(status).detail, /1024 × 600/);
  assert.equal(standing({ ...status, open: true }).title, "The dashboard is open");
  assert.match(standing({ ...status, open: true, away: "noScreen", screen: null }).detail, /by itself/);
  assert.match(standing({ ...status, open: true, away: "putAway" }).title, /put away/);
  assert.match(standing({ ...status, screen: null }).detail, /ordinary window/);
  assert.match(standing({ ...status, screen: null, asks: true }).detail, /touch the one/);
  assert.equal(standing(undefined).detail, "", "nothing is claimed before it is known");

  assert.deepEqual(choices(status), [
    { value: AUTOMATIC, label: "The one that takes touches" },
    { value: "panel", label: "Screen 1 from the left, 1024 × 600, touch" },
    { value: "game", label: "Screen 2 from the left, 3840 × 2160" },
  ]);
  assert.deepEqual(choices({ screens: [game], chosen: "panel" }).at(-1), { value: "panel", label: "The one you chose, not connected" });
});
const GB = 1024 ** 3;
const card = {
  id: "gpu:1.0", kind: "gpu", name: "RTX 5060 Ti", limit: 89, main: true,
  readings: {
    load: { value: 21.6, peak: 40 }, clock: { value: 2205 }, power: { value: 53.24 }, temperature: { value: 38 },
    fan: { value: 1002 }, "fan.1": { value: 1000 }, used: { value: 4.75 * GB }, total: { value: 15.93 * GB },
  },
};
test("a reading that is not known is never a number", () => {
  const without = { ...card, readings: { load: { state: "waiting" }, temperature: { state: "notSupported" }, used: { state: "failed" } } };
  for (const device of [undefined, without]) {
    assert.deepEqual([text(device, "load"), text(device, "temperature"), line(device, ["temperature", "power", "used"]), level(device)], ["–", "–", "", undefined]);
  }
  assert.deepEqual(panels([without])[0].rows.map(({ label, text, word }) => [label, text, word]), [["Load", "–", ""], ["Temperature", "–", "Not supported"], ["Memory", "–", "Not working"]]);
});
test("a number has its unit, and a word that says whether it is much", () => {
  assert.equal(text(card, "load"), "22%");
  assert.equal(line(card, ["temperature", "power", "fan"]), "38° Cool · 53 W · 1002 rpm");
  assert.equal(line(card, ["used"]), "4.8 GB of 15.9 GB");
  assert.deepEqual([60, 68.9, 69, 79, 95].map((degrees) => warmth(degrees, 89)), ["Cool", "Cool", "Warm", "Hot", "Hot"]);
  assert.equal(warmth(95, undefined), "", "this device does not say what is hot for it");
  assert.equal(Math.round(level({ ...card, readings: { used: { value: 8 }, total: { value: 32 } } })), 25);
});
test("the view of all sensors names each reading once, and what is wrong with it", () => {
  const cpu = { id: "cpu", kind: "cpu", name: "Core i5-13600K", main: true, readings: { load: { value: 11 }, "load.1": { value: 30 }, "load.2": { value: 0 }, clock: { value: 4200 }, "clock.1": { value: 5190 }, power: { value: 55.4, state: "stale" }, temperature: { state: "needsApproval" } } };
  const drive = (letter, name) => ({ id: `volume:${letter}`, kind: "volume", name: `${letter}:`, detail: name, main: letter === "C", readings: { used: { value: 600 * GB }, total: { value: 931 * GB } } });
  const [processor, graphics, space, ...more] = panels([cpu, card, drive("C"), drive("D", "games")]);
  assert.equal(more.length, 0);
  assert.deepEqual(processor.rows.map(({ label, text }) => `${label} ${text}`), ["Load 11%", "Temperature –", "Speed 4.2 GHz", "Fastest core 5.2 GHz", "Power 55 W"]);
  assert.deepEqual(processor.rows.filter(({ old }) => old).map(({ label }) => label), ["Power"]);
  assert.equal(processor.rows[1].word, "Needs approval");
  assert.deepEqual(processor.cores, [30, 0]);
  assert.deepEqual(graphics.rows.map(({ label }) => label), ["Load", "Temperature", "Speed", "Power", "Fan 1", "Fan 2", "Memory"]);
  assert.deepEqual(space.rows.map(({ label, text }) => `${label}: ${text}`), ["C:: 600 GB of 931 GB", "D: games: 600 GB of 931 GB"]);
  for (const panel of [processor, graphics, space]) assert.equal(new Set(panel.rows.map(({ label }) => label)).size, panel.rows.length, panel.title);
});
test("the dashboard's window may ask nothing of Tauri itself", () => {
  const read = (path) => JSON.parse(readFileSync(new URL(`../../backend/capabilities/${path}`, import.meta.url), "utf8"));
  const own = read("touch-dashboard.json");
  assert.deepEqual([own.windows, own.permissions], [["touch-dashboard"], []]);
  for (const file of ["default.json", "links.json"]) assert.ok(!read(file).windows.some((name) => name === "touch-dashboard" || name.includes("*")), file);
});
test("nothing on the dashboard is smaller than a finger or too small to read", () => {
  const css = readFileSync(new URL("../../frontend/touch-dashboard/scale.css", import.meta.url), "utf8");
  const sizes = Object.fromEntries([...css.matchAll(/--([a-z0-9-]+): (\d+)px/g)].map(([, name, size]) => [name, Number(size)]));
  assert.ok(sizes.touch >= 56);
  const letters = Object.entries(sizes).filter(([name]) => name.startsWith("fs-"));
  assert.equal(letters.length, 7, "every size of letters is set anew");
  for (const [name, size] of letters) assert.ok(size >= 16, name);
});
