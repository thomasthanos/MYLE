// When a card takes on the colours of warm and of hot by itself: from the limits that the user gave it. Only its colour: nothing sounds, and nothing opens over the game.
import type { Device } from "./api";
import type { Choice } from "./cards";
import { deviceOf, main } from "./readings";
import type { Widget } from "./widgets";

/** 0: nothing. 1: past the first limit. 2: past the second. */
export type Level = 0 | 1 | 2;
export interface Range { least: number; most: number; step: number; usual: [number, number] }
/** So much of a limit a reading has to come back before the colour goes: on the edge it would flicker. */
const BACK = 0.04;
/** What limits make sense, by metric. A fan is to be looked after when it is slow, so its second limit is the lower one. Of memory and drives it is the percent in use. */
const RANGES: Record<string, Range> = {
  temperature: { least: 30, most: 110, step: 5, usual: [80, 90] },
  load: { least: 5, most: 100, step: 5, usual: [80, 95] },
  used: { least: 5, most: 100, step: 5, usual: [80, 90] },
  power: { least: 10, most: 600, step: 10, usual: [150, 250] },
  fan: { least: 0, most: 5000, step: 100, usual: [600, 300] },
};
/** Which metric the limits of a card are about. None: it has none. */
export function watches({ kind, sensors }: Widget): string | undefined {
  const metric = kind === "reading" ? sensors?.[0]?.metric.split(".")[0] : { cpu: "temperature", gpu: "temperature", drives: "temperature", memory: "used" }[kind as string];
  return metric !== undefined && metric in RANGES ? metric : undefined;
}
export const rangeOf = (widget: Widget): Range | undefined => RANGES[watches(widget) ?? ""];
/** What is held against them: of several drives, the hottest. */
export function watched(widget: Widget, devices: Device[], { card }: Choice): number | undefined {
  const { kind, sensors = [] } = widget, metric = watches(widget);
  if (!metric) return undefined;
  const value = (device: Device | undefined, name = metric) => {
    const { value, state } = device?.readings[name] ?? {}, total = device?.readings.total?.value;
    return value === undefined || (state && state !== "stale") ? undefined : metric === "used" && total ? (value / total) * 100 : value;
  };
  if (kind === "drives") {
    const all = devices.filter((device) => device.kind === "disk").flatMap((drive) => value(drive) ?? []);
    return all.length ? Math.max(...all) : undefined;
  }
  const [first] = sensors;
  return first ? value(deviceOf(first, devices, card), kind === "reading" ? first.metric : metric) : value(main(devices, kind as "cpu" | "gpu" | "memory", card));
}
/** `before`: what it was until now. With the second limit below the first, it is about too little. */
export function level(value: number | undefined, [first, second]: [number, number], before: Level): Level {
  if (value === undefined) return 0;
  const past = (limit: number, was: boolean) => {
    const back = was ? Math.abs(limit) * BACK : 0;
    return second < first ? value <= limit + back : value >= limit - back;
  };
  return past(second, before === 2) ? 2 : past(first, before > 0) ? 1 : 0;
}
