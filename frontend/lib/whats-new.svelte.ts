// The notes of a version (backend/src/whats_new.rs): of the one an update has just put in place, of this one from Settings, or of the next one before it goes in.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { errorMessage } from "./errors";
import { toast } from "./toast.svelte";
import { updater } from "./updater.svelte";

interface VersionNotes {
  version: string;
  /** Markdown; null when no notes could be found. */
  notes: string | null;
  source: "github" | "cache" | "bundled" | "none";
  url: string;
  date: string | null;
}
interface WhatsNew {
  current: string;
  previous: string | null;
  /** Newest first. */
  versions: VersionNotes[];
  offline: boolean;
}

class WhatsNewState {
  /** The version whose notes are open; `upcoming`: it is not in place yet. */
  open = $state<{ version: string; upcoming: boolean } | null>(null);
  /** Null while they are on their way. */
  notes = $state.raw<WhatsNew | null>(null);
  problem = $state("");
  #asked = false;
  #request = 0;

  /** Once per run: says that an update went in, with its notes one click away. */
  async checkAfterStart() {
    if (!isTauri() || this.#asked) return;
    this.#asked = true;
    const updated = await invoke<{ version: string; previous: string | null } | null>("whats_new_pending").catch(() => null);
    if (updated) toast.success(`Updated to ${updated.version}`, { label: "What's new", run: () => this.showCurrent(updated.version, updated.previous) });
  }
  /** This version's notes, and those of the versions since `after`. */
  showCurrent(version: string, after: string | null = null) {
    this.open = { version, upcoming: false };
    void this.#load({ after });
  }
  /** What the version that waits would change, and whether it goes in now. */
  showUpcoming() {
    const version = updater.state.release?.version;
    if (!version) return;
    this.open = { version, upcoming: true };
    void this.#load({ upcoming: version });
  }
  async #load(which: { after?: string | null; upcoming?: string }) {
    const mine = ++this.#request;
    this.notes = null;
    this.problem = "";
    try {
      const notes = await invoke<WhatsNew>("whats_new_notes", which);
      if (mine === this.#request) this.notes = notes;
    } catch (error) {
      if (mine === this.#request) this.problem = errorMessage(error);
    }
  }
  close = () => {
    this.#request++;
    this.open = null;
  };
}
export const whatsNew = new WhatsNewState();
