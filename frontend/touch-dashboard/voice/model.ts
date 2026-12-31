// Discord as the page has it: what MYLE says (backend/src/touch_dashboard/discord/), and the words for it.

/** How it stands between MYLE and Discord. */
export type Link = "off" | "connecting" | "closed" | "asking" | "needsOk" | "denied" | "another" | "wrongApplication" | "noInternet" | "on";
export interface Person {
  id: string;
  name: string;
  /** An address, or nothing for whoever has no picture. */
  picture: string | null;
  speaking: boolean;
  /** Their own microphone is off. */
  muted: boolean;
  deafened: boolean;
  /** You do not hear them. Nobody else notices. */
  silenced: boolean;
  /** For you, in percent. */
  volume: number;
  /** First in the list. */
  favourite: boolean;
  /** Discord did not take the last change. */
  failed: boolean;
}
export interface Me {
  name: string;
  picture: string | null;
  speaking: boolean;
  muted: boolean;
  deafened: boolean;
  /** The server did it, so only the server can undo it. */
  byServer: boolean;
}
export interface Voice {
  /** Without one you are in no voice channel. */
  channel: string | null;
  channelId: string | null;
  server: string | null;
  /** In milliseconds. */
  ping: number | null;
  me: Me;
  people: Person[];
  /** Discord did not take the last mute or deafen. */
  refused: boolean;
  /** The channel you are on the way to. */
  going: string | null;
  /** You are on the way out. */
  leaving: boolean;
  /** The way that led nowhere; without a channel it was the one out. */
  stuck: { channel: string | null; why: Why } | null;
}
export type Why = "gone" | "forbidden" | "elsewhere" | "notIn" | "refused";
/** A voice channel: one of a server, or a favourite. */
export interface Place {
  id: string;
  name: string;
  server: string;
  favourite: boolean;
  /** The first of those who are in it. */
  who: string[];
  /** How many there are, as far as Discord says. */
  count: number;
  /** So many may be in it; 0 is any number. */
  limit: number;
  /** Discord does not know it any more. */
  gone: boolean;
}
export interface Server { id: string; name: string }
/** How it stands with who writes to you. */
export type Reading = "off" | "waiting" | "needsOk" | "asking" | "denied" | "on";
export interface Message {
  id: string;
  /** Who, and where: "Maria (#general)". */
  title: string;
  /** Only if you want to see them. */
  words: string | null;
  picture: string | null;
  /** Unix milliseconds. */
  at: number;
}
export interface Inbox { standing: Reading; list: Message[] }
export interface Shown {
  standing: Link;
  /** The connection of the old Touch can be taken over. */
  old: boolean;
  /** From a moment ago: Discord is starting again. */
  faded: boolean;
  /** You are muted, and talk. */
  talking: boolean;
  /** Discord does not take what is changed here, and the old Touch runs: only one program may. */
  rival: boolean;
  voice: Voice | null;
}
export interface VoiceActions {
  mute: (on: boolean) => void;
  deafen: (on: boolean) => void;
  volume: (person: string, percent: number) => void;
  silence: (person: string, on: boolean) => void;
  favourite: (person: string, on: boolean) => void;
  /** Whatever is missing. */
  connect: () => void;
}
export const VOLUME = { min: 0, max: 200, rest: 100 };
/** One tap on "louder" or "quieter". */
export const STEP = 10;
export const louder = (volume: number, step: number): number => Math.min(VOLUME.max, Math.max(VOLUME.min, Math.round((volume + step) / STEP) * STEP));

/** The same in a word or two. */
export const IN_SHORT: Record<Link, string> = {
  off: "Not connected", connecting: "Connecting…", closed: "Closed", asking: "Asks for your OK", needsOk: "Needs your OK", denied: "Without your OK",
  another: "Another account", wrongApplication: "Unknown application", noInternet: "No internet", on: "Connected",
};
/** What is missing, and the one button that does it. */
export function missing({ standing, old }: Shown): { words: string; button: string; note: string } {
  const say = (words: string, button = "", note = "") => ({ words, button, note });
  switch (standing) {
    case "off": return say("Discord is not connected.", "Connect", old ? "Takes over the old Touch's connection, which may lose it." : "MYLE opens on your main screen.");
    case "connecting": return say("Connecting to Discord…");
    case "closed": return say("Discord is closed.", "Open it", "It connects by itself.");
    case "asking": return say("Discord asks for your OK.", "", "The question is in Discord's own window.");
    case "needsOk": return say("Discord needs your OK again.", "Ask me", "The question comes in Discord's own window.");
    case "denied": return say("Discord did not get your OK.", "Ask me again", "The question comes in Discord's own window.");
    case "another": return say("Somebody else is signed in to Discord.", "Use that account", "Discord asks for their OK.");
    case "wrongApplication": return say("Discord does not know your application any more.", "Set it up", "MYLE opens on your main screen.");
    case "noInternet": return say("Discord's website cannot be reached.", "Try again");
    case "on": return say("");
  }
}

const WHY: Record<Why, string> = {
  gone: "Not there", forbidden: "Not for you", elsewhere: "Tap again to move", notIn: "No way in. Is it full?", refused: "Discord says no",
};
/** What there is to know of a channel before a tap on it. */
export function hint(place: Place, voice: Voice | null): string {
  if (voice?.going === place.id) return "Joining…";
  if (voice?.stuck?.channel === place.id) return WHY[voice.stuck.why];
  if (place.gone) return WHY.gone;
  if (voice?.channelId === place.id) return "You are here";
  const more = place.count - place.who.length;
  const who = place.who.join(", ") + (more > 0 ? ` +${more}` : "");
  // One tap takes you out of the channel you are in, so that comes first.
  return [voice?.channel ? "Move here" : "", who || (voice?.channel ? "" : place.server)].filter(Boolean).join(" · ");
}

export interface Standing { colour: "" | "muted" | "deafened"; words: string; /** Where there is little room. */ word: string }
/** Never by the colour alone. Whoever hears nothing does not speak either, so that is said first. */
export function standing({ voice, talking }: Pick<Shown, "voice" | "talking">): Standing {
  const { muted, deafened, byServer } = voice?.me ?? {};
  if (!deafened && !muted) return { colour: "", words: "", word: "" };
  const how = deafened ? "deafened" : "muted";
  const words = talking ? `You're talking, but ${how}` : byServer ? `${how === "muted" ? "Muted" : "Deafened"} by the server` : `YOU ARE ${how.toUpperCase()}`;
  return { colour: how, words, word: how.toUpperCase() };
}
export const initial = (name: string): string => [...name.trim()][0]?.toUpperCase() ?? "?";
