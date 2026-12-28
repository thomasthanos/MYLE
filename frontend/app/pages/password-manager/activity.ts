// What a line of the activity says.
import type { ActivityEvent } from "./api";
import { specOf } from "./kinds";

const VERBS: Record<ActivityEvent["what"], string> = {
  shown: "Showed", copied: "Copied", filled: "Filled in", signedIn: "Signed in with the passkey", added: "Added", changed: "Changed",
  deleted: "Deleted", restored: "Brought back", exported: "Exported", sent: "Sent", other: "Used",
};
/** The part of the entry it was about, as it reads in a sentence. */
function partOf(field: string): string {
  const spec = specOf(field);
  if (spec) return `the ${spec.label[0].toLowerCase()}${spec.label.slice(1)}`;
  return { username: "the user name", website: "the website", password: "the password", totp: "the 2FA code", notes: "the notes", files: "its files", history: "the earlier passwords", "": "" }[field] ?? `“${field}”`;
}
/** "Copied the password", "Filled in the 2FA code on github.com". */
export function sayEvent(event: ActivityEvent): string {
  if (event.what === "signedIn" && event.field === "sshKey.private") return `Signed with it for ${event.place}`;
  const changedKey = event.what === "changed" && event.field === "totp" ? "the 2FA key" : partOf(event.field);
  return [VERBS[event.what] ?? VERBS.other, changedKey, event.what === "sent" && "by a link", event.place && `${event.place.includes(".") ? "on" : "in"} ${event.place}`].filter(Boolean).join(" ");
}
/** "Today", "Yesterday", or the date, for the lines under it. */
export function dayOf(at: number, now = new Date()): string {
  const date = new Date(at * 1000);
  const midnight = (day: Date) => new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(date)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  return date.toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long" });
}
