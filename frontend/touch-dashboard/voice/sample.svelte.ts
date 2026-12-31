// A channel that is made up, for debug builds: how the place of Discord looks, and how it feels under a finger, before Discord is connected.
import type { Voice, VoiceActions } from "./model";

const NAMES = ["Alex", "Maria", "Nikos", "Eleni", "George", "Sofia", "Christos", "Katerina"];

export class SampleVoice implements VoiceActions {
  voice = $state<Voice | null>(null);
  constructor(people = 4) {
    this.fill(people);
  }
  /** Nobody: as if Discord were not there. */
  fill(people: number) {
    this.voice = people ? {
      channel: "General", server: "My server", ping: 24, sample: true,
      me: { name: "You", speaking: true, muted: false, deafened: false, byServer: false },
      people: NAMES.slice(0, people).map((name, index) => ({
        id: name, name, speaking: index === 0, muted: index === 3, silenced: false, volume: [100, 70, 130, 100][index % 4]!,
      })),
    } : null;
  }
  mute = (on: boolean) => {
    if (this.voice) this.voice.me = { ...this.voice.me, muted: on, speaking: !on };
  };
  deafen = (on: boolean) => {
    if (this.voice) this.voice.me = { ...this.voice.me, deafened: on, speaking: !on && !this.voice.me.muted };
  };
  #person(id: string) {
    return this.voice?.people.find((person) => person.id === id);
  }
  volume = (id: string, percent: number) => {
    const person = this.#person(id);
    if (person) person.volume = percent;
  };
  silence = (id: string, on: boolean) => {
    const person = this.#person(id);
    if (person) person.silenced = on;
  };
}
