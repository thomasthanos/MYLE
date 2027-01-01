// What the dashboard's window may ask of MYLE (backend/src/touch_dashboard/mod.rs), and nothing else.
import { invoke } from "@tauri-apps/api/core";
import { channel } from "../lib/ipc";

/** The parts of the PC. Only the ones the page shows are read. */
export type Kind = "cpu" | "board" | "memory" | "gpu" | "disk" | "volume" | "network";
/** Why there is no number: not yet, it was unplugged, it has no such thing, only an administrator gets it, the user turned it off, asking would wake it up, … */
export type Reason = "waiting" | "disconnected" | "notSupported" | "needsApproval" | "turnedOff" | "asleep" | "driverMissing" | "failed";
/** `value` is there only when it is known; `state` only when it is not from just now. */
export interface Reading { value?: number; peak?: number; state?: "stale" | Reason }
export interface Device {
  id: string;
  kind: Kind;
  name: string;
  /** What tells it from another: a drive's letters, a volume's name. */
  detail?: string;
  /** The temperature at which it slows down, or warns. */
  limit?: number;
  /** The one that stands for its kind. */
  main: boolean;
  /** `load` in %, `clock` in MHz, `power` in W, `temperature` in °C, `fan` in rpm, `used` and `total` in bytes, `read`, `write`, `down` and `up` per second, `wear` in %. Parts have a number: `load.1` is a core, `temperature.1` the hottest of them, `fan.3` the third plug on the board. */
  readings: Record<string, Reading>;
}
/** What the touches did so far, in debug builds. Times in milliseconds. */
export interface Trial {
  touches: number;
  focusChanged: number;
  tookFocus: number;
  /** WebView2 asked for the focus and did not get it. */
  refused: number;
  /** The longest that the mouse cursor was not as before the touch. */
  cursorWrong: number | null;
  answered: number | null;
}
export interface Now {
  devices: Device[];
  /** What the user calls the fans on the board, by their plugs. */
  fans: Record<string, string>;
  /** The dashboard has the keyboard, and the game waits. */
  editing: boolean;
  /** A touch took the focus from the game, which must not happen. */
  tookFocus: boolean;
  /** Goes up each time the dashboard is called while it is open. */
  called: number;
  trial: Trial | null;
}
/** What is chosen on the dashboard (options.ts). */
export interface Options {
  layout: string;
  text: string;
  fahrenheit: boolean;
  /** Network speeds in bits. */
  bits: boolean;
  /** Milliseconds from one reading to the next. */
  pace: number;
  /** How much darker the screen is, in percent. */
  dim: number;
  /** The graphics card that counts; without one, the one with the most memory. */
  card: string | null;
  /** MYLE stays connected to Discord while the dashboard is closed: Discord forgets the volumes otherwise. */
  keep: boolean;
  /** How much shows of who writes to you. */
  messages: string;
}
export interface Begin { onPanel: boolean; trial: boolean; options: Options }
/** Seconds ago, the mean of that moment, and the highest in it. */
export type Moment = [ago: number, mean: number, peak: number];

export const dashboard = {
  /** Once a second, until the window closes: these parts of the PC. */
  feed: (kinds: Kind[], onNow: (now: Now) => void) => invoke<Begin>("touch_dashboard_feed", { kinds, feed: channel(onNow) }),
  /** From now on these parts. */
  show: (kinds: Kind[]) => invoke<void>("touch_dashboard_show", { kinds }),
  /** The last five minutes of one reading, the oldest first. */
  history: (kind: Kind, device: string, metric: string) => invoke<Moment[]>("touch_dashboard_history", { kind, device, metric }),
  setOptions: (options: Options) => invoke<void>("touch_dashboard_set_options", { options }),
  /** Windows asks for an approval, once: what it tells only an administrator, some temperatures and the fans. */
  approve: () => invoke<void>("touch_dashboard_sensors_approve"),
  useTemperatures: (on: boolean) => invoke<void>("touch_dashboard_sensors_use", { on }),
  setMode: (edit: boolean) => invoke<void>("touch_dashboard_set_mode", { edit }),
  drawn: () => invoke<void>("touch_dashboard_drawn"),
  /** Out of sight until it is called again from MYLE. */
  putAway: () => invoke<void>("touch_dashboard_put_away"),
  close: () => invoke<void>("touch_dashboard_close"),
};
/** The answer of a window that asks which screen it is. */
export const choose = (accept: boolean) => invoke<void>("touch_dashboard_choose", { accept });
