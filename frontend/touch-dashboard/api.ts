// What the dashboard's window may ask of MYLE (backend/src/touch_dashboard/mod.rs), and nothing else.
import { invoke } from "@tauri-apps/api/core";
import { channel } from "../lib/ipc";

interface Bytes { used: number; total: number }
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
/** `null` is a reading this PC does not give. */
export interface Reading {
  cpu: number | null;
  memory: Bytes | null;
  gpu: { name: string; load: number | null; temperature: number | null; memory: Bytes | null } | null;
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
  /** Once a second, until the window closes. */
  feed: (onReading: (reading: Reading) => void) => invoke<Begin>("touch_dashboard_feed", { feed: channel(onReading) }),
  setMode: (edit: boolean) => invoke<void>("touch_dashboard_set_mode", { edit }),
  drawn: () => invoke<void>("touch_dashboard_drawn"),
  /** Out of sight until it is called again from MYLE. */
  putAway: () => invoke<void>("touch_dashboard_put_away"),
  close: () => invoke<void>("touch_dashboard_close"),
};
/** The answer of a window that asks which screen it is. */
export const choose = (accept: boolean) => invoke<void>("touch_dashboard_choose", { accept });
