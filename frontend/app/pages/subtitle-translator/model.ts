// What the translator's page is told by backend/src/subtitle_translator, what is chosen on it, and how both are put in words.
import { formatLeft } from "../../../lib/format";

export type Track = { index: number; title: string; language: string; codec: string; format: "ass" | "srt" | null; forced: boolean; file: string | null };
export type Version = "original" | "reviewed" | "carried" | "burned";
export type Output = {
  track: number; sourceLanguage: "english" | "russian" | "japanese"; original: string; reviewed: string | null;
  /** The video with a Greek track, and the one that always shows it. */
  carried: string | null; burned: string | null;
  cues: number;
  /** A fansub with a look of its own. */
  ownLook: boolean;
};
export type PassUsage = { recheck: boolean; cached: number; requests: number; free: number; costUsd: number };
export type Progress = {
  label: string; done: number; total: number | null; cancelling: boolean; waitingUntil: number | null; api: PassUsage | null;
  /** Seconds, once there is a pace. */
  left: number | null; offline: boolean;
};
export type Episode = {
  name: string; shortName: string | null; stage: "pending" | "running" | "done" | "skipped" | "failed";
  detail: string | null; renameError: string | null; enhancementStatus: string | null;
  /** A finished enhancement of it is on the disk. */
  enhanced: boolean;
};
export type Folder = { path: string; selected: number | null; episodes: Episode[] };
/** Where the words of a video are: as text, in its picture, in neither, or not looked yet. */
export type Words = "track" | "picture" | "nowhere" | "unknown";
export type View = {
  video: { path: string; duration: number; height: number | null; tracks: Track[]; selected: number | null; sound: boolean } | null;
  words: Words; output: Output | null; progress: Progress | null; error: string | null; notice: string | null; spentUsd: number;
  /** Which of the four steps runs. */
  step: number | null;
  /** The last lines that were translated, in both languages. */
  recent: [string, string][];
  lastTranslation: PassUsage | null; lastRecheck: PassUsage | null; hasKey: boolean; hasGroq: boolean;
  folder: Folder | null; outputFolder: string | null; enhancements: { preview: string | null; video: string | null };
  /** Episodes left of an enhancement that ended because MYLE closed. */
  interrupted: number | null;
  /** The name of what was stopped before it was done. */
  unfinished: string | null;
};
export type Cue = { id: number; time: string; source: string; greek: string; flag: string | null; edited: boolean };
export type Cost = { lines: number; likely: number; limit: number; rough: boolean };

export type LookKind = "anime" | "box" | "manga" | "clean";
export type Look = { kind: LookKind; colour: string; size: number; height: number; keepOwn: boolean };
export type Card = { text: string; at: number; seconds: number };
export type Made = "file" | "track" | "burned";
export type Choices = {
  budgetCents: number; offPeakOnly: boolean; groqFirst: boolean; doubleCheck: boolean; russianFallback: boolean;
  remove: boolean; clean: boolean; listen: boolean; result: Made; look: Look; card: Card | null; quality: "small" | "good" | "best"; gpu: boolean;
};
/** The same as it is kept: a card that is off keeps its words. */
export type Kept = Omit<Choices, "card"> & { card: Card & { on: boolean } };

export const KEPT_KEY = "myle.subtitle-translator.v1";
export const LOOKS: { kind: LookKind; name: string; about: string; colour: string }[] = [
  { kind: "anime", name: "Anime", about: "Round letters with a coloured rim", colour: "#d4537e" },
  { kind: "box", name: "Soft box", about: "On a dark box with round corners", colour: "#7a86c8" },
  { kind: "manga", name: "Manga", about: "Heavy black letters on white", colour: "#141414" },
  { kind: "clean", name: "Clean", about: "White with a thin outline", colour: "#101010" },
];
export const COLOURS = ["#d4537e", "#e0693a", "#d9a21b", "#2f9e6e", "#2f8fc4", "#5a6fd8", "#8b5cc7", "#141414"];

export function defaults(): Kept {
  return {
    budgetCents: 50, offPeakOnly: false, groqFirst: true, doubleCheck: false, russianFallback: true,
    remove: false, clean: false, listen: false, result: "track",
    look: { kind: "anime", colour: "#d4537e", size: 100, height: 5, keepOwn: true },
    card: { on: false, text: "", at: 600, seconds: 5 }, quality: "good", gpu: true,
  };
}

