import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { barForKey, barZone, GLANCE, REST } from "../../frontend/app/pages/subtitle-translator/player-bar.ts";

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
const player = read("frontend/app/pages/subtitle-translator/PlayerDialog.svelte");
const pointer = read("backend/src/subtitle_translator/player/pointer.rs");
const surface = read("backend/src/subtitle_translator/player/mod.rs");

test("the volume keys, Alt+Z and the rest leave the bar where it is", () => {
  for (const key of ["AudioVolumeUp", "AudioVolumeDown", "AudioVolumeMute", "ArrowUp", "ArrowDown", "Alt", "z", " ", "f", "Shift"]) {
    assert.equal(barForKey(key), 0, key);
  }
  assert.equal(barForKey("AudioVolumeUp", true), 0, "nor do they keep it");
  assert.equal(barForKey("Tab"), REST);
  assert.equal(barForKey("ArrowRight"), GLANCE);
  assert.equal(barForKey(" ", true), REST);
});

test("the bar's part of the picture is the bar and a little above it", () => {
  assert.equal(barZone(1080, 130, 32, 1), 1080 - 198);
  assert.equal(barZone(1080, 130, 32, 2), 2 * (1080 - 198), "in the screen's pixels");
  assert.equal(barZone(300, 130, 32, 1), 200, "never more than a third");
});

test("the page and the surface speak of the same things", () => {
  const told = player.match(/type Pointer = ([^;]+);/)[1].match(/"(\w+)"/g).map((word) => word.slice(1, -1)).sort();
  const said = [...pointer.split("#[cfg(test)]")[0].matchAll(/(?:tell\)\(|low \{ |else \{ )"(\w+)"/g)].map(([, word]) => word).sort();
  assert.deepEqual([...new Set(said)], told);
  assert.match(player, /barFrom: /);
  assert.match(surface, /rename_all = "camelCase"\)\]\s*pub\(crate\) struct Bounds[\s\S]*bar_from: Option<i32>/);
});
