import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import test from "node:test";
import { AUTOMATIC, choices, discord, rounds, standing, temperatures } from "../../frontend/app/pages/touch-dashboard/model.ts";
import { dragged, leaveFocus, noClick, noGliding, tellTouchFromMouse } from "../../frontend/touch-dashboard/touch.ts";

const frontend = new URL("../../frontend/", import.meta.url);
const hooks = registerHooks({
  resolve(specifier, context, next) {
    return next(context.parentURL?.startsWith(frontend.href) && specifier.startsWith(".") && !specifier.endsWith(".ts") ? `${specifier}.ts` : specifier, context);
  },
});
const { fact, known, panels, plug, say, warmth, withheld } = await import(new URL("touch-dashboard/readings.ts", frontend));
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
test("what is dragged does not set the page gliding, and a tap on it counts once", () => {
  const listeners = new Map();
  const element = { addEventListener: (type, listener, how) => listeners.set(type, [listener, how]), removeEventListener: (type) => listeners.delete(type) };
  const prevented = (type, cancelable) => {
    const [listener, how] = listeners.get(type);
    assert.equal(how.passive, false, "otherwise the browser does not listen");
    let called = false;
    listener({ cancelable, preventDefault: () => { called = true; } });
    return called;
  };
  let dragging = true;
  for (const [type, stop] of [["touchmove", noGliding(element, () => dragging)], ["touchend", noClick(element)]]) {
    assert.deepEqual([prevented(type, true), prevented(type, false)], [true, false]);
    stop();
  }
  const stop = noGliding(element, () => dragging);
  dragging = false;
  assert.equal(prevented("touchmove", true), false, "the finger moves the list instead");
  stop();
  assert.equal(listeners.size, 0);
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
test("MYLE's page says how it stands with Discord, and offers what helps", () => {
  const old = { connection: true, starts: true, runs: false };
  const say = (given) => discord({ known: true, standing: "on", name: null, old: null, ...given });
  assert.deepEqual(say({ known: false, standing: "off" }).remedies, ["set"]);
  const first = say({ known: false, standing: "off", old });
  assert.deepEqual(first.remedies, ["old", "set"]);
  assert.match(first.detail, /may lose/, "it is said before, not after");
  assert.equal(say({ name: "Θωμάς" }).title, "Connected to Discord as Θωμάς");
  assert.match(say({ standing: "off" }).title, /with the dashboard/, "known, and waiting for the dashboard");
  for (const standing of ["on", "off", "connecting", "closed", "asking", "needsOk", "denied", "another", "wrongApplication", "noInternet"]) {
    const { title, remedies } = say({ standing });
    assert.ok(title && remedies.includes("forget"), `${standing}: it can always be forgotten`);
  }
});
test("MYLE's page asks for one approval, and says what it is for", () => {
  const missing = temperatures({ standing: "missing", driver: true });
  assert.deepEqual([missing.button, missing.installed, missing.on], ["Turn on all temperatures", false, false]);
  assert.match(missing.detail, /once/);
  const outdated = temperatures({ standing: "outdated", driver: true });
  assert.ok(outdated.button && outdated.installed, "it can be approved anew, and removed");
  for (const standing of ["on", "off"]) {
    const { button, installed, on } = temperatures({ standing, driver: true });
    assert.deepEqual([button, installed, on], ["", true, standing === "on"], "a switch, and no button");
  }
  for (const standing of ["missing", "outdated", "on", "off"]) {
    assert.match(temperatures({ standing, driver: false }).detail, /PawnIO/, standing);
    assert.doesNotMatch(temperatures({ standing, driver: true }).detail, /PawnIO/, standing);
  }
});
const GB = 1024 ** 3, units = { fahrenheit: false, bits: false };
const card = {
  id: "gpu:1.0", kind: "gpu", name: "RTX 5060 Ti", limit: 89, main: true,
  readings: {
    load: { value: 21.6, peak: 40 }, clock: { value: 2205 }, power: { value: 53.24 }, temperature: { value: 38 },
    fan: { value: 1002 }, "fan.1": { value: 1000 }, used: { value: 4.75 * GB }, total: { value: 15.93 * GB },
  },
};
const line = ({ label, text, word }) => `${label} ${text} ${word}`.trim();
test("a reading that is not known is never a number", () => {
  const without = { ...card, readings: { load: { state: "waiting" }, temperature: { state: "notSupported" }, used: { state: "failed" } } };
  for (const device of [undefined, without]) {
    assert.deepEqual([fact(device, "load", units).text, fact(device, "temperature", units).text, fact(device, "load", units).level, known(device, "used")], ["–", "–", undefined, false]);
  }
  assert.deepEqual(panels([without], units)[0].rows.map(line), ["Load –", "Temperature – Not supported", "Memory – Not working"]);
});
test("the dashboard says why the processor's temperature is missing, by the reading itself", () => {
  const why = (temperature) => withheld([{ kind: "disk", main: true, readings: { temperature: { state: "notSupported" } } }, { kind: "cpu", main: true, readings: temperature ? { temperature } : {} }]);
  for (const state of ["needsApproval", "turnedOff", "driverMissing", "notSupported"]) assert.equal(why({ state }), state);
  for (const there of [{ value: 54 }, { value: 54, state: "stale" }, { state: "waiting" }, { state: "failed" }, undefined]) assert.equal(why(there), undefined, "nothing is claimed that may be over in a moment");
  assert.equal(withheld([]), undefined);
});
test("a number has its unit, and a word that says whether it is much", () => {
  assert.equal(line(fact(card, "load", units)), "Load 22%");
  assert.equal(line(fact(card, "temperature", units)), "Temperature 38° Cool");
  assert.equal(line(fact(card, "used", units)), "Memory 4.8 / 15.9 GB");
  assert.equal(Math.round(fact(card, "used", units).level), 30);
  assert.equal(line(fact({ ...card, readings: { temperature: { value: 82, state: "stale" } } }, "temperature", { ...units, fahrenheit: true })), "Temperature 180° Hot", "the word goes by the card, not by the unit");
  assert.deepEqual([60, 68.9, 69, 79, 95].map((degrees) => warmth(degrees, 89)), ["Cool", "Cool", "Warm", "Hot", "Hot"]);
  assert.equal(warmth(95, undefined), "", "this device does not say what is hot for it");
  assert.deepEqual([say("down", 3.66e7, units), say("down", 3.66e7, { ...units, bits: true }), say("up", 90, { ...units, bits: true })], ["34.9 MB/s", "293 Mbps", "720 bps"]);
});
test("the view of all sensors names each reading once, and what is wrong with it", () => {
  const cpu = { id: "cpu", kind: "cpu", name: "Core i5-13600K", main: true, readings: { load: { value: 11 }, "load.1": { value: 30 }, "load.2": { value: 0 }, clock: { value: 4200 }, "clock.1": { value: 5190 }, power: { value: 55.4, state: "stale" }, temperature: { state: "needsApproval" } } };
  const drive = (letter, name) => ({ id: `volume:${letter}`, kind: "volume", name: `${letter}:`, detail: name, main: letter === "C", readings: { used: { value: 600 * GB }, total: { value: 931 * GB } } });
  const [processor, graphics, space, ...more] = panels([cpu, card, drive("C"), drive("D", "games")], units);
  assert.equal(more.length, 0);
  assert.deepEqual(processor.rows.map(line), ["Load 11%", "Temperature – Needs approval", "Speed 4.2 GHz", "Fastest core 5.2 GHz", "Power 55 W"]);
  assert.deepEqual(processor.rows.filter(({ old }) => old).map(({ label }) => label), ["Power"]);
  const approved = { ...cpu, limit: 100, readings: { ...cpu.readings, temperature: { value: 91 }, "temperature.1": { value: 90 } } };
  assert.deepEqual(panels([approved], units)[0].rows.map(line).slice(1, 3), ["Temperature 91° Hot", "Hottest core 90°"]);
  const off = { ...cpu, readings: { ...cpu.readings, temperature: { state: "turnedOff" }, "temperature.1": { state: "turnedOff" } } };
  assert.deepEqual(panels([off], units)[0].rows.map(line).slice(1, 3), ["Temperature – Turned off", "Speed 4.2 GHz"], "that is said once");
  assert.deepEqual(processor.cores, [30, 0]);
  assert.deepEqual(graphics.rows.map(({ label }) => label), ["Load", "Temperature", "Speed", "Power", "Fan 1", "Fan 2", "Memory"]);
  assert.deepEqual(space.rows.map(line), ["C: 600 / 931 GB", "D: games 600 / 931 GB"]);
  for (const panel of [processor, graphics, space]) assert.equal(new Set(panel.rows.map(({ label }) => label)).size, panel.rows.length, panel.title);
});
test("the board's readings are called what they are, and its fans what the user calls them", () => {
  const board = { id: "board", kind: "board", name: "MAG Z790 TOMAHAWK MAX WIFI", main: true, readings: { "fan.1": { value: 1180 }, "fan.3": { value: 0 }, "fan.9": { value: 700 }, "temperature.1": { value: 52.5 }, "temperature.3": { value: 41 }, "temperature.4": { state: "failed" } } };
  assert.deepEqual(panels([board], { ...units, fans: { 3: "Front" } })[0].rows.map(line), ["Processor 53°", "VRM 41°", "CPU fan 1180 rpm", "Front Off", "Fan 9 700 rpm"]);
  assert.deepEqual([plug(1), plug(8), plug(12)], [{ print: "CPU_FAN1", name: "CPU fan" }, { print: "SYS_FAN6", name: "System fan 6" }, { print: "FAN12", name: "Fan 12" }]);
  const memory = { id: "memory", kind: "memory", name: "Memory", main: true, limit: 85, readings: { used: { value: 8 * GB }, total: { value: 32 * GB }, temperature: { value: 41.25 }, "temperature.2": { value: 41.25 }, "temperature.4": { value: 39.5 }, "temperature.5": { value: 38 } } };
  assert.deepEqual(panels([memory], units)[0].rows.map(line), ["Temperature 41° Cool", "Slot A2 41°", "Slot B2 40°", "Slot 5 38°", "In use 8.0 / 32.0 GB"]);
  assert.deepEqual([rounds({ rounds: null }), rounds({ rounds: 0 }), rounds({ rounds: 1180.4 })], ["–", "Off", "1180 rpm"]);
});
test("the dashboard's window may ask nothing of Tauri itself", () => {
  const read = (path) => JSON.parse(readFileSync(new URL(`../../backend/capabilities/${path}`, import.meta.url), "utf8"));
  const own = read("touch-dashboard.json");
  assert.deepEqual([own.windows, own.permissions], [["touch-dashboard"], []]);
  for (const file of ["default.json", "links.json"]) assert.ok(!read(file).windows.some((name) => name === "touch-dashboard" || name.includes("*")), file);
});
test("nothing on the dashboard is smaller than a finger or too small to read", () => {
  const css = readFileSync(new URL("../../frontend/touch-dashboard/scale.css", import.meta.url), "utf8");
  assert.ok(Number(/--touch: (\d+)px/.exec(css)[1]) >= 56);
  const names = ["xs", "sm", "md", "lg", "xl", "2xl", "3xl"];
  const sizes = [...css.matchAll(/\.dashboard-sizes(?:\[data-text="(\w+)"\])? \{([^}]*--xs:[^}]*)\}/g)].map(([, text = "medium", rules]) => [text, names.map((name) => Number(new RegExp(`--${name}: (\\d+)px`).exec(rules)?.[1]))]);
  assert.deepEqual(sizes.map(([text]) => text), ["medium", "small", "large"]);
  for (const [text, letters] of sizes) assert.ok(letters.every((size, index) => size >= Math.max(16, letters[index - 1] ?? 0)), `${text}: ${letters}`);
  // Every size of letters that MYLE has is set anew, and only ever made larger.
  for (const name of names) assert.ok(css.includes(`--fs-${name}: calc(var(--${name}) * var(--larger, 1));`), name);
  assert.match(readFileSync(new URL("../../frontend/touch-dashboard.html", import.meta.url), "utf8"), /<html [^>]*class="dashboard-sizes"/);
});
