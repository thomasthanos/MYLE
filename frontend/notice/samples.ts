// What `/notice.html?kind=…` shows in a browser, where there is no backend to ask.
import type { NoticeData, NoticeKind } from "./view";

export function sample(query: URLSearchParams): NoticeData {
  const kind = (query.get("kind") as NoticeKind | null) ?? "backedUp";
  const now = Date.now() / 1000;
  return {
    kind,
    games: kind === "backedUp" ? 3 : kind === "failed" ? 4 : 0,
    titles: ["Hades II", "Dying Light 2 Stay Human", "Roblox"],
    failed: kind === "failed" ? ["Hades II"] : [],
    error: null,
    at: now,
    offer: { game: "Dying Light 2 Stay Human", endsAt: now + 90_000, more: 2, label: "Free weekend", cover: query.get("cover") },
    title: kind === "videoReady" ? "Demon Slayer: The Full Movie" : "Hades II",
    questCount: 1,
    navy: query.has("navy"),
  };
}
