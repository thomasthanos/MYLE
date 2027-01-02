// What can stand on a page of the dashboard, and what can be chosen for it. MYLE keeps it as it is (backend/src/touch_dashboard/model.rs).
import type { Kind } from "./api";
import type { Grid, Part } from "./grid";

export type WidgetKind = Part | "reading" | "media" | "clock";
/** One reading: of the device that stands for its kind, or of a certain one. */
export interface Sensor { kind: Kind; device?: string; metric: string }
export type Look = "number" | "bar" | "graph";
/** They are told from each other, and from those for warm, for hot and for somebody who speaks, also by whoever sees colours another way. */
export type Colour = "blue" | "cyan" | "pink";
/** In cells, counted from 0. */
export interface Cells { x: number; y: number; w: number; h: number }
export interface Widget extends Cells {
  id: number;
  kind: WidgetKind;
  /** What a reading shows. For a card, the device it is about, where that is not the one that stands for its kind. */
  sensors?: Sensor[];
  /** Lines of a card that are not wanted. */
  hidden?: Sensor[];
  look?: Look;
  /** How far back a graph goes. */
  minutes?: number;
  colour?: Colour;
  /** Where it takes on the colours of warm and of hot. With the second one below the first it warns of too little. */
  warn?: [number, number];
}
/** `ready`: the ready layout it began as. `own`: what was made of it, for each grid that it was made on. */
export interface Page { id: number; name: string; ready: string; own: Partial<Record<Grid, Widget[]>> }
/** One that Steam knows by its number, or a program by its file name. */
export interface Game { steam?: number; program?: string; name: string }
/** `when`: the games that bring it up by themselves. */
export interface Profile { id: number; name: string; when: Game[]; pages: Page[] }
/** When a profile is shown. */
export const inWords = (when: Game[]): string => (!when.length ? "When you choose it" : when.length === 1 ? `With ${when[0]!.name}` : `With ${when.length} games`);

type Size = [w: number, h: number];
const CARD: Size[] = [[2, 1], [2, 2], [4, 2]];
const SIZES: Record<WidgetKind, Size[]> = { voice: [[4, 2], [6, 4], [8, 4]], cpu: CARD, gpu: CARD, memory: CARD, drives: CARD, network: CARD, cooling: CARD, reading: [[1, 1], [2, 1], [2, 2]], media: CARD, clock: CARD };
export const NAMES: Record<WidgetKind, string> = { voice: "Discord", cpu: "CPU", gpu: "GPU", memory: "Memory", drives: "Drives", network: "Network", cooling: "Cooling", reading: "Reading", media: "Media", clock: "Clock" };
export const COLOURS: Colour[] = ["blue", "cyan", "pink"];
/** Small, medium and large. A graph needs the room of a card. */
export const sizesOf = ({ kind, look }: Pick<Widget, "kind" | "look">): Size[] => (kind === "reading" && look === "graph" ? CARD : SIZES[kind]);
/** Smaller than this it would say nothing. In a single row Discord is you and your two buttons, and a clock fits anywhere. */
export const leastOf = (widget: Pick<Widget, "kind" | "look">): Size => (widget.kind === "voice" ? [4, 1] : widget.kind === "clock" ? [1, 1] : sizesOf(widget)[0]!);
export const isKind = (kind: string): kind is WidgetKind => Object.hasOwn(SIZES, kind);

/** More would not be found again with a finger. */
export const MOST = { pages: 4, widgets: 24, sensors: 3, name: 24 };
export const sameSensor = (one: Sensor, other: Sensor): boolean => one.kind === other.kind && one.metric === other.metric && (one.device ?? "") === (other.device ?? "");
/** A number that none of them has. */
export const nextId = (taken: { id: number }[]): number => 1 + Math.max(0, ...taken.map(({ id }) => id));
