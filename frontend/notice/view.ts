// What a notice says: its page, tone, words and button, worked out from what the backend sent.
import { timeLeft } from "../app/pages/steam-helper/model";

export type NoticeKind = "backedUp" | "nothingNew" | "failed" | "freeOnSteam" | "questDone" | "questSignedOut" | "videoReady";

export interface NoticeData {
  kind: NoticeKind;
  games: number;
  /** The first few backed-up games by name. */
  titles?: string[];
  failed: string[];
  error: string | null;
  /** Unix seconds. */
  at: number;
  offer: { game: string; endsAt: number | null; more: number; label?: string; cover?: string | null } | null;
  title?: string | null;
  questCount?: number;
  navy?: boolean;
}

interface NoticeView {
  /** The page it is about, which a click opens. */
  page: "Game Saves" | "Steam Game Helper" | "Discord Quests" | "AI Subtitle Translator";
  tone: "good" | "bad" | "calm";
  title: string;
  text: string;
  /** What the button says. */
  action: string;
  /** Shown on the picture's corner. */
  count: number;
  /** Seconds on the screen; longer when something needs reading. */
  stay: number;
}

const games = (count: number) => `${count} ${count === 1 ? "game" : "games"}`;

/** "Hades II, Dying Light and 2 more", never more than `most` names. */
export function nameList(names: string[], total: number, most = 2): string {
  if (!names.length) return "";
  const shown = names.slice(0, total === names.length && total <= most + 1 ? most + 1 : most);
  const rest = Math.max(0, total - shown.length);
  const last = rest ? `${rest} more` : shown.length > 1 ? shown.pop() : null;
  return last && shown.length ? `${shown.join(", ")} and ${last}` : shown.join(", ");
}

export function noticeView(notice: NoticeData, now: number): NoticeView {
  switch (notice.kind) {
    case "backedUp": {
      const names = nameList(notice.titles ?? [], notice.games);
      return { page: "Game Saves", tone: "good", title: `${games(notice.games)} backed up`, text: names || "Copied to your backup folder.", action: "Open Game Saves", count: notice.games, stay: 8 };
    }
    case "nothingNew":
      return { page: "Game Saves", tone: "calm", title: "Saves are up to date", text: "Nothing has changed since the last backup.", action: "Open Game Saves", count: 0, stay: 6 };
    case "failed": {
      const failed = notice.failed.length;
      return {
        page: "Game Saves",
        tone: "bad",
        title: !failed ? "Backup did not run" : notice.games ? `${notice.games} of ${games(notice.games + failed)} backed up` : "Backup failed",
        text: failed ? `Not saved: ${nameList(notice.failed, failed)}.` : (notice.error ?? "The backup could not run."),
        action: "See what happened",
        count: failed,
        stay: 14,
      };
    }
    case "freeOnSteam": {
      const offer = notice.offer;
      const left = timeLeft(offer?.endsAt ?? null, now);
      const more = offer?.more ?? 0;
      const facts = [offer?.label || "Free on Steam", left && `ends in ${left}`].filter(Boolean).join(" · ");
      return { page: "Steam Game Helper", tone: "good", title: offer?.game ?? "A free game", text: more ? `${facts}\n${more} more ${more === 1 ? "game is" : "games are"} free` : facts, action: "See the offer", count: 0, stay: 12 };
    }
    case "questDone": {
      const count = notice.questCount ?? 1;
      return {
        page: "Discord Quests",
        tone: "good",
        title: count > 1 ? `${count} quests finished` : "Quest finished",
        text: count > 1 ? "Their rewards are ready to claim." : `${notice.title ?? "A quest"} is done. Its reward is ready to claim.`,
        action: "Claim it",
        count: count > 1 ? count : 0,
        stay: 10,
      };
    }
    case "videoReady":
      return notice.error
        ? { page: "AI Subtitle Translator", tone: "bad", title: notice.title || "It stopped", text: notice.error, action: "See what happened", count: 0, stay: 14 }
        : { page: "AI Subtitle Translator", tone: "good", title: notice.title || "It is done", text: "It is ready. You can watch it in Greek.", action: "Open it", count: 0, stay: 10 };
    case "questSignedOut":
      return { page: "Discord Quests", tone: "bad", title: "Discord signed MYLE out", text: "Auto-Pilot waits until you connect your account again.", action: "Connect again", count: 0, stay: 14 };
  }
}
