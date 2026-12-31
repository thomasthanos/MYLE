// Who is in the voice channel, as the page shows it. Until Discord is connected (docs/plans/touch-dashboard.md, stage 6) it comes from sample.svelte.ts.

export interface Person {
  id: string;
  name: string;
  speaking: boolean;
  /** Their own microphone is off. */
  muted: boolean;
  /** You do not hear them. Nobody else notices. */
  silenced: boolean;
  /** For you, in percent. */
  volume: number;
}
export interface Me {
  name: string;
  speaking: boolean;
  muted: boolean;
  deafened: boolean;
  /** The server did it, so only the server can undo it. */
  byServer: boolean;
}
export interface Voice {
  channel: string;
  server: string;
  /** In milliseconds. */
  ping: number | null;
  me: Me;
  people: Person[];
  /** Made up, to be looked at. */
  sample: boolean;
}
export interface VoiceActions {
  mute: (on: boolean) => void;
  deafen: (on: boolean) => void;
  volume: (person: string, percent: number) => void;
  silence: (person: string, on: boolean) => void;
}
export const VOLUME = { min: 0, max: 200, rest: 100 };

export interface Standing { colour: "" | "muted" | "deafened"; words: string; /** Where there is little room. */ word: string }
/** Never by the colour alone. Whoever hears nothing does not speak either, so that is said first. */
export function standing({ muted, deafened, byServer }: Me): Standing {
  if (deafened) return { colour: "deafened", words: byServer ? "Deafened by the server" : "YOU ARE DEAFENED", word: "DEAFENED" };
  if (muted) return { colour: "muted", words: byServer ? "Muted by the server" : "YOU ARE MUTED", word: "MUTED" };
  return { colour: "", words: "", word: "" };
}
export const initial = (name: string): string => [...name.trim()][0]?.toUpperCase() ?? "?";
