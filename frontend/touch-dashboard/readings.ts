// The readings in words: what they are called, their units, and why one is missing.
import { formatBytes } from "../lib/format";
import type { Device, Reading, Reason } from "./api";

const NONE = "–";
const MISSING: Record<Reason, string> = {
  waiting: "",
  disconnected: "Disconnected",
  notSupported: "Not supported",
  needsApproval: "Needs approval",
  asleep: "Asleep",
  driverMissing: "Driver missing",
  failed: "Not working",
};
const percent = (value: number) => `${Math.round(value)}%`;
const speed = (value: number) => `${formatBytes(value)}/s`;
/** In the order they are shown. */
const METRICS: Record<string, { label: string; text: (value: number) => string }> = {
  load: { label: "Load", text: percent },
  temperature: { label: "Temperature", text: (value) => `${Math.round(value)}°` },
  clock: { label: "Speed", text: (value) => `${(value / 1000).toFixed(1)} GHz` },
  power: { label: "Power", text: (value) => `${Math.round(value)} W` },
  fan: { label: "Fan", text: (value) => `${Math.round(value)} rpm` },
  used: { label: "Memory", text: formatBytes },
  read: { label: "Reads", text: speed },
  write: { label: "Writes", text: speed },
  down: { label: "Download", text: speed },
  up: { label: "Upload", text: speed },
  wear: { label: "Life used", text: percent },
};

/** Nobody has to know whether 80° is much: a word says it, by the temperature at which this device slows down or warns. */
export function warmth(degrees: number | undefined, limit: number | undefined): "" | "Cool" | "Warm" | "Hot" {
  if (degrees === undefined || limit === undefined) return "";
  return degrees >= limit - 10 ? "Hot" : degrees >= limit - 20 ? "Warm" : "Cool";
}
/** One number with its unit; a dash for one that is not known. */
export function text(device: Device | undefined, name: string): string {
  const value = device?.readings[name]?.value;
  if (value === undefined) return NONE;
  const [metric = ""] = name.split(".");
  const total = device?.readings.total?.value;
  const said = METRICS[metric]?.text(value) ?? NONE;
  return metric === "used" && total ? `${said} of ${formatBytes(total)}` : said;
}
/** The ones that are known, in one line. */
export function line(device: Device | undefined, names: string[]): string {
  return names.filter((name) => device?.readings[name]?.value !== undefined).map((name) => {
    const word = name === "temperature" ? warmth(device?.readings[name]?.value, device?.limit) : "";
    return `${text(device, name)} ${word}`.trim();
  }).join(" · ");
}
/** How full, in %: of what it can do, or of the room it has. */
export function level(device: Device | undefined): number | undefined {
  const { load, used, total } = device?.readings ?? {};
  if (load) return load.value;
  return used?.value !== undefined && total?.value ? (used.value / total.value) * 100 : undefined;
}

export interface Row {
  label: string;
  text: string;
  /** Beside the number, or in the place of it. */
  word: string;
  /** Not from just now. */
  old: boolean;
}
export interface Panel { id: string; title: string; detail: string; rows: Row[]; cores: number[] }

const row = (label: string, device: Device, name: string): Row => {
  const { value, state } = device.readings[name] as Reading;
  const word = state && state !== "stale" ? MISSING[state] : name === "temperature" ? warmth(value, device.limit) : "";
  return { label, text: text(device, name), word, old: state === "stale" };
};
/** The load of one core: they have a picture of their own. */
const isCore = (name: string) => name.startsWith("load.");
function rows(device: Device): Row[] {
  const names = Object.keys(device.readings).filter((name) => !isCore(name));
  const label = (metric: string, name: string) => {
    if (name === "clock.1") return "Fastest core";
    if (name === "used" && device.kind === "memory") return "In use";
    const fans = metric === "fan" && names.includes("fan.1");
    return `${METRICS[metric]?.label}${fans ? ` ${Number(name.split(".")[1] ?? 0) + 1}` : ""}`;
  };
  return Object.keys(METRICS).flatMap((metric) => names.filter((name) => name.split(".")[0] === metric).map((name) => row(label(metric, name), device, name)));
}
/** Everything there is, device by device. The volumes share one panel. */
export function panels(devices: Device[]): Panel[] {
  const volumes = devices.filter((device) => device.kind === "volume");
  const cores = (device: Device) => Object.entries(device.readings).filter(([name]) => isCore(name)).map(([, { value }]) => value ?? 0);
  const all = devices.filter((device) => device.kind !== "volume")
    .map((device): Panel => ({ id: device.id, title: device.name, detail: device.detail ?? "", rows: rows(device), cores: cores(device) }));
  if (volumes.length) {
    all.push({ id: "volumes", title: "Space", detail: "", cores: [], rows: volumes.map((volume) => row([volume.name, volume.detail].filter(Boolean).join(" "), volume, "used")) });
  }
  return all;
}
