// The cards of the Touch Dashboard as they are moved, added and read from files: on thousands of pages that chance has made.
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
import test from "node:test";

const frontend = new URL("../../frontend/", import.meta.url), page = new URL("touch-dashboard/", frontend);
const hooks = registerHooks({
  resolve(specifier, context, next) {
    return next(context.parentURL?.startsWith(frontend.href) && specifier.startsWith(".") && !specifier.endsWith(".ts") ? `${specifier}.ts` : specifier, context);
  },
});
const { GRIDS, LAYOUT_NAMES, ready, size } = await import(new URL("grid.ts", page));
const { adapt, add, mend, put, step } = await import(new URL("arrange.ts", page));
const { MOST, NAMES, leastOf, nextId, sizesOf } = await import(new URL("widgets.ts", page));
hooks.deregister();

/** The same chance every time, so that a failure is there again. */
function chance(seed) {
  let state = seed;
  const next = () => ((state = (state * 1_103_515_245 + 12_345) % 2_147_483_648) / 2_147_483_648);
  return { below: (most) => Math.floor(next() * most), of: (list) => list[Math.floor(next() * list.length)] };
}
const KINDS = Object.keys(NAMES);
const draw = (widgets, grid) => {
  const { columns, rows } = size(grid), cells = Array.from({ length: rows }, () => ".".repeat(columns).split(""));
  for (const { id, x, y, w, h } of widgets) for (let row = y; row < y + h; row++) for (let column = x; column < x + w; column++) if (cells[row]?.[column]) cells[row][column] = cells[row][column] === "." ? String.fromCharCode(96 + id) : "#";
  return cells.map((row) => row.join("")).join(" ");
};
function right(widgets, grid, what) {
  const { columns, rows } = size(grid), taken = new Set(), say = `${what} on ${grid}: ${draw(widgets, grid)}`;
  for (const one of widgets) {
    const [w, h] = leastOf(one);
    assert.ok(one.w >= w && one.h >= h, `${say}: too small, ${JSON.stringify(one)}`);
    assert.ok(one.x >= 0 && one.y >= 0 && one.x + one.w <= columns && one.y + one.h <= rows, `${say}: outside, ${JSON.stringify(one)}`);
    for (let row = one.y; row < one.y + one.h; row++) for (let column = one.x; column < one.x + one.w; column++) {
      assert.ok(!taken.has(`${column},${row}`), `${say}: one on top of another`);
      taken.add(`${column},${row}`);
    }
  }
  assert.equal(new Set(widgets.map(({ id }) => id)).size, widgets.length, `${say}: a number twice`);
}
/** A page that somebody could have made. */
function made({ below, of }, grid) {
  let widgets = below(3) ? ready(of(LAYOUT_NAMES), grid) : [];
  for (let many = below(8); many > 0; many--) {
    const kind = of(KINDS), look = kind === "reading" ? of(["number", "bar", "graph"]) : undefined, [w, h] = of(sizesOf({ kind, look }));
    widgets = add(widgets, { id: nextId(widgets), kind, look, x: 0, y: 0, w, h }, grid) ?? widgets;
  }
  return widgets;
}

