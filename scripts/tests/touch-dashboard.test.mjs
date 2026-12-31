import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { AUTOMATIC, choices, standing } from "../../frontend/app/pages/touch-dashboard/model.ts";
import { dragged, leaveFocus, tellTouchFromMouse } from "../../frontend/touch-dashboard/touch.ts";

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
