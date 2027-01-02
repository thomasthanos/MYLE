// What each card says, from the readings of the PC.
import { formatBytes } from "../lib/format";
import { watches, type Level } from "./alarm";
import type { Device, Kind } from "./api";
import { called, deviceOf, fact, known, main, onBoard, titled, type Fact, type Units } from "./readings";
import { sameSensor, type Sensor, type Widget, type WidgetKind } from "./widgets";

/** The five minutes of one reading. */
export interface Series { label: string; device: Device; metric: string }
export interface Card {
  title: string;
  /** The device it is about, where it is only one. */
  detail: string;
  /** The number that counts, and one beside it. A card without them is a list. */
  big?: Fact;
  beside?: Fact;
  rows: Fact[];
  /** The first one is on the card. All of them are there when it is opened. */
  graphs: Series[];
}
export interface Choice extends Units { card: string | null }

/** Which parts of the PC a card is about, and MYLE therefore reads. */
const READS: Record<Exclude<WidgetKind, "reading">, Kind[]> = {
  // Its place shows the processor and the graphics card while there is no Discord.
  voice: ["cpu", "gpu"],
  cpu: ["cpu"],
  gpu: ["gpu"],
  memory: ["memory", "gpu"],
  drives: ["disk"],
  network: ["network"],
  cooling: ["board", "disk", "gpu", "memory"],
  media: [],
  clock: [],
};
export const readBy = (widgets: Pick<Widget, "kind" | "sensors">[]): Kind[] =>
  [...new Set(widgets.flatMap(({ kind, sensors = [] }) => (kind === "reading" ? sensors.map((sensor) => sensor.kind) : READS[kind])))].sort();

