// The voice channels: your favourites, and those of each server. Discord is asked every few seconds while they are in sight, and not at all otherwise.
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../../lib/errors";
import type { Place, Server } from "./model";

const EVERY = 5000;

export class Channels {
  favourites = $state.raw<Place[]>([]);
  servers = $state.raw<Server[]>([]);
  /** The server whose channels are open. */
  server = $state.raw<Server | null>(null);
  /** Its channels, once they are known. */
  places = $state.raw<Place[] | null>(null);
  #problem: (text: string) => void;
  #looking = false;
  constructor(problem: (text: string) => void) {
    this.#problem = problem;
  }

  /** Until the returned function is called. */
  watch(): () => void {
    const look = () => {
      if (document.visibilityState === "visible") void this.look();
    };
    look();
    const timer = setInterval(look, EVERY);
    return () => clearInterval(timer);
  }
  async look() {
    if (this.#looking) return;
    this.#looking = true;
    try {
      const { server } = this;
      const [all, places] = await Promise.all([
        invoke<{ favourites: Place[]; servers: Server[] }>("touch_dashboard_channels"),
        server && invoke<Place[]>("touch_dashboard_server", { server: server.id }),
      ]);
      Object.assign(this, all);
      // Another one may have been opened meanwhile.
      if (places && server === this.server) this.places = places;
    } catch {
      // Discord is away or slow. The view says that already, and the names stay until the next look.
    } finally {
      this.#looking = false;
    }
  }
  async open(server: Server | null) {
    this.server = server;
    this.places = null;
    if (server) await this.#do("touch_dashboard_server", { server: server.id }, (places) => { if (this.server === server) this.places = places as Place[]; });
  }
  star = async (place: Place, on: boolean) => {
    const marked = (one: Place) => (one.id === place.id ? { ...one, favourite: on } : one);
    this.places = this.places?.map(marked) ?? null;
    if (!on) this.favourites = this.favourites.filter(({ id }) => id !== place.id);
    await this.#do("touch_dashboard_star", { channel: place.id, on });
    await this.look();
  };
  /** `moves`: out of the channel you are in. */
  join = (place: Place, moves: boolean) => this.#do("touch_dashboard_join", { channel: place.id, moves });
  leave = () => this.#do("touch_dashboard_leave");
  async #do(command: string, given: Record<string, unknown> = {}, then?: (answer: unknown) => void) {
    try {
      const answer = await invoke(command, given);
      then?.(answer);
      this.#problem("");
    } catch (error) {
      this.#problem(errorMessage(error));
    }
  }
}
