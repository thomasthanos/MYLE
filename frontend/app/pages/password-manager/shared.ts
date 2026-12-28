// Words about shared vaults, apart from the screens that show them.
import type { EmergencyAccess, Preview, SpaceInfo, SpaceRole, Summary } from "./api";

export const ROLES: { value: SpaceRole; label: string; about: string }[] = [
  { value: "edit", label: "Can change", about: "Adds, changes and deletes entries" },
  { value: "view", label: "Can look", about: "Sees and copies everything, changes nothing" },
];

export function roleLabel(role: SpaceRole): string {
  return role === "owner" ? "Owner" : (ROLES.find((each) => each.value === role)?.label ?? "Can look");
}

/** "You and Ben", "You, Ben and Eva", "Only you". */
export function whoIsIn(space: SpaceInfo): string {
  const others = space.members.filter((member) => !member.you).map((member) => member.name);
  if (!others.length) return "Only you so far";
  const shown = others.length > 3 ? [...others.slice(0, 2), `${others.length - 2} others`] : others;
  return `You${shown.length > 1 ? `, ${shown.slice(0, -1).join(", ")}` : ""} and ${shown.at(-1)}`;
}

/** What an invitation is to, before the user says yes. */
export function inviteText({ purpose, from }: Preview): { title: string; text: string } {
  if (purpose.kind === "emergency") {
    return {
      title: `${from} wants you as an emergency contact`,
      text: `If something happens to them, you can ask for their passwords. They have ${purpose.days} ${purpose.days === 1 ? "day" : "days"} to say no; after that you can see them. Until then you see nothing.`,
    };
  }
  return {
    title: `${from} shares “${purpose.name}” with you`,
    text: purpose.role === "edit" ? "You see everything in it, and can add, change and delete." : "You see everything in it, and cannot change anything.",
  };
}

/** What moving these to a shared vault gives away besides what is seen; null: nothing. */
export function moveWarning(entries: Summary[]): string | null {
  const passkeys = entries.some((entry) => entry.passkeys.length);
  const keys = entries.some((entry) => entry.kind === "sshKey");
  if (!passkeys && !keys) return null;
  const what = passkeys && keys ? "passkeys and SSH keys" : passkeys ? "passkeys" : "SSH keys";
  return `${entries.length === 1 ? "Its" : "Their"} ${what} go along: everyone in that vault can sign in with them as you.`;
}

/** The entries whose passwords someone who left has seen: worth changing. */
export function seenBy(entries: Summary[], space: string): Summary[] {
  return entries.filter((entry) => entry.vault === space && (entry.hasPassword || entry.hasTotp || entry.kind === "wifi"));
}

/** How long an emergency contact may be made to wait. */
export const DAYS = [1, 3, 7, 14, 30];
export const daysText = (days: number) => `${days} ${days === 1 ? "day" : "days"}`;

/** Where an emergency access is: once the time is up, one that was asked for is open. */
export function stateOf(access: Pick<EmergencyAccess, "state" | "opensAt">, now = Date.now()): "ready" | "asked" | "open" {
  if (access.state === "asked" && access.opensAt && Date.parse(access.opensAt) <= now) return "open";
  return access.state;
}

export function whenText(at: string | null): string {
  return at ? new Date(at).toLocaleString(undefined, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" }) : "soon";
}
