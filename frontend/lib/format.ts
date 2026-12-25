// Sizes and times as the pages show them.
import { now } from "./clock";
export function formatBytes(bytes: number, base: 1000 | 1024 = 1024): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= base && unit < units.length - 1) {
    value /= base;
    unit++;
  }
  const decimals = unit === 0 ? 0 : value >= 100 ? 0 : 1;
  return `${value.toFixed(decimals)} ${units[unit]}`;
}
function toDate(value: number | string): Date {
  return new Date(typeof value === "number" && value < 10_000_000_000 ? value * 1000 : value);
}
const dateTimeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
const dayFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
// These words go into sentences of the app's own, so they are in its language.
const relativeFormat = new Intl.RelativeTimeFormat("en", { numeric: "auto" });
export function formatDate(value: number | string | null): string {
  if (value === null) return "Never";
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "Unknown";
  return dateTimeFormat.format(date);
}
/** "just now", "5 minutes ago", "yesterday", "3 days ago"; the day itself after a month. For the middle of a sentence. It goes on by itself while it is on screen. */
export function ago(value: number | string | null): string {
  if (value === null) return "never";
  const date = toDate(value);
  if (Number.isNaN(date.getTime())) return "at an unknown time";
  const seconds = (now() - date.getTime()) / 1000;
  // Another device's clock may be a little ahead.
  if (seconds > -60 && seconds < 60) return "just now";
  if (seconds < 0 || seconds >= 30 * 86_400) return dayFormat.format(date);
  return seconds < 3_600
    ? relativeFormat.format(-Math.round(seconds / 60), "minute")
    : seconds < 86_400
      ? relativeFormat.format(-Math.round(seconds / 3_600), "hour")
      : relativeFormat.format(-Math.round(seconds / 86_400), "day");
}
/** The same where it stands by itself: "Just now", "5 minutes ago". */
export function formatRelative(value: number | string | null): string {
  const text = ago(value);
  return text.charAt(0).toUpperCase() + text.slice(1);
}
/** How long: "42s", "3m 5s", "2h 10m". */
export function formatDuration(seconds: number): string {
  const whole = Math.max(0, Math.round(seconds)), minutes = Math.floor(whole / 60);
  const pair = (big: string, small: number, unit: string) => (small ? `${big} ${small}${unit}` : big);
  if (whole < 60) return `${whole}s`;
  if (minutes < 60) return pair(`${minutes}m`, whole % 60, "s");
  return pair(`${Math.floor(minutes / 60)}h`, minutes % 60, "m");
}
/** A place in a video, or a stopwatch: "0:05", "12:41", "1:01:01". */
export function formatClock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds)), two = (value: number) => String(value).padStart(2, "0");
  const hours = Math.floor(whole / 3_600), minutes = Math.floor(whole / 60) % 60;
  return `${hours ? `${hours}:${two(minutes)}` : minutes}:${two(whole % 60)}`;
}
/** "4 s left", "3 min left". */
export function formatLeft(seconds: number): string {
  return seconds < 60 ? `${Math.max(1, Math.ceil(seconds))} s left` : `${Math.ceil(seconds / 60)} min left`;
}
export interface Transfer { downloaded: number; total: number | null; perSecond: number | null }
/** The time a download still needs; "" while that is not known. */
export function formatRemaining({ downloaded, total, perSecond }: Transfer): string {
  return perSecond && total && downloaded < total ? formatLeft((total - downloaded) / perSecond) : "";
}
/** What a download says of itself, as far as it is known: "5.7 MB of 13.6 MB · 2.1 MB/s". */
export function formatAmount({ downloaded, total, perSecond }: Transfer): string {
  const amount = total ? `${formatBytes(downloaded)} of ${formatBytes(total)}` : formatBytes(downloaded);
  return perSecond ? `${amount} · ${formatBytes(perSecond)}/s` : amount;
}
/** Both in one line: "5.7 MB of 13.6 MB · 2.1 MB/s · 4 s left". */
export function formatTransfer(transfer: Transfer): string {
  return [formatAmount(transfer), formatRemaining(transfer)].filter(Boolean).join(" · ");
}
