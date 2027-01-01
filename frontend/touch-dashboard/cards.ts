// What each card says, from the readings of the PC.
import type { Device, Kind } from "./api";
import type { Layout, Part } from "./grid";
import { fact, known, main, onBoard, type Fact, type Units } from "./readings";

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
export const READS: Record<Part, Kind[]> = {
  // Its place shows the processor and the graphics card while there is no Discord.
  voice: ["cpu", "gpu"],
  cpu: ["cpu"],
  gpu: ["gpu"],
  memory: ["memory", "gpu"],
  drives: ["disk"],
  network: ["network"],
  cooling: ["board", "disk", "gpu", "memory"],
};
export const readBy = (parts: Part[]): Kind[] => [...new Set(parts.flatMap((part) => READS[part]))];

export function card(part: Exclude<Part, "voice">, devices: Device[], choice: Choice): Card {
  const one = (kind: Kind) => main(devices, kind, choice.card);
  const say = (device: Device | undefined, metric: string, label?: string) => fact(device, metric, choice, label);
  const series = (device: Device | undefined, metric: string, label: string): Series[] => (device && known(device, metric) ? [{ label, device, metric }] : []);
  const all = (device: Device | undefined, metrics: [string, string][]) => metrics.flatMap(([metric, label]) => series(device, metric, label));
  /** Beside the load is the temperature, or the power, which says as much. With neither there is room for why the load is missing. */
  const chip = (title: string, device: Device | undefined, rest: string[], graphs: [string, string][]): Card => {
    const big = say(device, "load"), [beside, ...rows] = ["temperature", "power", ...rest].filter((metric) => (metric === "fan" ? (device?.readings.fan?.value ?? 0) >= 1 : known(device, metric)));
    return {
      title, detail: device?.name ?? "", big,
      beside: beside ? say(device, beside) : { ...big, text: "" },
      rows: rows.map((metric) => say(device, metric)),
      graphs: all(device, graphs).slice(0, 3),
    };
  };
  switch (part) {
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
  }
}
/** What stands in the place of Discord while there is none: graphs that no card beside them has. */
export function instead(layout: Layout, devices: Device[], { card }: Choice): Series[] {
  const cpu = main(devices, "cpu"), gpu = main(devices, "gpu", card), network = main(devices, "network");
  const wanted: [Device | undefined, string, string][] = layout === "big"
    ? [[gpu, "temperature", "GPU temperature"], [network, "down", "Download"]]
    : [[cpu, "load", "CPU load"], [gpu, "load", "GPU load"]];
  return wanted.flatMap(([device, metric, label]) => (device && known(device, metric) ? [{ label, device, metric }] : []));
}
/** By its letters, which is how people know a drive, or by what is left of its name without the maker and the size. */
const called = ({ detail, name }: Device) => detail || name.replace(/\b(Samsung|SSD|NVMe|[\d.]+ ?[GT]B)\b/g, "").trim().replace(/\s+/g, " ") || name;
