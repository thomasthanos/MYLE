// The Touch Dashboard as MYLE's main window knows it: whether it is open, which screen it goes on, and its settings. For the title bar and its page.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorMessage } from "../../lib/errors";
import { readFlag, writeFlag } from "../../lib/storage";
/** It was opened here once: the button stays, also while the touch screen is unplugged. */
const USED_KEY = "myle.touch-dashboard.used";
/** Sent by the backend when it opens, closes or goes out of sight, and when Discord comes or goes. */
export const CHANGED = "touch-dashboard-changed";
export interface Screen { id: string; touch: boolean; x: number; y: number; width: number; height: number }
export interface Status {
  open: boolean;
  /** Open, but not to be seen. */
  away: "putAway" | "noScreen" | null;
  screens: Screen[];
  /** The one it goes on; without one it opens as an ordinary window. */
  screen: string | null;
  /** How much its page has there, in its own pixels. */
  page: [width: number, height: number] | null;
  /** Two take touches: it asks on both. */
  asks: boolean;
  chosen: string | null;
  openWithWindows: boolean;
  /** This MYLE is the one that starts with Windows. */
  canOpenWithWindows: boolean;
}
type Work = "open" | "screen" | "startup";
class DashboardState {
  status = $state.raw<Status>();
  busy = $state<Work | null>(null);
  error = $state("");
  #used = $state(readFlag(USED_KEY, false));
  readonly wanted = $derived(this.#used || !!this.status?.open || !!this.status?.screen || !!this.status?.asks);
  /** Keeps up with it until the returned function is called. Only for the owner: the backend refuses everyone else. */
  watch(): () => void {
    const refresh = () => void this.refresh();
    const stop = listen(CHANGED, refresh);
    // A screen may have been plugged in meanwhile.
    window.addEventListener("focus", refresh);
    refresh();
    return () => {
      window.removeEventListener("focus", refresh);
      void stop.then((off) => off());
      this.status = undefined;
      this.error = "";
    };
  }
  async refresh() {
    try {
      this.status = await invoke<Status>("touch_dashboard_status");
    } catch {
      this.status = undefined;
    }
  }
  /** One thing at a time; what went wrong stays in `error`. */
  async #do(work: Work, command: string, args?: Record<string, unknown>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = work;
    this.error = "";
    try {
      await invoke(command, args);
      return true;
    } catch (error) {
      this.error = errorMessage(error);
      return false;
    } finally {
      this.busy = null;
      void this.refresh();
    }
  }
  /** Opens it, or brings it to the front. */
  async open() {
    if (await this.#do("open", "touch_dashboard_open") && !this.#used) writeFlag(USED_KEY, (this.#used = true));
  }
  close = () => this.#do("open", "touch_dashboard_close");
  setScreen = (screen: string | null) => this.#do("screen", "touch_dashboard_set_screen", { screen });
  setOpenWithWindows = (on: boolean) => this.#do("startup", "touch_dashboard_set_startup", { on });
  openTouchSettings = () => this.#do("screen", "touch_dashboard_touch_settings");
}
export const dashboardState = new DashboardState();