test("whatever is moved goes there, and nothing else is lost", () => {
  let moved = 0, refused = 0, longest = 0;
  for (let seed = 1; seed <= 2500; seed++) {
    const luck = chance(seed), grid = luck.of(GRIDS), { columns, rows } = size(grid), before = made(luck, grid);
    right(before, grid, `page ${seed}`);
    if (!before.length) continue;
    const one = luck.of(before), wanted = { ...one, x: luck.below(columns), y: luck.below(rows), ...(luck.below(2) ? { w: 1 + luck.below(columns), h: 1 + luck.below(rows) } : {}) };
    const began = performance.now(), after = put(before, wanted, grid);
    longest = Math.max(longest, performance.now() - began);
    if (!after) { refused++; continue; }
    moved++;
    right(after, grid, `page ${seed} after a move`);
    assert.deepEqual(after.map(({ id, kind }) => [id, kind]), before.map(({ id, kind }) => [id, kind]), "the same ones, in the same order");
    const [w, h] = leastOf(one), now = after.find(({ id }) => id === one.id);
    const [wide, high] = [Math.min(columns, Math.max(w, wanted.w)), Math.min(rows, Math.max(h, wanted.h))];
    assert.deepEqual([now.w, now.h, now.x, now.y], [wide, high, Math.min(wanted.x, columns - wide), Math.min(wanted.y, rows - high)], "as it was wanted, as far as the grid goes");
  }
  assert.ok(moved > 1500 && refused < moved / 3, `${moved} moved, ${refused} not`);
  assert.ok(longest < 400, `the longest took ${longest.toFixed(0)} ms`);
});
test("who is not in the way stays, and two of one size change places", () => {
  const discord = ready("discord", "8x4"), at = (widgets, kind) => { const { x, y, w, h } = widgets.find((one) => one.kind === kind); return [x, y, w, h]; };
  const [cpu, gpu] = ["cpu", "gpu"].map((kind) => discord.find((one) => one.kind === kind));
  const swapped = put(discord, { ...cpu, y: gpu.y }, "8x4");
  assert.deepEqual([at(swapped, "cpu"), at(swapped, "gpu")], [at(discord, "gpu"), at(discord, "cpu")]);
  for (const kind of ["voice", "memory", "cooling"]) assert.deepEqual(at(swapped, kind), at(discord, kind), kind);
  const voice = discord.find(({ kind }) => kind === "voice");
  const across = put(discord, { ...voice, x: 2 }, "8x4");
  assert.deepEqual(across.filter(({ kind }) => kind !== "voice").map(({ x, y }) => [x, y]), [[0, 0], [0, 1], [0, 2], [0, 3]], "the whole column goes to the other side");
  assert.deepEqual(at(step(discord, voice.id, [1, 0], "8x4"), "voice"), [2, 0, 6, 4], "one press goes as far as it has to");
  assert.equal(step(discord, voice.id, [-1, 0], "8x4"), undefined, "it is at the edge");
});
test("one that grows takes the room from its neighbours, and never more than they can spare", () => {
  const big = ready("big", "8x4"), cpu = big.find(({ kind }) => kind === "cpu");
  const wide = put(big, { ...cpu, w: 6 }, "8x4");
  right(wide, "8x4", "a wider CPU");
  assert.equal(wide.length, big.length);
  assert.equal(put(big, { ...cpu, w: 8, h: 4 }, "8x4"), undefined, "the whole page for one, while there are others");
  assert.deepEqual(put([cpu], { ...cpu, w: 99, h: 99, x: 5 }, "8x4"), [{ ...cpu, x: 0, y: 0, w: 8, h: 4 }]);
});
test("a new one finds room on a full page, until there is none", () => {
  for (const grid of GRIDS) for (const layout of LAYOUT_NAMES) {
    let widgets = ready(layout, grid), added = 0;
    for (;;) {
      const more = add(widgets, { id: nextId(widgets), kind: "reading", x: 0, y: 0, w: 2, h: 1 }, grid);
      if (!more) break;
      right(more, grid, `${layout} with ${++added} more`);
      assert.deepEqual(more.slice(0, widgets.length).map(({ kind }) => kind), widgets.map(({ kind }) => kind));
      widgets = more;
    }
    assert.ok(added >= 1, `${layout} on ${grid}`);
    assert.ok(widgets.length <= MOST.widgets);
  }
  const full = Array.from({ length: 32 }, (_, index) => ({ id: index + 1, kind: "reading", x: index % 8, y: Math.floor(index / 8), w: 1, h: 1 }));
  assert.equal(add(full, { id: 99, kind: "cpu", x: 0, y: 0, w: 2, h: 1 }, "8x4"), undefined);
});
test("a page from a file is put right, whatever is in it", () => {
  const broken = [
    { id: 1, kind: "cpu", x: -3, y: 99, w: 0, h: 1e9 }, { id: 1, kind: "gpu", x: 0, y: 0, w: 4, h: 2 }, { id: 2, kind: "gpu", x: 0, y: 0, w: 4, h: 2 },
    { id: 3, kind: "of tomorrow", x: 0, y: 0, w: 1, h: 1 }, { id: 4, kind: "toString", x: 0, y: 0, w: 1, h: 1 }, { id: 5, kind: "reading", x: NaN, y: undefined, w: null, h: "2" },
  ];
  const kept = mend(broken, "8x4");
  right(kept, "8x4", "mended");
  assert.deepEqual(kept.map(({ kind }) => kind), ["cpu", "gpu", "gpu", "reading"]);
  for (let seed = 1; seed <= 1500; seed++) {
    const { below, of } = chance(seed), grid = of(GRIDS);
    const any = Array.from({ length: below(40) }, () => ({ id: below(12), kind: of(KINDS), look: of([undefined, "graph", "?"]), x: below(20) - 4, y: below(20) - 4, w: below(14), h: below(10) }));
    right(mend(any, grid), grid, `file ${seed}`);
  }
  for (const grid of GRIDS) for (const layout of LAYOUT_NAMES) assert.deepEqual(mend(ready(layout, grid), grid), ready(layout, grid), "what is right stays as it is");
});
test("a page goes along to another screen", () => {
  for (let seed = 1; seed <= 1500; seed++) {
    const luck = chance(seed), from = luck.of(GRIDS), to = luck.of(GRIDS), before = made(luck, from), after = adapt(before, from, to);
    right(after, to, `from ${from}, page ${seed}`);
    if (from === to) assert.deepEqual(after, before);
    // As small as they can be, they leave a fifth of the other screen free.
    const least = before.map(leastOf).reduce((sum, [w, h]) => sum + w * h, 0), { columns, rows } = size(to);
    if (least <= 0.8 * columns * rows) assert.equal(after.length, before.length, `there is room for all of them: ${from} to ${to}, page ${seed}`);
  }
  const wide = adapt(ready("discord", "8x4"), "8x4", "12x6").find(({ kind }) => kind === "voice");
  assert.deepEqual([wide.x, wide.y, wide.w, wide.h], [0, 0, 9, 6], "as it is drawn for that screen");
});
