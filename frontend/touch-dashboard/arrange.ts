// Where the cards of a page are. Whatever is moved, added or read from a file: every card is inside the grid, none is on top of another, and none gets lost while there is room for it.
import { size, type Grid } from "./grid";
import { isKind, leastOf, MOST, nextId, type Cells, type Widget } from "./widgets";

/** Places tried until it is given up. Enough for a full page, and not felt under a finger. */
const TRIES = 20_000;

const meet = (one: Cells, other: Cells) => one.x < other.x + other.w && other.x < one.x + one.w && one.y < other.y + other.h && other.y < one.y + one.h;
const area = ({ w, h }: Cells) => w * h;
const largestFirst = (widgets: Widget[]) => [...widgets].sort((one, other) => area(other) - area(one));
const between = (value: number, least: number, most: number) => Math.min(most, Math.max(least, Number.isFinite(value) ? Math.round(value) : least));

/** Not smaller than it can be, and inside. */
function inside(widget: Widget, grid: Grid): Widget {
  const { columns, rows } = size(grid), [narrow, low] = leastOf(widget);
  const w = between(widget.w, Math.min(narrow, columns), columns), h = between(widget.h, Math.min(low, rows), rows);
  return { ...widget, w, h, x: between(widget.x, 0, columns - w), y: between(widget.y, 0, rows - h) };
}
/** Every place of its size, the nearest to where it is first. */
function spots<Any extends Cells>(widget: Any, grid: Grid): Any[] {
  const { columns, rows } = size(grid), { x, y, w, h } = widget, found: Any[] = [];
  for (let row = 0; row + h <= rows; row++) for (let column = 0; column + w <= columns; column++) found.push({ ...widget, x: column, y: row });
  const far = (one: Cells) => (one.x - x) ** 2 + (one.y - y) ** 2;
  return found.sort((one, other) => far(one) - far(other));
}
/** A place for each of `loose` around those that stay, as near as it goes. None: there is no way, or it takes too long to find. */
function settle(stay: Widget[], loose: Widget[], grid: Grid, tries = { left: TRIES }): Widget[] | undefined {
  const [next, ...rest] = loose;
  if (!next) return stay;
  for (const spot of spots(next, grid)) {
    if (--tries.left < 0) return undefined;
    if (stay.some((other) => meet(other, spot))) continue;
    const all = settle([...stay, spot], rest, grid, tries);
    if (all) return all;
  }
  return undefined;
}
function fit(stay: Widget[], loose: Widget[], grid: Grid): Widget[] | undefined {
  const { columns, rows } = size(grid), cells = [...stay, ...loose].reduce((sum, widget) => sum + area(widget), 0);
  return cells > columns * rows ? undefined : settle(stay, largestFirst(loose), grid);
}
/** One of them a step smaller: the largest that can be, and of its two sides the one with more to spare. Those in the way come first. */
function smaller(widgets: Widget[], inTheWay: Widget[] = []): Widget[] | undefined {
  const spare = (widget: Widget) => { const [w, h] = leastOf(widget); return [1 - w / widget.w, 1 - h / widget.h] as const; };
  const one = [...largestFirst(inTheWay), ...largestFirst(widgets)].find((widget) => Math.max(...spare(widget)) > 0);
  if (!one) return undefined;
  const [width, height] = spare(one), less = width > height ? { w: one.w - 1 } : { h: one.h - 1 };
  return widgets.map((widget) => (widget.id === one.id ? { ...widget, ...less } : widget));
}
/** In the order they had. */
const ordered = (widgets: Widget[], before: Widget[]) => before.map(({ id }) => widgets.find((widget) => widget.id === id)!);

/** One of them where it is to be, and as large. The others make room: first those in its way, then all, and at last they become smaller. None: it cannot be. */
export function put(widgets: Widget[], wanted: Widget, grid: Grid): Widget[] | undefined {
  const one = inside(wanted, grid);
  for (let others: Widget[] | undefined = widgets.filter(({ id }) => id !== one.id); others;) {
    const inTheWay = others.filter((other) => meet(one, other)), stay = others.filter((other) => !meet(one, other));
    const found = fit([one, ...stay], inTheWay, grid) ?? fit([one], others, grid);
    if (found) return ordered(found, widgets);
    others = smaller(others, inTheWay);
  }
  return undefined;
}
/** A new one, where there is room, or the others make some. */
export function add(widgets: Widget[], fresh: Widget, grid: Grid): Widget[] | undefined {
  if (widgets.length >= MOST.widgets) return undefined;
  const first = inside({ ...fresh, x: 0, y: 0 }, grid), [w, h] = leastOf(fresh), small = inside({ ...first, w, h }, grid);
  for (const one of [first, small]) {
    const free = spots(one, grid).sort((here, there) => here.y - there.y || here.x - there.x).find((spot) => !widgets.some((other) => meet(other, spot)));
    if (free) return [...widgets, free];
  }
  for (let others: Widget[] | undefined = widgets; others; others = smaller(others)) {
    const found = fit([], [...others, small], grid);
    if (found) return ordered(found, [...widgets, small]);
  }
  return undefined;
}
/** The next place in that direction where it can be. */
export function step(widgets: Widget[], id: number, [across, down]: [number, number], grid: Grid): Widget[] | undefined {
  const one = widgets.find((widget) => widget.id === id), { columns, rows } = size(grid);
  if (!one) return undefined;
  for (let far = 1; ; far++) {
    const to = { ...one, x: one.x + across * far, y: one.y + down * far };
    if (to.x < 0 || to.y < 0 || to.x + to.w > columns || to.y + to.h > rows) return undefined;
    const found = put(widgets, to, grid);
    if (found) return found;
  }
}
/** What comes from a file, or was made for another grid: what does not fit gets another place, or a smaller size. Where there is none left, the others make some. */
export function mend(widgets: Widget[], grid: Grid): Widget[] {
  let kept: Widget[] = [];
  const late: Widget[] = [];
  for (const given of widgets.filter(({ kind }) => isKind(kind)).slice(0, MOST.widgets)) {
    const own = [...kept, ...late].some(({ id }) => id === given.id) ? { ...given, id: nextId([...widgets, ...kept, ...late]) } : given;
    const one = inside(own, grid), [w, h] = leastOf(one);
    const free = [one, inside({ ...one, w, h }, grid)].flatMap((size) => spots(size, grid)).find((spot) => !kept.some((other) => meet(other, spot)));
    if (free) kept.push(free);
    else late.push(one);
  }
  for (const one of late) kept = add(kept, one, grid) ?? kept;
  return kept;
}
/** A page that was made on one grid, on another: every edge moves as far as the grid grows. */
export function adapt(widgets: Widget[], from: Grid, to: Grid): Widget[] {
  const before = size(from), after = size(to);
  const across = (at: number) => Math.round((at * after.columns) / before.columns), down = (at: number) => Math.round((at * after.rows) / before.rows);
  return mend(widgets.map((widget) => {
    const x = across(widget.x), y = down(widget.y);
    return { ...widget, x, y, w: across(widget.x + widget.w) - x, h: down(widget.y + widget.h) - y };
  }), to);
}
