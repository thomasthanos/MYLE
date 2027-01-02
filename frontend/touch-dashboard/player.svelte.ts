// What plays on this PC, from MYLE (backend/src/touch_dashboard/media.rs). What a finger does shows here at once, and does not wait for the answer.
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../lib/errors";
import { channel } from "../lib/ipc";

export interface Playing {
  title: string;
  by: string;
  /** The program. */
  from: string;
  plays: boolean;
  /** What that program takes now: there is no next one in a single video. */
  can: { play: boolean; next: boolean; previous: boolean };
}
export type Press = "play" | "pause" | "next" | "previous";
/** `picture`: only when it is another one than before. */
interface Told { playing: Playing | null; picture?: string | null }

/** In the editor, where nothing has to play for a card to be looked at. */
export const SAMPLE: Playing = { title: "A song", by: "Whoever sings it", from: "Spotify", plays: true, can: { play: true, next: true, previous: true } };
/** So long the page trusts itself. After that it is as MYLE says. */
const DRAFT = 1500;

export class Player {
  #told = $state.raw<Playing | null>();
  /** Pressed, and not confirmed yet. */
  #draft = $state.raw<boolean>();
  picture = $state.raw<string | null>(null);
  /** `null`: nobody plays anything. `undefined`: nothing is known yet. */
  readonly playing = $derived(this.#told && this.#draft !== undefined ? { ...this.#told, plays: this.#draft } : this.#told);
  #begun = false;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #problem: (text: string) => void;
  #said = "";
  /** `problem` is told what is wrong, and "" as soon as that is over. */
  constructor(problem: (text: string) => void) {
    this.#problem = problem;
  }
  /** Once there is a card for it. */
  async start() {
    if (this.#begun) return;
    this.#begun = true;
    this.#begun = await this.#do("touch_dashboard_media", { media: channel((told: Told) => this.#tell(told)) });
  }
  #tell({ playing, picture }: Told) {
    this.#told = playing;
    if (picture !== undefined) this.picture = picture;
    if (playing?.plays === this.#draft) this.#draft = undefined;
  }
  press = async (what: Press) => {
    if (what === "play" || what === "pause") {
      this.#draft = what === "play";
      clearTimeout(this.#timer);
      this.#timer = setTimeout(() => { this.#draft = undefined; }, DRAFT);
    }
    if (!(await this.#do("touch_dashboard_press", { what }))) this.#draft = undefined;
  };
  async #do(command: string, given: Record<string, unknown>): Promise<boolean> {
    try {
      await invoke(command, given);
      this.#say("");
      return true;
    } catch (error) {
      this.#say(errorMessage(error));
      return false;
    }
  }
  #say(text: string) {
    if (text !== this.#said) this.#problem((this.#said = text));
  }
}
