// How Software Health sorts what it found: by what each thing asks of the user, not by where it was found.
import type { Finding, HealthAction, HealthModule } from "./health.svelte";

type Part = "cleanup" | "controls";
/** The eight scans (backend/src/cleaner/health/), as the page calls them. */
export const MODULES: { id: HealthModule; part: Part; title: string; hint: string }[] = [
  { id: "leftovers", part: "cleanup", title: "Leftovers", hint: "Folders and Registry entries of programs that are gone" },
  { id: "broken", part: "cleanup", title: "Broken uninstalls", hint: "Programs Windows lists although their uninstaller is missing" },
  { id: "redundant", part: "cleanup", title: "Caches and logs", hint: "Files that known programs make again when they need them" },
  { id: "installers", part: "cleanup", title: "Old setup files", hint: "Installers over a week old, in Downloads and the temporary files" },
  { id: "hibernation", part: "controls", title: "Start-up and background", hint: "What starts with Windows, and what keeps running" },
  { id: "permissions", part: "controls", title: "Permissions", hint: "Who may use the camera, the microphone and your location" },
  { id: "notifications", part: "controls", title: "Notifications", hint: "Apps and websites that may interrupt you" },
  { id: "suspicious", part: "controls", title: "Worth a look", hint: "Unsigned programs, and extensions from outside the stores" },
];
export const CLEANUP_MODULES = new Set<HealthModule>(MODULES.filter((m) => m.part === "cleanup").map((m) => m.id));

/** What the page can show: one part, one of its scans, or what was changed before. */
export type View = Part | HealthModule | "history";
export const modulesOf = (view: View): HealthModule[] => MODULES.filter((m) => m.id === view || m.part === view).map((m) => m.id);

/** One change to ask for; "auto" lets the backend choose the action or keep the item. */
export interface BatchItem { id: string; action: HealthAction | "auto" }

/** Something can be done about it, by this copy of MYLE. */
export const cleanable = (f: Finding) => CLEANUP_MODULES.has(f.module) && !!f.cleanupAction && f.actions.length > 0 && f.blocked?.kind !== "admin";

export function search(rows: Finding[], query: string): Finding[] {
  const words = query.trim().toLocaleLowerCase();
  return words ? rows.filter((f) => `${f.title} ${f.app ?? ""} ${f.path ?? ""}`.toLocaleLowerCase().includes(words)) : rows;
}

export interface Group {
  id: string;
  title: string;
  note?: string;
  rows: Finding[];
  /** Folded away until it is opened: nothing in it needs doing. */
  folded?: boolean;
  /** What can be done to all of them at once, and how the button says it. */
  all?: { action: HealthAction; label: string };
}

type Place = "failed" | "safe" | "open" | "look" | "admin" | "info";
const PLACES: { id: Place; title: string; note?: string; folded?: boolean }[] = [
  { id: "failed", title: "Not cleaned", note: "Each one says why" },
  { id: "safe", title: "Safe to clean", note: "Nobody misses these" },
  { id: "open", title: "In use by a program", note: "MYLE can close it first, and asks before it does" },
  { id: "look", title: "Look first", note: "Most likely left over. Open one to see what is known about it" },
  { id: "admin", title: "Only an administrator can clean these" },
  { id: "info", title: "Only to know", note: "Nothing to do about these", folded: true },
];
function placeOf(f: Finding, failures: Record<string, string>): Place {
  if (!f.actions.length) return "info";
  if (f.blocked?.kind === "admin") return "admin";
  if (failures[f.id]) return "failed";
  if (!f.recommended) return "look";
  return f.blocked ? "open" : "safe";
}
/** What is on comes first, then the largest. Done once, when a scan comes in: a row stays where it is when it is switched. */
export const inOrder = (rows: Finding[]) => [...rows].sort((a, b) => Number(b.enabled ?? false) - Number(a.enabled ?? false) || (b.size ?? 0) - (a.size ?? 0) || a.title.localeCompare(b.title));
/** The cleanup results. `failures`: why something stayed when it was to go. */
export function cleanupGroups(rows: Finding[], failures: Record<string, string>): Group[] {
  const sorted = inOrder(rows);
  return PLACES.map((place) => ({ ...place, rows: sorted.filter((f) => placeOf(f, failures) === place.id) })).filter((group) => group.rows.length);
}

