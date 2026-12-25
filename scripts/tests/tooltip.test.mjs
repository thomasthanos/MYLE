import assert from "node:assert/strict";
import test from "node:test";
import { parseTip, pathPieces, placeTip } from "../../frontend/lib/tip.ts";

const words = (tip) => ({ head: tip.head.text, more: tip.more.map((line) => line.text), keys: tip.keys });

test("a title is its first line, what follows under it, and the keys that do the same", () => {
  assert.deepEqual(words(parseTip("New login (Ctrl+N)")), { head: "New login", more: [], keys: ["Ctrl", "N"] });
  assert.deepEqual(words(parseTip("Password Manager (Ctrl+6)\nYour logins, encrypted.")), { head: "Password Manager", more: ["Your logins, encrypted."], keys: ["Ctrl", "6"] });
  assert.deepEqual(words(parseTip("Show in Explorer (Ctrl+Shift+E)")).keys, ["Ctrl", "Shift", "E"]);
  assert.deepEqual(words(parseTip("Exit fullscreen (Esc)")), { head: "Exit fullscreen", more: [], keys: ["Esc"] });
  assert.deepEqual(words(parseTip("Fullscreen [F]")), { head: "Fullscreen", more: [], keys: ["F"] });
  assert.equal(parseTip("  \n "), null);
});

test("what only looks like keys stays in the words", () => {
  for (const text of ["Windows (C)", "Read the inventory again (slow)", "Backups (12)", "(Esc)"]) assert.deepEqual(words(parseTip(text)), { head: text, more: [], keys: [] }, text);
});

test("a folder is told from words, and may break after each of its parts", () => {
  assert.equal(parseTip("C:\\Users\\me\\Saved Games").head.path, true);
  assert.equal(parseTip("Show the folder\n\\\\server\\share").more[0].path, true);
  assert.equal(parseTip("Note: keep it").head.path, false);
  assert.deepEqual(pathPieces("C:\\Users\\me"), ["C:\\", "Users\\", "me"]);
});

const view = { width: 1280, height: 720 };
const inside = (tip, size) => tip.left >= 0 && tip.top >= 0 && tip.left + size.width <= view.width && tip.top + size.height <= view.height;

test("it stands under its element, or over it at the window's foot, with the arrow on the element", () => {
  const size = { width: 160, height: 36 };
  const button = { left: 600, top: 300, width: 34, height: 34 };
  const under = placeTip(button, size, view, { pointerX: 601 });
  assert.equal(under.side, "below");
  assert.ok(under.top >= 334 && under.top < 350);
  assert.equal(under.left + under.arrow, 617, "a small element is pointed at in its middle, wherever the pointer is");
  const over = placeTip({ ...button, top: 680 }, size, view);
  assert.equal(over.side, "above");
  assert.ok(over.top + size.height <= 680);
});

test("near an edge it stays whole and its arrow stays on the element", () => {
  const size = { width: 300, height: 60 };
  for (const left of [4, 1240]) {
    const button = { left, top: 200, width: 34, height: 34 };
    const tip = placeTip(button, size, view);
    assert.ok(inside(tip, size));
    assert.ok(tip.left + tip.arrow >= left - 8 && tip.left + tip.arrow <= left + 42, `arrow at ${tip.left + tip.arrow}`);
  }
});

test("on something wide the pointer says where", () => {
  const row = { left: 200, top: 100, width: 900, height: 40 };
  const tip = placeTip(row, { width: 200, height: 36 }, view, { pointerX: 420 });
  assert.equal(tip.left + tip.arrow, 420);
});

test("beside a column of buttons it is centred on the button, and stays inside at both ends", () => {
  const size = { width: 312, height: 100 };
  const middle = placeTip({ left: 14, top: 280, width: 220, height: 40 }, size, view, { beside: true });
  assert.deepEqual([middle.side, middle.top, middle.arrow], ["right", 250, 50]);
  for (const top of [2, 690]) {
    const tip = placeTip({ left: 14, top, width: 220, height: 28 }, size, view, { beside: true });
    assert.ok(inside(tip, size));
    assert.ok(tip.arrow >= 16 && tip.arrow <= size.height - 16, "clear of the rounded corners");
  }
});
