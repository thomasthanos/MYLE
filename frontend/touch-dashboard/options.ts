// What can be chosen on the dashboard. MYLE keeps it (backend/src/touch_dashboard/store.rs) and does not know what the words mean.
import type { Options } from "./api";
import { LAYOUT_NAMES, type Layout } from "./grid";

export type TextSize = "small" | "medium" | "large";
export const LAYOUT_LABELS: Record<Layout, string> = { discord: "Discord first", big: "Big CPU and GPU", readings: "Only readings" };
export const TEXT_SIZES: { value: TextSize; label: string }[] = [{ value: "small", label: "S" }, { value: "medium", label: "M" }, { value: "large", label: "L" }];
export const PACES = [{ value: 500, label: "0.5 s" }, { value: 1000, label: "1 s" }, { value: 2000, label: "2 s" }];
/** What shows of who writes to you. Whoever stands beside the screen reads it, too. */
export type Shows = "full" | "names" | "off";
export const SHOWS: { value: Shows; label: string }[] = [{ value: "full", label: "Full" }, { value: "names", label: "Names" }, { value: "off", label: "Off" }];
/** In percent. Darker, nobody would find the way back to it. */
export const DARKEST = 80;

export const DEFAULTS: Options = { layout: "discord", text: "medium", fahrenheit: false, bits: false, pace: 1000, dim: 0, card: null, keep: true, messages: "names" };
export const layoutOf = ({ layout }: Options): Layout => LAYOUT_NAMES.find((name) => name === layout) ?? "discord";
export const textOf = ({ text }: Options): TextSize => TEXT_SIZES.find(({ value }) => value === text)?.value ?? "medium";
export const showsOf = ({ messages }: Options): Shows => SHOWS.find(({ value }) => value === messages)?.value ?? "names";
