// MYLE's own updates, as Rust reports them (backend/src/updater/state.rs). One state for every window: whichever page is open shows it, and nothing is kept here that a page could lose by closing.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UpdateProgress, UpdateState } from "./update-text";

class Updater {
  state = $state.raw<UpdateState>({
    current: "", step: "none", checking: false, release: null, checkedAt: null, problem: null,
    automatic: true, later: false, waitingFor: [], justUpdated: false,
  });
  /** While its setup comes down. */
  progress = $state.raw<UpdateProgress | null>(null);
  #following: Promise<void> | null = null;

  /** From now on this window hears about it. */
  start(): Promise<void> {
    return (this.#following ??= this.#follow());
  }
  async #follow() {
    if (!isTauri()) return;
    await Promise.all([
      listen<UpdateState>("update-state", ({ payload }) => (this.state = payload)),
      listen<UpdateProgress | null>("update-progress", ({ payload }) => (this.progress = payload)),
    ]);
    this.state = await invoke<UpdateState>("update_get");
  }

  look = () => ask("update_look");
  /** Again, from where it stopped: what is here already is not downloaded twice. */
  retry = () => ask("update_retry");
  cancel = () => ask("update_cancel");
  /** Restarts into the new version. While MYLE works, it asks first. */
  install = () => ask("update_install");
  later = () => ask("update_later");
  openNow = () => ask("update_open_now");
  setAutomatic = (enabled: boolean) => ask("update_set_automatic", { enabled });
}

/** What goes wrong is in the state (`problem`), where every window sees it. */
async function ask(command: string, args?: Record<string, unknown>): Promise<void> {
  await invoke(command, args).catch(() => {});
}

export const updater = new Updater();
