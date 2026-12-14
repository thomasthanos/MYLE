// What the user watched, as backend/src/subtitle_translator/watched.rs keeps it for their account.
import { invoke } from "@tauri-apps/api/core";

/** Times are in milliseconds: `resume` and `duration` in the video, `at` and `marked` since 1970 (0 is never). */
export type Watch = { resume: number; duration: number; watched: boolean; at: number; marked: number };
export type WatchList = { episodes: Watch[]; preferences: { speed: number; autoNext: boolean } | null };

/** Sent when something here changed, also from another PC. */
export const WATCH_EVENT = "subtitle-watch-changed";
/** The player's own choices on this PC. */
export const playerKey = "myle.subtitle-player.v1";

export const watchApi = {
  list: (paths: string[]) => invoke<WatchList>("subtitle_translator_watch_list", { paths }),
  save: (path: string, position: number, duration: number, ended: boolean, sync: boolean) =>
    invoke<void>("subtitle_translator_watch_save", { path, position: Math.max(0, Math.round(position)), duration: Math.max(0, Math.round(duration)), ended, sync }),
  mark: (path: string, watched: boolean) => invoke<void>("subtitle_translator_watch_mark", { path, watched }),
  preferences: (speed: number, autoNext: boolean) => invoke<void>("subtitle_translator_watch_preferences", { speed, autoNext }),
  refresh: () => invoke<void>("subtitle_translator_watch_refresh"),
};

export function percentOf(position: number, duration: number): number {
  return duration > 0 ? Math.min(100, Math.max(0, (100 * position) / duration)) : 0;
}

/**
 * Where to go on: the episode played last while it is unfinished, else the next one
 * not watched. Null when nothing was started, or nothing is left.
 */
export function nextEpisode(episodes: readonly Watch[]): number | null {
  let last = -1;
  episodes.forEach(({ at }, index) => { if (at > 0 && (last < 0 || at >= episodes[last].at)) last = index; });
  if (last < 0) return null;
  const { watched, resume, duration } = episodes[last];
  if (!watched || (resume > 0 && percentOf(resume, duration) < 90)) return last;
  const after = episodes.findIndex((episode, index) => index > last && !episode.watched);
  const next = after < 0 ? episodes.findIndex((episode) => !episode.watched) : after;
  return next < 0 ? null : next;
}

export function clock(ms: number): string {
  const seconds = Math.floor(ms / 1000);
  const hours = Math.floor(seconds / 3600);
  const minute = String(Math.floor(seconds / 60) % 60);
  return (hours ? hours + ":" + minute.padStart(2, "0") : minute) + ":" + String(seconds % 60).padStart(2, "0");
}

type Earlier = { positions?: Record<string, number>; progress?: Record<string, number> };

/** Progress used to be kept in this page's own storage. */
export function earlierProgress({ positions = {}, progress = {} }: Earlier) {
  const whole = (value: unknown) => typeof value === "number" && Number.isFinite(value) ? Math.max(0, Math.round(value)) : 0;
  return [...new Set([...Object.keys(positions), ...Object.keys(progress)])]
    .map((path) => ({ path, position: whole(positions[path]), percent: whole(progress[path]) }));
}

/** Takes that progress over, once. What fails is tried again the next time. */
export async function bringEarlierProgress(): Promise<void> {
  try {
    const { positions, progress } = JSON.parse(localStorage.getItem(playerKey) ?? "{}") as Earlier;
    if (!positions && !progress) return;
    await invoke("subtitle_translator_watch_import", { earlier: earlierProgress({ positions, progress }) });
    const rest = JSON.parse(localStorage.getItem(playerKey) ?? "{}") as Earlier;
    delete rest.positions;
    delete rest.progress;
    localStorage.setItem(playerKey, JSON.stringify(rest));
  } catch { /* It stays where it is. */ }
}
