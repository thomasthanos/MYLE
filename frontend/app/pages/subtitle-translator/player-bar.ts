// When the player's bar shows in fullscreen. It covers the subtitles, so only
// for whoever goes for it: with the pointer low in the picture, or with a key
// that is about it. Times are in milliseconds.

/** The pointer rests on the bar. */
export const REST = 3000;
/** The pointer has left the bar's part of the picture. */
export const LEAVE = 300;
/** Something about the time changed, or fullscreen just began. */
export const GLANCE = 1200;
/** The cursor alone, after the last move. */
export const CURSOR = 1500;

/** How long a key shows the bar; 0 leaves it as it is, as for the volume keys and Alt+Z. */
export function barForKey(key: string, inBar = false): number {
  if (key === "Tab") return REST;
  if (inBar && [" ", "Enter", "Home", "End", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(key)) return REST;
  return key === "ArrowLeft" || key === "ArrowRight" ? GLANCE : 0;
}

/** From which height of the picture on the pointer is after the bar, in the screen's pixels. */
export function barZone(picture: number, bar: number, inset: number, ratio: number): number {
  const reach = Math.min(picture / 3, bar + inset + 36);
  return Math.round((picture - reach) * ratio);
}