/** What was kept, with a default for everything that is missing or is of no use any more. */
export function restored(value: unknown): Kept {
  const known = defaults();
  const over = <T extends object>(base: T, from: unknown): T => {
    if (typeof from !== "object" || from === null) return base;
    for (const key of Object.keys(base) as (keyof T)[]) {
      const next = (from as T)[key], now = base[key];
      if (typeof now === "object" && now !== null) base[key] = over(now, next);
      else if (typeof next === typeof now && !(typeof next === "number" && !Number.isFinite(next))) base[key] = next;
    }
    return base;
  };
  const kept = over(known, value), plain = defaults();
  const one = <T extends string>(value: T, of: readonly T[], or: T): T => (of.includes(value) ? value : or);
  const within = (value: number, least: number, most: number) => Math.min(most, Math.max(least, value));
  kept.result = one(kept.result, ["file", "track", "burned"], plain.result);
  kept.quality = one(kept.quality, ["small", "good", "best"], plain.quality);
  kept.look.kind = one(kept.look.kind, LOOKS.map((look) => look.kind), plain.look.kind);
  if (!/^#[0-9a-f]{6}$/i.test(kept.look.colour)) kept.look.colour = plain.look.colour;
  kept.look.size = Math.round(within(kept.look.size, 60, 160));
  kept.look.height = Math.round(within(kept.look.height, 2, 40));
  kept.budgetCents = Math.round(within(kept.budgetCents, 0, 10_000));
  return kept;
}

/** What the app is asked for. */
export function asked({ card, ...rest }: Kept): Choices {
  const { on, ...words } = card;
  return { ...rest, card: on && words.text.trim() && words.seconds > 0 ? words : null };
}

export const plural = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;
export const filename = (file: string) => file.split(/[\\/]/).at(-1) || file;
export const withoutKind = (name: string) => name.replace(/\.[^.]+$/, "");
/** What a video is called, without what MYLE adds to the name of one it made. */
export const nameOf = (path: string) => withoutKind(filename(path)).replace(/(\.(read|clean|greek)(\.\d+)?)+$/i, "").trim();
/** Dollars somebody can read: cents, or that it is less than one. */
export function dollars(value: number): string {
  if (value <= 0) return "nothing";
  return value < 0.01 ? "less than 1¢" : `$${value.toFixed(2)}`;
}

/** The track that is translated: the one that was picked, or the one that fits best. */
export function trackOf(view: View | undefined, picked: number | null): Track | null {
  const tracks = view?.video?.tracks ?? [];
  return tracks.find((track) => track.index === (picked ?? view?.video?.selected) && track.format) ?? null;
}

const LANGUAGES: Record<string, string> = { eng: "English", en: "English", rus: "Russian", ru: "Russian", jpn: "Japanese", ja: "Japanese" };

const READ = "English, read from the picture";
/** Its picture has subtitles of its own, or may have: there is something to take out. */
export function canRemove(view: View | undefined, track: Track | null): boolean {
  return !track || (track.title === READ && (!!track.file || (!!view?.video && /\.read(\.\d+)?$/i.test(withoutKind(filename(view.video.path))))));
}

/** One sentence about where the words come from. */
export function found(view: View | undefined, track: Track | null): string {
  if (!view?.video) return "";
  if (track) {
    const language = LANGUAGES[track.language] ?? "English";
    if (track.title === READ) return "Has the English subtitles that were read from its picture.";
    if (track.file && /\.heard\.srt$/i.test(track.file)) return "MYLE has listened to this video and written down what is said.";
    return track.file ? `Has ${language} subtitles in a file: ${track.title}` : `Has ${language} subtitles in the file.`;
  }
  switch (view.words) {
    case "picture": return "Has English subtitles in the picture. MYLE reads them from there.";
    case "nowhere": return view.video.sound ? "Has no subtitles, in the file or in the picture. MYLE can listen to what is said instead." : "Has no subtitles, in the file or in the picture, and no sound either.";
    default: return "MYLE has not looked for its subtitles yet. It does when you start.";
  }
}

export type StepState = "done" | "running" | "next" | "off";
export type Step = { name: string; state: StepState; note: string; value: number | null };

const RESULTS: Record<Made, string> = { file: "Subtitle file only", track: "Video with a Greek track", burned: "Greek in the picture" };

/** The four steps: what is done, what runs, and what comes. `cost` is what the third one says before it runs. */
export function steps(view: View, choices: Choices, track: Track | null, cost = ""): Step[] {
  const { progress, step: running, output } = view;
  const name = view.video ? withoutKind(filename(view.video.path)) : "";
  const remove = choices.remove && canRemove(view, track) && view.words !== "nowhere";
  // One whose picture is as it is wanted already.
  const cleaned = !remove && /\.clean(\.\d+)?$/i.test(name);
  const readFirst = !track && view.words === "picture";
  const words = track ? "Found as text" : { picture: "In the picture", nowhere: choices.listen ? "MYLE will listen" : "None found", unknown: "MYLE looks for them", track: "Found as text" }[view.words];
  const changes = [remove ? "old subtitles go" : "", choices.clean && !cleaned ? "gets cleaner" : ""].filter(Boolean).join(", ");
  const picture = cleaned ? "New picture is ready" : changes || (readFirst ? "read, not changed" : "stays as it is");
  const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
  const made = choices.result === "file" ? !!output : choices.result === "track" ? !!output?.carried : !!output?.burned;
  const all: Step[] = [
    { name: "Words", state: track ? "done" : "next", note: words, value: null },
    { name: "Picture", state: cleaned ? "done" : changes || readFirst ? "next" : "off", note: capital(picture), value: null },
    { name: "Greek", state: output ? "done" : "next", note: output ? plural(output.cues, "line") : cost, value: null },
    { name: "Video", state: made && choices.result !== "file" ? "done" : choices.result === "file" ? "off" : "next", note: RESULTS[choices.result], value: null },
  ];
  if (!progress || running === null) return all;
  const share = progress.total ? Math.min(1, Math.max(0, progress.done / progress.total)) : null;
  return all.map((step, at) => {
    if (at < running) return step.state === "next" ? { ...step, state: "done" } : step;
    if (at > running) return step.state === "done" ? { ...step, state: "next", note: at === 2 ? cost : step.note } : step;
    return { ...step, state: "running", note: runningNote(progress, share), value: share };
  });
}

export function runningNote(progress: Progress, share: number | null): string {
  if (progress.cancelling) return "Stopping…";
  if (progress.offline) return "No connection. Trying again…";
  if (progress.waitingUntil) return "Waiting for the cheaper hours";
  const part = share === null ? "" : `${Math.round(share * 100)}%`;
  const left = progress.left === null ? "" : leftOf(progress.left);
  return [part, left].filter(Boolean).join(" · ") || "Working…";
}

/** What is left: minutes, or hours once it is long. */
export function leftOf(seconds: number): string {
  if (seconds < 3_600) return formatLeft(seconds);
  const minutes = Math.ceil(seconds / 60);
  return `${Math.floor(minutes / 60)} h ${minutes % 60} min left`;
}

export type Fix = "key" | "limit" | "again" | "choose" | "apps" | null;
export type Problem = { title: string; text: string; fix: Fix };

/** What went wrong in plain words, and the button that helps. */
export function problemOf(text: string): Problem | null {
  if (!text) return null;
  const says = (pattern: RegExp) => pattern.test(text);
  if (says(/^Add a DeepSeek key/)) return { title: "It needs a key", text: "Add a key for DeepSeek, or a free one for Groq. Then start it again.", fix: "key" };
  if (says(/^DeepSeek rejected the saved key/)) return { title: "DeepSeek does not take the key", text: "Put the right one in, then start it again. What is translated is kept.", fix: "key" };
  if (says(/^Groq/)) return { title: "Groq could not do all of it", text, fix: "key" };
  if (says(/exceed what may be spent/)) return { title: "The limit is reached", text: "What is translated is kept. With a higher limit it goes on from there.", fix: "limit" };
  if (says(/insufficient credit/)) return { title: "Your DeepSeek account is empty", text: "Add credit on DeepSeek's site, then try again. What is translated is kept.", fix: "again" };
  if (says(/^Couldn't reach|temporarily unavailable|rate-limiting/)) return { title: "The service cannot be reached", text: "What is translated is kept. Try again in a little while.", fix: "again" };
  if (says(/^There is not enough room/)) return { title: "The drive is too full", text, fix: "again" };
  if (says(/from Install & Update Apps/)) return { title: "A program is missing", text, fix: "apps" };
  if (says(/^(This video|This file|This track|No subtitles with text|Choose a (video|folder) on this PC|There are no videos|Nobody speaks|An? (ASS|SubRip|subtitle)|The ASS)/)) return { title: "This one does not work", text, fix: "choose" };
  if (says(/^(Something is running|Choose |Check at least|The checked episodes|Select |A line cannot)/)) return { title: "Not yet", text, fix: null };
  return { title: "Something went wrong", text, fix: "again" };
}

/** The limit that lets it be finished, in cents: what is worked out, with some room, in steps of five. */
export function higherLimit(now: number, cost: Cost | null): number {
  const needed = Math.ceil(((cost?.limit ?? 0) * 100 * 1.15) / 5) * 5;
  return Math.min(10_000, Math.max(needed, now * 2, 10));
}

/** What the translation costs, before it is started. */
export function costNote(cost: Cost | null, choices: Pick<Choices, "groqFirst" | "budgetCents">, keys: { hasKey: boolean; hasGroq: boolean }): string {
  if (!cost) return "";
  if (!cost.likely && !cost.rough) return "Translated before: free";
  const groq = choices.groqFirst && keys.hasGroq;
  if (groq && !keys.hasKey) return "Free with Groq";
  return groq ? `Free with Groq, or up to ${dollars(cost.likely)}` : `About ${dollars(cost.likely)}`;
}
