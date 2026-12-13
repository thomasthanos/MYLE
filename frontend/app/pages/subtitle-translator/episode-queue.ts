type Episode = { stage: string; enhanced: boolean };

/** Translated and enhanced: nothing is left to make for this episode. */
export function isFinished(episode: Episode | undefined): boolean {
  return !!episode && episode.enhanced && episode.stage === "done";
}

/** What is checked when a folder opens: the episodes with something left to make. */
export function unfinished(episodes: readonly Episode[]): Set<number> {
  return new Set([...episodes.keys()].filter((index) => !isFinished(episodes[index])));
}

/** The checked episodes without those that got finished since `before`. Others stay as the user left them. */
export function dropFinished(checked: Set<number>, before: readonly Episode[], now: readonly Episode[]): Set<number> {
  const kept = [...checked].filter((index) => !isFinished(now[index]) || isFinished(before[index]));
  return kept.length === checked.size ? checked : new Set(kept);
}

/**
 * Which of the checked episodes an enhancement run takes: those without a finished
 * enhancement. An enhancement takes a long time, so one that is there already is not
 * made again, unless nothing else is checked.
 */
export function enhanceQueue(episodes: readonly { enhanced: boolean }[], checked: Iterable<number>): number[] {
  const all = [...checked].sort((left, right) => left - right);
  const remaining = all.filter((index) => !episodes[index]?.enhanced);
  return remaining.length ? remaining : all;
}
