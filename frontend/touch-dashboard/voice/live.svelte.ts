// Discord as it is, from MYLE. What a finger does shows here at once, and does not wait for the answer.
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../../lib/errors";
import { channel } from "../../lib/ipc";
import type { Shown, VoiceActions } from "./model";

/** Between two volumes for one person, however fast the finger is. */
const EVERY = 40;
/** So long the page trusts itself. After that it is as MYLE says. */
const DRAFT = 1500;
const NOTHING: Shown = { standing: "connecting", old: false, faded: false, talking: false, rival: false, voice: null };

export class LiveVoice implements VoiceActions {
  #told = $state.raw<Shown>(NOTHING);
  /** Volumes that are on their way. */
  #drafts = $state.raw(new Map<string, { percent: number; until: number }>());
  #timers = new Map<string, ReturnType<typeof setTimeout>>();
  readonly shown = $derived.by((): Shown => {
    const { voice } = this.#told, drafts = this.#drafts;
    if (!voice || !drafts.size) return this.#told;
    return { ...this.#told, voice: { ...voice, people: voice.people.map((person) => ({ ...person, volume: drafts.get(person.id)?.percent ?? person.volume })) } };
  });
  #problem: (text: string) => void;
  #said = "";
  /** `problem` is told what is wrong, and "" as soon as that is over. */
  constructor(problem: (text: string) => void) {
    this.#problem = problem;
  }
  #say(text: string) {
    if (text !== this.#said) this.#problem((this.#said = text));
  }

  start() {
    void this.#do("touch_dashboard_voice", { voice: channel((shown: Shown) => this.#tell(shown)) });
  }
  #tell(shown: Shown) {
    this.#told = shown;
    if (shown.standing === "on") this.#say("");
    if (!this.#drafts.size) return;
    const now = performance.now();
    this.#drafts = new Map([...this.#drafts].filter(([id, { percent, until }]) => {
      const person = shown.voice?.people.find((one) => one.id === id);
      // One that has yet to be sent counts, also where MYLE has not even heard of the one before it.
      return person && !person.failed && (this.#timers.has(id) || (person.volume !== percent && now < until));
    }));
  }
  async #do(command: string, given: Record<string, unknown> = {}): Promise<boolean> {
    try {
      await invoke(command, given);
      this.#say("");
      return true;
    } catch (error) {
      this.#say(errorMessage(error));
      return false;
    }
  }
  mute = (on: boolean) => void this.#do("touch_dashboard_mute", { on });
  deafen = (on: boolean) => void this.#do("touch_dashboard_deafen", { on });
  silence = (person: string, on: boolean) => void this.#do("touch_dashboard_silence", { person, on });
  favourite = (person: string, on: boolean) => void this.#do("touch_dashboard_favourite", { person, on });
  connect = () => void this.#do("touch_dashboard_connect");
  volume = (person: string, percent: number) => {
    // A finger that rests says the same thing over and over.
    if (this.shown.voice?.people.find(({ id }) => id === person)?.volume === percent) return;
    this.#drafts = new Map(this.#drafts).set(person, { percent, until: performance.now() + DRAFT });
    if (!this.#timers.has(person)) void this.#send(person, percent);
  };
  /** The first one at once, and then the latest one after every pause. */
  async #send(person: string, percent: number) {
    this.#timers.set(person, setTimeout(() => {
      this.#timers.delete(person);
      const latest = this.#drafts.get(person)?.percent;
      if (latest !== undefined && latest !== percent) void this.#send(person, latest);
      else this.#tell(this.#told);
    }, EVERY));
    if (await this.#do("touch_dashboard_volume", { person, percent })) return;
    const drafts = new Map(this.#drafts);
    drafts.delete(person);
    this.#drafts = drafts;
  }
}