/** With the lines that are wanted. `level`: how far it is past the user's own limits, which then say what is warm. */
export function card(widget: Widget, devices: Device[], choice: Choice, level?: Level): Card {
  const all = whole(widget, devices, choice), { hidden = [] } = widget;
  const own = (one?: Fact) => one && one.text !== "–" && widget.warn && level !== undefined && watches(widget) === "temperature" ? { ...one, word: ["Cool", "Warm", "Hot"][level]! } : one;
  return {
    ...all, rows: all.rows.filter(({ sensor }) => !sensor || !hidden.some((one) => sameSensor(one, sensor))),
    ...(widget.kind === "reading" ? { big: own(all.big) } : all.beside?.sensor?.metric === "temperature" ? { beside: own(all.beside) } : {}),
  };
}
/** With every line that there is. */
export function whole({ kind: part, sensors = [] }: Widget, devices: Device[], choice: Choice): Card {
  // A card can be about another device than the one that stands for its kind.
  const one = (kind: Kind) => { const own = sensors.find((sensor) => sensor.kind === kind); return own ? deviceOf(own, devices, choice.card) : main(devices, kind, choice.card); };
  const say = (device: Device | undefined, metric: string, label?: string) => fact(device, metric, choice, label);
  const series = (device: Device | undefined, metric: string, label: string): Series[] => (device && known(device, metric) ? [{ label, device, metric }] : []);
  const all = (device: Device | undefined, metrics: [string, string][]) => metrics.flatMap(([metric, label]) => series(device, metric, label));
  /** Beside the load is the temperature, or the power, which says as much. With neither there is room for why the load is missing. */
  const chip = (title: string, device: Device | undefined, rest: string[], graphs: [string, string][]): Card => {
    const big = say(device, "load"), [beside, ...rows] = ["temperature", "power", ...rest].filter((metric) => (metric === "fan" ? (device?.readings.fan?.value ?? 0) >= 1 : known(device, metric)));
    return {
      // Of two graphics cards, the one that does not stand for its kind says its name.
      title: device && !device.main ? device.name : title, detail: device?.name ?? "", big,
      beside: beside ? say(device, beside) : { ...big, text: "" },
      rows: rows.map((metric) => say(device, metric)),
      graphs: all(device, graphs).slice(0, 3),
    };
  };
  switch (part) {
    case "reading": return reading(sensors, devices, choice);
    case "cpu":
      return chip("CPU", one("cpu"), ["clock"], [["load", "Load"], ["temperature", "Temperature"], ["power", "Power"], ["clock", "Speed"]]);
    case "gpu":
      return chip("GPU", one("gpu"), ["fan"], [["load", "Load"], ["temperature", "Temperature"], ["power", "Power"], ["clock", "Speed"]]);
    case "memory": {
      const ram = one("memory"), vram = one("gpu");
      return { title: "Memory", detail: "", rows: [say(ram, "used", "RAM"), say(vram, "used", "VRAM")], graphs: [...series(ram, "used", "RAM"), ...series(vram, "used", "VRAM")] };
    }
    case "drives": {
      // The ones with letters first: those are the ones people know.
      const drives = devices.filter((device) => device.kind === "disk").sort((one, other) => Number(!one.detail) - Number(!other.detail));
      return {
        title: "Drives", detail: "",
        rows: drives.map((drive) => say(drive, "temperature", called(drive))),
        graphs: drives.flatMap((drive) => series(drive, "load", `${called(drive)} busy`)).slice(0, 3),
      };
    }
    case "network": {
      const net = one("network");
      return { title: "Network", detail: net?.name ?? "", rows: [say(net, "down"), say(net, "up")], graphs: all(net, [["down", "Download"], ["up", "Upload"]]) };
    }
    case "cooling": {
      const drive = one("disk"), gpu = one("gpu"), board = one("board"), ram = one("memory");
      // By their plugs, which is how much they count: the processor's is the first.
      const fans = Object.keys(board?.readings ?? {}).filter((name) => name.startsWith("fan.") && known(board, name)).map((name): [string, string] => [name, onBoard(name, choice)]);
      const [first, ...others] = fans.map(([name, label]) => say(board, name, label));
      return {
        title: "Cooling", detail: "",
        rows: [
          ...(first ? [first] : []), say(drive, "temperature", "SSD"), ...others, say(gpu, "fan", "GPU fan"),
          ...(known(board, "temperature.2") ? [say(board, "temperature.2", "System")] : []), ...(known(ram, "temperature") ? [say(ram, "temperature", "RAM")] : []),
        ],
        graphs: [...all(board, fans.slice(0, 2)), ...series(drive, "temperature", "SSD"), ...all(gpu, [["fan", "GPU fan"], ["temperature", "GPU"]])].slice(0, 3),
      };
    }
    default: return { title: "", detail: "", rows: [], graphs: [] };
  }
}
/** What the user has picked: one number, or up to three graphs. */
function reading(sensors: Sensor[], devices: Device[], choice: Choice): Card {
  const shown = sensors.map((sensor) => {
    const device = deviceOf(sensor, devices, choice.card), label = device ? titled(device, sensor.metric, choice) : "";
    // One that was certain, and is gone.
    const one = device || !sensor.device || !devices.length ? alone(fact(device, sensor.metric, choice, label), device) : { label: "Reading", text: "–", word: "Disconnected", old: false };
    return { one, graph: device && known(device, sensor.metric) ? [{ label, device, metric: sensor.metric }] : [] };
  });
  return { title: shown[0]?.one.label ?? "Reading", detail: "", big: shown[0]?.one, rows: shown.map(({ one }) => one), graphs: shown.flatMap(({ graph }) => graph) };
}
/** "18.6 GB", and under it "of 31.8 GB": by itself it is written large. */
function alone(one: Fact, device: Device | undefined): Fact {
  const { used, total } = device?.readings ?? {};
  return one.level !== undefined && one.sensor?.metric === "used" && used?.value !== undefined ? { ...one, text: formatBytes(used.value), word: `of ${formatBytes(total!.value!)}` } : one;
}
/** What stands in the place of Discord while there is none: graphs that no card beside it has. */
export function instead(widgets: Widget[], devices: Device[], { card }: Choice): Series[] {
  const cpu = main(devices, "cpu"), gpu = main(devices, "gpu", card), network = main(devices, "network");
  const there = widgets.some(({ kind, h }) => (kind === "cpu" || kind === "gpu") && h > 1);
  const wanted: [Device | undefined, string][] = there ? [[gpu, "temperature"], [network, "down"]] : [[cpu, "load"], [gpu, "load"]];
  return wanted.flatMap(([device, metric]) => (device && known(device, metric) ? [{ label: titled(device, metric, {} as Units), device, metric }] : []));
}
