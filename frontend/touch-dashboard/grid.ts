// Five grids, for screens from 800 × 480 up, and three ready layouts drawn for each of them. What is made of them by hand: arrange.ts.
import type { Widget } from "./widgets";

export type Part = "voice" | "cpu" | "gpu" | "memory" | "drives" | "network" | "cooling";
/** Columns by rows. */
export type Grid = "12x6" | "10x6" | "8x4" | "6x3" | "4x8";
export type Layout = "discord" | "big" | "readings";

/** A smaller cell could not hold a number that is read at a glance. */
export const LEAST_CELL = 104;
/** Between two cards and around them, and the height of the bar: --gap and --touch in scale.css. */
export const GAP = 12;
export const BAR = 56;

const LETTERS: Record<string, Part> = { v: "voice", c: "cpu", g: "gpu", m: "memory", d: "drives", n: "network", k: "cooling" };
/** Pictures: each letter is a cell, and the cells of one letter are one card. */
const LAYOUTS: Record<Layout, Record<Grid, string>> = {
  discord: {
    "12x6": "vvvvvvvvvccc vvvvvvvvvccc vvvvvvvvvggg vvvvvvvvvggg vvvvvvvvvmmm vvvvvvvvvkkk",
    "10x6": "vvvvvvvccc vvvvvvvccc vvvvvvvggg vvvvvvvggg vvvvvvvmmm vvvvvvvkkk",
    "8x4": "vvvvvvcc vvvvvvgg vvvvvvmm vvvvvvkk",
    "6x3": "vvvvcc vvvvgg vvvvmm",
    "4x8": "vvvv vvvv vvvv vvvv vvvv ccgg ccgg mmkk",
  },
  big: {
    "12x6": "ccccccgggggg ccccccgggggg ccccccgggggg vvvvvvmmmddd vvvvvvmmmddd vvvvvvnnnkkk",
    "10x6": "cccccggggg cccccggggg cccccggggg vvvvvvmmdd vvvvvvmmdd vvvvvvnnkk",
    "8x4": "ccccgggg ccccgggg vvvvmmdd vvvvnnkk",
    "6x3": "cccggg cccggg vvvvmm",
    "4x8": "cccc cccc gggg gggg vvvv vvvv vvvv mmkk",
  },
  readings: {
    "12x6": "ccccccgggggg ccccccgggggg ccccccgggggg mmmdddnnnkkk mmmdddnnnkkk mmmdddnnnkkk",
    "10x6": "cccccggggg cccccggggg cccccggggg mmmdddnnkk mmmdddnnkk mmmdddnnkk",
    "8x4": "ccccgggg ccccgggg mmddnnkk mmddnnkk",
    "6x3": "cccggg cccggg mmddnn",
    "4x8": "cccc cccc gggg gggg mmdd mmdd nnkk nnkk",
  },
};
export const GRIDS = Object.keys(LAYOUTS.discord) as Grid[];
export const LAYOUT_NAMES = Object.keys(LAYOUTS) as Layout[];

export function size(grid: Grid): { columns: number; rows: number } {
  const [columns = 1, rows = 1] = grid.split("x").map(Number);
  return { columns, rows };
}
/** How large one cell is in a window of this size. */
export function cell(grid: Grid, width: number, height: number): { width: number; height: number } {
  const { columns, rows } = size(grid);
  return { width: (width - GAP * (columns + 1)) / columns, height: (height - BAR - GAP * (rows + 2)) / rows };
}
/** The one with the most cells that are large enough. Where none has them, the one with the fewest. */
export function gridFor(width: number, height: number): Grid {
  const upright = height > width;
  const candidates = GRIDS.filter((grid) => size(grid).rows > size(grid).columns === upright);
  const fits = (grid: Grid) => Math.min(cell(grid, width, height).width, cell(grid, width, height).height) >= LEAST_CELL;
  return candidates.find(fits) ?? candidates.at(-1) ?? "6x3";
}
/** On a large screen the letters grow with the cells. */
export function enlarged(grid: Grid, width: number, height: number): number {
  const one = cell(grid, width, height);
  return Math.min(1.5, Math.max(1, Math.min(one.width / 114, one.height / 118)));
}
/** The cards of a ready layout, each of them once. */
export function ready(layout: Layout, grid: Grid): Widget[] {
  const found = new Map<string, Widget>();
  LAYOUTS[layout][grid].split(" ").forEach((row, y) => [...row].forEach((letter, x) => {
    const card = found.get(letter);
    if (!card) found.set(letter, { id: found.size + 1, kind: LETTERS[letter]!, x, y, w: 1, h: 1 });
    else Object.assign(card, { w: Math.max(card.w, x - card.x + 1), h: y - card.y + 1 });
  }));
  return [...found.values()];
}
