// The readings in words: what they are called, their units, and why one is missing.
import { formatBytes } from "../lib/format";
import type { Device, Kind, Options, Reading, Reason } from "./api";
import { ceiling, type Extremes, type Scale } from "./graph";
import type { Sensor } from "./widgets";

export interface Units extends Pick<Options, "fahrenheit" | "bits"> {
  /** What the user calls the fans on the board, by their plugs. */
  fans?: Record<string, string>;
}
const NONE = "–";
const MISSING: Record<Reason, string> = {
  waiting: "",
  disconnected: "Disconnected",
  notSupported: "Not supported",
  needsApproval: "Needs approval",
  turnedOff: "Turned off",
  asleep: "Asleep",
  driverMissing: "Driver missing",
  failed: "Not working",
};
interface Metric {
  label: string;
  text: (value: number, units: Units) => string;
  /** Where a graph of it begins and ends. */
  scale: (seen: Extremes, units: Units) => Scale;
}
const percent = (value: number) => `${Math.round(value)}%`;
const upTo = (top: number) => () => ({ low: 0, top });
/** What moves only a little, or not at all, is to look like it: its scale ends at `least` or higher. */
const above = (least: number) => ({ highest }: Extremes) => ({ low: 0, top: Math.max(least, ceiling(highest)) });
/** Bits by thousands, as an internet provider counts, and bytes by 1024, as Windows does. */
const speed = (bytes: number, { bits }: Units) => (bits ? `${formatBytes(bytes * 8, 1000).replace("B", "b")}ps` : `${formatBytes(bytes)}/s`);
const flow = { text: speed, scale: ({ highest }: Extremes, { bits }: Units) => ({ low: 0, top: bits ? ceiling(Math.max(highest * 8, 9e6), 1000) / 8 : ceiling(Math.max(highest, 1e6), 1024) }) };
const degrees = (value: number, { fahrenheit }: Units) => `${Math.round(fahrenheit ? value * 1.8 + 32 : value)}°`;
/** In the order they are shown. */
const METRICS: Record<string, Metric> = {
  load: { label: "Load", text: percent, scale: upTo(100) },
  temperature: { label: "Temperature", text: degrees, scale: () => ({ low: 20, top: 100 }) },
  clock: { label: "Speed", text: (value) => `${(value / 1000).toFixed(value ? 1 : 0)} GHz`, scale: above(1000) },
  power: { label: "Power", text: (value) => `${Math.round(value)} W`, scale: above(50) },
  // Many cards stop theirs while they are cool. A number would look like a mistake.
  fan: { label: "Fan", text: (value) => (value < 1 ? "Off" : `${Math.round(value)} rpm`), scale: above(1000) },
  used: { label: "Memory", text: (value) => formatBytes(value), scale: above(1024 ** 3) },
  read: { label: "Reads", ...flow },
  write: { label: "Writes", ...flow },
  down: { label: "Download", ...flow },
  up: { label: "Upload", ...flow },
  wear: { label: "Life used", text: percent, scale: upTo(100) },
};
/** "fan.1" is a fan. */
const metric = (name: string): Metric | undefined => METRICS[name.split(".")[0]!];
/** What the chip on an MSI board measures, place by place. The plugs for fans are printed on the board itself. */
const PLUGS = ["CPU_FAN1", "PUMP_FAN1", "SYS_FAN1", "SYS_FAN2", "SYS_FAN3", "SYS_FAN4", "SYS_FAN5", "SYS_FAN6"];
const PLUGGED = ["CPU fan", "Pump", "System fan 1", "System fan 2", "System fan 3", "System fan 4", "System fan 5", "System fan 6"];
const MEASURED = ["Processor", "System", "VRM", "Chipset", "CPU socket", "PCIe slot", "M.2 slot"];
/** The slots for memory, as they are printed beside them. */
const SLOTS = ["A1", "A2", "B1", "B2"];
/** What is printed beside the plug of a fan, and what a fan there is for. */
export const plug = (number: number): { print: string; name: string } => ({ print: PLUGS[number - 1] ?? `FAN${number}`, name: PLUGGED[number - 1] ?? `Fan ${number}` });
/** What a reading of the board is called: a fan as the user calls it. */
export function onBoard(name: string, { fans }: Units): string {
  const [what, part = "0"] = name.split("."), number = Number(part);
  return what === "fan" ? fans?.[part] ?? plug(number).name : MEASURED[number - 1] ?? `Sensor ${number}`;
}

/** Nobody has to know whether 80° is much: a word says it, by the temperature at which this device slows down or warns. */
export function warmth(value: number | undefined, limit: number | undefined): "" | "Cool" | "Warm" | "Hot" {
  if (value === undefined || limit === undefined) return "";
  return value >= limit - 10 ? "Hot" : value >= limit - 20 ? "Warm" : "Cool";
}
/** Any value of it with its unit, whether it is from now or from a graph. */
export const say = (name: string, value: number, units: Units): string => metric(name)?.text(value, units) ?? NONE;
export function scale(device: Device | undefined, name: string, seen: Extremes, units: Units): Scale {
  const total = device?.readings.total?.value;
  return name === "used" && total ? { low: 0, top: total } : metric(name)?.scale(seen, units) ?? { low: 0, top: 1 };
}

