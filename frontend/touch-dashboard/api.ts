// What the dashboard's window may ask of MYLE (backend/src/touch_dashboard/mod.rs), and nothing else.
import { invoke } from "@tauri-apps/api/core";
import { channel } from "../lib/ipc";

/** The parts of the PC. Only the ones the page shows are read. */
export type Kind = "cpu" | "memory" | "gpu" | "disk" | "volume" | "network";
/** Why there is no number: not yet, it was unplugged, it has no such thing, only an administrator gets it, asking would wake it up, … */
export type Reason = "waiting" | "disconnected" | "notSupported" | "needsApproval" | "asleep" | "driverMissing" | "failed";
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
  /** `load` in %, `clock` in MHz, `power` in W, `temperature` in °C, `fan` in rpm, `used` and `total` in bytes, `read`, `write`, `down` and `up` per second, `wear` in %. Parts have a number: `load.1` is a core. */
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
  /** The dashboard has the keyboard, and the game waits. */
  editing: boolean;
  /** A touch took the focus from the game, which must not happen. */
  tookFocus: boolean;
  /** Goes up each time the dashboard is called while it is open. */
  called: number;
  trial: Trial | null;
}
export interface Begin { onPanel: boolean; trial: boolean }

export const dashboard = {
  /** Once a second, until the window closes: these parts of the PC. */
  feed: (kinds: Kind[], onNow: (now: Now) => void) => invoke<Begin>("touch_dashboard_feed", { kinds, feed: channel(onNow) }),
  /** From now on these parts. */
  show: (kinds: Kind[]) => invoke<void>("touch_dashboard_show", { kinds }),
  setMode: (edit: boolean) => invoke<void>("touch_dashboard_set_mode", { edit }),
  drawn: () => invoke<void>("touch_dashboard_drawn"),
  /** Out of sight until it is called again from MYLE. */
  putAway: () => invoke<void>("touch_dashboard_put_away"),
  close: () => invoke<void>("touch_dashboard_close"),
};
/** The answer of a window that asks which screen it is. */
export const choose = (accept: boolean) => invoke<void>("touch_dashboard_choose", { accept });
