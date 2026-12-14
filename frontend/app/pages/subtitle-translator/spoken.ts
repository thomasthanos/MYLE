import type { ConfirmOptions } from "../../../lib/confirm.svelte";

/** The language a video is spoken in, as backend/src/subtitle_translator/audio.rs reads it from the file. */
export type SpokenVideo = { name: string; spoken: { kind: "japanese" | "english" | "unknown" | "other"; language?: string } };

const languages = new Intl.DisplayNames("en", { type: "language", fallback: "none" });
function languageName(code = ""): string {
  try { return languages.of(code) ?? code; } catch { return code; }
}

/** What stops a run of these videos, or has to be asked before it. Japanese ones need neither. */
export function spokenQuestion(videos: readonly SpokenVideo[]): { refusal?: string; question?: ConfirmOptions } {
  const of = (kind: SpokenVideo["spoken"]["kind"]) => videos.filter(({ spoken }) => spoken.kind === kind);
  const [english, unknown, other] = [of("english"), of("unknown"), of("other")];
  const names = [...new Set(other.map(({ spoken }) => languageName(spoken.language)))].join(", ");
  if (videos.length && other.length === videos.length) {
    return { refusal: `${videos.length === 1 ? "This video is" : "These videos are"} in another language (${names}). Only Japanese and English videos are translated or enhanced.` };
  }
  if (!english.length && !unknown.length) return {};
  const count = (list: readonly SpokenVideo[]) => `${list.length} of ${videos.length} episodes`;
  const title = english.length ? "Continue with English audio?" : "Continue without knowing the language?";
  const lines = videos.length === 1
    ? [english.length ? "This video is in English, not Japanese." : "The file does not say which language is spoken in this video."]
    : [
      english.length ? `${count(english)} ${english.length === 1 ? "is" : "are"} in English, not Japanese.` : "",
      unknown.length ? `${count(unknown)} ${unknown.length === 1 ? "does" : "do"} not say which language is spoken.` : "",
      other.length ? `${count(other)} will be skipped, because of the language (${names}).` : "",
    ].filter(Boolean);
  return { question: { title, message: lines.join("\n"), confirmLabel: "Continue", cancelLabel: "Cancel" } };
}
