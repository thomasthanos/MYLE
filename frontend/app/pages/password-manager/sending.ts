// How a link that was sent stands, in words.
import type { SentLink } from "./api";

/** "once", "3 times". */
export const opensText = (times: number) => (times === 1 ? "once" : `${times} times`);

/** How long until `at`: "40 minutes", "1 day". */
export function leftUntil(at: string, now = Date.now()): string {
  const minutes = Math.max(1, Math.round((Date.parse(at) - now) / 60_000));
  const [count, unit] = minutes < 60 ? [minutes, "minute"] : minutes < 48 * 60 ? [Math.round(minutes / 60), "hour"] : [Math.round(minutes / 1440), "day"];
  return `${count} ${unit}${count === 1 ? "" : "s"}`;
}
/** For how long a link was made. */
export const lastsText = (link: SentLink) => leftUntil(link.expiresAt, Date.parse(link.createdAt));

export const isOver = (link: SentLink, now = Date.now()) => link.opensLeft <= 0 || Date.parse(link.expiresAt) <= now;

/** The line under a link in the list. */
export function standing(link: SentLink, now = Date.now()): string {
  const opened = link.opened ? `opened ${opensText(link.opened)}` : "not opened";
  if (link.opensLeft <= 0) {
    // Ended by wrong passwords, not by being read.
    return link.wrong >= 10 ? `Closed after ${link.wrong} wrong passwords, ${opened}` : `Over: ${opened}`;
  }
  if (isOver(link, now)) return `Its time passed: ${opened}`;
  const tried = link.wrong ? `, ${link.wrong} wrong ${link.wrong === 1 ? "password" : "passwords"} tried` : "";
  return `${opened[0].toUpperCase()}${opened.slice(1)}${tried}. Opens ${link.opened ? `${link.opensLeft} more ${link.opensLeft === 1 ? "time" : "times"}` : opensText(link.opensLeft)}, for ${leftUntil(link.expiresAt, now)}`;
}