/** One reading as it is shown. */
export interface Fact {
  /** Which one it is. */
  sensor?: Sensor;
  label: string;
  /** A dash for one that is not known. */
  text: string;
  /** Beside the number, or in the place of it. */
  word: string;
  /** Not from just now. */
  old: boolean;
  /** How full it is, in percent, where that says something. */
  level?: number;
}
export function fact(device: Device | undefined, name: string, units: Units, label = metric(name)?.label ?? name): Fact {
  const { value, state }: Reading = device?.readings[name] ?? { state: "waiting" };
  const total = device?.readings.total?.value;
  const missing = state && state !== "stale";
  const word = missing ? MISSING[state] : name === "temperature" ? warmth(value, device?.limit) : "";
  const one: Fact = { sensor: device && sensorOf(device, name), label, text: value === undefined ? NONE : say(name, value, units), word, old: state === "stale" };
  if (value !== undefined && name === "used" && total) return { ...one, text: share(value, total), level: (value / total) * 100 };
  return value !== undefined && name === "load" ? { ...one, level: value } : one;
}
/** "18.6 / 31.8 GB": one unit is enough where both have it. */
function share(used: number, total: number): string {
  const [amount, unit] = formatBytes(used).split(" "), whole = formatBytes(total);
  return whole.endsWith(` ${unit}`) ? `${amount} / ${whole}` : `${amount} ${unit} / ${whole}`;
}
export const known = (device: Device | undefined, name: string): boolean => device?.readings[name]?.value !== undefined;
/** Why there is no temperature of the processor, which only an administrator gets. Not for a reason that is over in a moment. */
export function withheld(devices: Device[]): Reason | undefined {
  const state = main(devices, "cpu")?.readings.temperature?.state;
  return (["needsApproval", "turnedOff", "driverMissing", "notSupported"] as const).find((reason) => reason === state);
}

/** The one that stands for its kind; the graphics card can be chosen. */
export function main(devices: Device[], kind: Kind, chosen: string | null = null): Device | undefined {
  const own = devices.filter((device) => device.kind === kind);
  return own.find((device) => kind === "gpu" && device.id === chosen) ?? own.find((device) => device.main);
}
/** The device that a reading is of, if it is there. */
export const deviceOf = ({ kind, device }: Sensor, devices: Device[], chosen: string | null = null): Device | undefined =>
  device ? devices.find((one) => one.kind === kind && one.id === device) : main(devices, kind, chosen);
const sensorOf = ({ kind, id, main }: Device, metric: string): Sensor => ({ kind, ...(main ? {} : { device: id }), metric });
/** A drive by its letters, which is how people know it, or by what is left of its name without the maker and the size. */
export const called = ({ detail, name }: Device): string => detail || name.replace(/\b(Samsung|SSD|NVMe|[\d.]+ ?[GT]B)\b/g, "").trim().replace(/\s+/g, " ") || name;
/** What a reading is called where it stands alone: "GPU temperature", "C: reads". */
export function titled(device: Device, name: string, units: Units): string {
  const [what = "", part] = name.split("."), label = (METRICS[what]?.label ?? what).toLowerCase(), of = (short: string) => `${device.main ? short : device.name} ${label}`;
  switch (device.kind) {
    case "board": return onBoard(name, units);
    case "cpu": return name === "temperature.1" ? "Hottest core" : name === "clock.1" ? "Fastest core" : of("CPU");
    case "gpu": return what === "used" ? (device.main ? "VRAM" : `${device.name} memory`) : `${of("GPU")}${part ? ` ${Number(part) + 1}` : ""}`;
    case "memory": return what === "used" ? "RAM" : part ? `RAM ${SLOTS[Number(part) - 1] ?? part}` : "RAM temperature";
    case "volume": return `${device.name} space`;
    case "network": return device.main ? METRICS[what]?.label ?? what : `${device.name} ${label}`;
    default: return `${called(device)} ${what === "load" ? "busy" : label}`;
  }
}

export interface Panel { id: string; title: string; detail: string; rows: Fact[]; cores: number[] }
/** The load of one core: they have a picture of their own. */
const isCore = (name: string) => name.startsWith("load.");
function rows(device: Device, units: Units): Fact[] {
  // Why there is no temperature is said once, and not for the hottest core as well.
  const names = Object.keys(device.readings).filter((name) => !isCore(name) && (!name.startsWith("temperature.") || known(device, name)));
  const label = (key: string, name: string) => {
    if (device.kind === "board") return onBoard(name, units);
    if (name === "clock.1") return "Fastest core";
    if (key === "temperature" && name !== key) return device.kind === "memory" ? `Slot ${SLOTS[Number(name.split(".")[1]) - 1] ?? name.split(".")[1]}` : "Hottest core";
    if (name === "used" && device.kind === "memory") return "In use";
    const fans = key === "fan" && names.includes("fan.1");
    return `${METRICS[key]?.label}${fans ? ` ${Number(name.split(".")[1] ?? 0) + 1}` : ""}`;
  };
  return Object.keys(METRICS).flatMap((key) => names.filter((name) => name.split(".")[0] === key).map((name) => fact(device, name, units, label(key, name))));
}
/** Everything there is, device by device. The volumes share one panel. */
export function panels(devices: Device[], units: Units): Panel[] {
  const volumes = devices.filter((device) => device.kind === "volume");
  const cores = (device: Device) => Object.entries(device.readings).filter(([name]) => isCore(name)).map(([, { value }]) => value ?? 0);
  const all = devices.filter((device) => device.kind !== "volume")
    .map((device): Panel => ({ id: device.id, title: device.name, detail: device.detail ?? "", rows: rows(device, units), cores: cores(device) }));
  if (volumes.length) {
    all.push({ id: "volumes", title: "Space", detail: "", cores: [], rows: volumes.map((volume) => fact(volume, "used", units, [volume.name, volume.detail].filter(Boolean).join(" "))) });
  }
  return all;
}