const KINDS: { module: HealthModule; id: string; title: string; note?: string; flags: string[]; all?: Group["all"] }[] = [
  { module: "hibernation", id: "startup", title: "Start with Windows", flags: ["Startup", "Startup folder"], all: { action: "disable", label: "Turn all off" } },
  { module: "hibernation", id: "services", title: "Services that start with Windows", flags: ["Service"] },
  { module: "hibernation", id: "running", title: "In the background right now", note: "With the memory each one takes", flags: ["Process"] },
  { module: "permissions", id: "camera", title: "Camera", flags: ["Camera"], all: { action: "revoke", label: "Block all" } },
  { module: "permissions", id: "microphone", title: "Microphone", flags: ["Microphone"], all: { action: "revoke", label: "Block all" } },
  { module: "permissions", id: "location", title: "Location", flags: ["Location"], all: { action: "revoke", label: "Block all" } },
  { module: "permissions", id: "background", title: "Running while they are not open", flags: ["Background"], all: { action: "revoke", label: "Block all" } },
  { module: "notifications", id: "apps", title: "Apps", flags: ["Windows"], all: { action: "mute", label: "Mute all" } },
  { module: "notifications", id: "websites", title: "Websites", flags: ["Website"], all: { action: "block", label: "Block all" } },
  { module: "suspicious", id: "extensions", title: "Browser extensions", flags: ["Extension"] },
  { module: "suspicious", id: "unsigned", title: "Unsigned programs that start with Windows", flags: ["Startup"], all: { action: "disable", label: "Turn all off" } },
  { module: "suspicious", id: "tasks", title: "Unsigned programs that Windows runs on a schedule", flags: ["Scheduled task"], all: { action: "disable", label: "Turn all off" } },
];
/** What programs may do, by kind. */
export function controlGroups(rows: Finding[]): Group[] {
  const kindOf = (f: Finding) => KINDS.find((kind) => kind.module === f.module && kind.flags.includes(f.flags[0]))?.id ?? "other";
  // One of no kind known here is shown all the same.
  return [...KINDS, { id: "other", title: "Other", all: undefined, note: undefined }].map(({ all, note, id, title }) => {
    const mine = rows.filter((f) => kindOf(f) === id);
    const programs = programsOf(mine);
    return {
      id, title, rows: mine,
      note: programs.length ? `${named(programs)} ${programs.length === 1 ? "has" : "have"} to close for a change here` : note,
      // One is switched by itself.
      all: all && switchable(mine, all.action).length > 1 ? all : undefined,
    };
  }).filter((group) => group.rows.length);
}
export const switchable = (rows: Finding[], action: HealthAction) => rows.filter((f) => f.actions.includes(action) && f.blocked?.kind !== "admin");

/** What the chosen ones ask for. */
export function cleanupPlan(rows: Finding[], selected: ReadonlySet<string>, overrides: Record<string, HealthAction>): { id: string; action: HealthAction }[] {
  return rows.filter((f) => selected.has(f.id) && cleanable(f)).map((f) => ({
    id: f.id,
    action: overrides[f.id] && f.actions.includes(overrides[f.id]) ? overrides[f.id] : f.cleanupAction!,
  }));
}
/** What may go without a question: files that surely nobody misses, and the Recycle Bin gives back. */
export function needsNoQuestion(rows: Finding[], plan: BatchItem[]): boolean {
  const actions = new Map(plan.map((item) => [item.id, item.action]));
  return rows.filter((f) => actions.has(f.id)).every((f) => f.recommended && !f.blocked && actions.get(f.id) === "recycle");
}
/** The programs that have to close before these can be cleaned or changed, each once. */
export const programsOf = (rows: Finding[]) => [...new Set(rows.flatMap((f) => (f.blocked?.kind === "program" ? [f.blocked.name] : [])))].sort();

const list = new Intl.ListFormat("en-GB");
/** "Discord", "Discord and Steam", "Discord, Slack and Steam". */
export const named = (names: string[]) => list.format(names);
/** "Discord is open", "Discord and Steam are open". */
export const areOpen = (names: string[]) => `${named(names)} ${names.length === 1 ? "is" : "are"} open`;
export const items = (count: number) => `${count.toLocaleString("en-US")} ${count === 1 ? "item" : "items"}`;
