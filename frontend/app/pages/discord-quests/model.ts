// The pure part of the Discord Quests page: what a quest is called, how its
// numbers read, which tab and filter it belongs to, and what its one button
// does. Kept out of the components so it can be tested on its own
// (`scripts/tests/discord-quests.test.mjs`).
import type { Quest, QuestAccess, QuestMethod, QuestStatus, QuestTask, SessionSnapshot } from "./api";

export type StatusTab = "all" | "available" | "inProgress" | "readyToClaim" | "completed";
export type TypeTab = "all" | "pcVideo" | "mobileVideo" | "play" | "stream";
/** A quest's own type, which is the type filter without "All types". */
export type TaskGroup = Exclude<TypeTab, "all"> | "activity" | "other";

export const STATUS_TABS: readonly { id: StatusTab; label: string }[] = [
  { id: "all", label: "All" },
  { id: "available", label: "Available" },
  { id: "inProgress", label: "In progress" },
  { id: "readyToClaim", label: "Ready to claim" },
];

/** Whether this page can finish a quest by itself: videos and game processes. */
export function isAutomatable(quest: Quest): boolean {
  return (
    quest.task === "watchVideo" ||
    quest.task === "watchVideoOnMobile" ||
    quest.task === "playOnDesktop" ||
    quest.task === "streamOnDesktop"
  );
}

/** The quests the page cannot finish, which it hides unless asked. */
export function withoutUnsupported(quests: readonly Quest[]): Quest[] {
  return quests.filter(isAutomatable);
}

/** How many cannot be finished from a PC: an activity, a console, an unknown task. */
export function unsupportedCount(quests: readonly Quest[]): number {
  return quests.length - withoutUnsupported(quests).length;
}
/** What a card's own artwork and reward chip need, without the settled ones. */
export function withoutSettled(quests: readonly Quest[]): Quest[] {
  return quests.filter((quest) => quest.status !== "completed" && quest.status !== "expired");
}

/** How many the page is hiding: the claimed and the expired. */
export function settledCount(quests: readonly Quest[]): number {
  return quests.length - withoutSettled(quests).length;
}

export const TYPE_OPTIONS: readonly { value: TypeTab; label: string }[] = [
  { value: "all", label: "All types" },
  { value: "pcVideo", label: "PC Video" },
  { value: "mobileVideo", label: "Mobile Video" },
  { value: "play", label: "Play" },
  { value: "stream", label: "Stream" },
];

const TASK_LABELS: Record<QuestTask, string> = {
  watchVideo: "PC Video",
  watchVideoOnMobile: "Mobile Video",
  playOnDesktop: "Play",
  streamOnDesktop: "Stream",
  playActivity: "Discord Activity",
  achievementInActivity: "Activity Achievement",
  playOnXbox: "Xbox",
  playOnPlaystation: "PlayStation",
  unknown: "Unknown task",
};

/** What the card's task chip says. */
export function taskLabel(task: QuestTask): string {
  return TASK_LABELS[task] ?? "Unknown task";
}

/** Which of the page's type filters a quest belongs to. */
export function taskGroup(task: QuestTask): TaskGroup {
  switch (task) {
    case "watchVideo":
      return "pcVideo";
    case "watchVideoOnMobile":
      return "mobileVideo";
    case "playOnDesktop":
      return "play";
    case "streamOnDesktop":
      return "stream";
    case "playActivity":
      return "activity";
    case "achievementInActivity":
      return "other";
    default:
      return "other";
  }
}

/** The badge the live card shows while a quest runs. */
export function methodLabel(method: QuestMethod | null): string | null {
  switch (method) {
    case "pcVideo":
      return "PC Video Heartbeat";
    case "mobileVideo":
      return "Mobile Video Heartbeat";
    case "gameProcess":
      return "Process Spoof";
    case "discordActivity":
      return "Discord Activity";
    case "unsupported":
      return "Not supported";
    default:
      return null;
  }
}

/** "45s", "6 minutes", "2 hours 5 minutes": a length of time as words. */
export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return "—";
  }
  if (seconds < 60) {
    return `${Math.round(seconds)}s`;
  }
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) {
    return minutes === 1 ? "1 minute" : `${minutes} minutes`;
  }
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  const hourPart = hours === 1 ? "1 hour" : `${hours} hours`;
  return rest === 0 ? hourPart : `${hourPart} ${rest} min`;
}

/** "04:12", "1:04:12": the clock under the live bar. */
export function formatClock(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = total % 60;
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, "0")}:${String(rest).padStart(2, "0")}`
    : `${String(minutes).padStart(2, "0")}:${String(rest).padStart(2, "0")}`;
}

/** "~3 min left", "almost done", "done". */
export function formatEta(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds)) {
    return "counting time";
  }
  if (seconds <= 0) {
    return "done";
  }
  if (seconds < 45) {
    return "almost done";
  }
  if (seconds < 3600) {
    return `~${Math.ceil(seconds / 60)} min left`;
  }
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.round((seconds % 3600) / 60);
  return minutes === 0 ? `~${hours} h left` : `~${hours} h ${minutes} min left`;
}

/** "ends in 3 h", "ends tomorrow", "expired", "no end date". */
export function expiryLabel(expiresAt: number | null, now: number): string {
  if (expiresAt === null) {
    return "No end date";
  }
  const left = expiresAt - now;
  if (left <= 0) {
    return "Expired";
  }
  if (left < 3600) {
    const minutes = Math.max(1, Math.ceil(left / 60));
    return `Ends in ${minutes} min`;
  }
  if (left < 86_400) {
    return `Ends in ${Math.round(left / 3600)} h`;
  }
  const days = Math.round(left / 86_400);
  return days === 1 ? "Ends tomorrow" : `Ends in ${days} days`;
}

/** "2 min of 5 min" under a card's progress bar. */
export function progressLabel(quest: Quest): string {
  if (quest.targetSeconds <= 0) {
    return "Discord did not say how long this takes";
  }
  const done = quest.progressSeconds > 0 ? formatDuration(quest.progressSeconds) : "0 min";
  return `${done} of ${formatDuration(quest.targetSeconds)}`;
}

/** "How the page's tabs are counted." */
export function countByStatus(quests: readonly Quest[]): Record<StatusTab, number> {
  const counts: Record<StatusTab, number> = {
    all: quests.length,
    available: 0,
    inProgress: 0,
    readyToClaim: 0,
    completed: 0,
  };
  for (const quest of quests) {
    const status: QuestStatus = quest.status;
    if (status === "available") counts.available += 1;
    else if (status === "inProgress") counts.inProgress += 1;
    else if (status === "readyToClaim") counts.readyToClaim += 1;
    else if (status === "completed") counts.completed += 1;
    // An expired quest still counts under All, and nowhere else.
  }
  return counts;
}

/** Whether a quest belongs under the current tab, type and search. */
export function matchesFilters(quest: Quest, tab: StatusTab, type: TypeTab, search: string): boolean {
  if (tab !== "all" && quest.status !== tab) {
    return false;
  }
  if (type !== "all" && taskGroup(quest.task) !== type) {
    return false;
  }
  const query = search.trim().toLowerCase();
  if (!query) {
    return true;
  }
  return `${quest.gameName} ${quest.questName} ${taskLabel(quest.task)}`.toLowerCase().includes(query);
}

const ORDER: Record<QuestStatus, number> = {
  readyToClaim: 0,
  inProgress: 1,
  available: 2,
  completed: 3,
  expired: 4,
};

/** Claimable ones first, then what is running, what can be accepted, and the rest. */
export function sortForPage(quests: readonly Quest[]): Quest[] {
  return [...quests].sort((left, right) => {
    const byStatus = ORDER[left.status] - ORDER[right.status];
    if (byStatus !== 0) return byStatus;
    const leftEnd = left.expiresAt ?? Number.MAX_SAFE_INTEGER;
    const rightEnd = right.expiresAt ?? Number.MAX_SAFE_INTEGER;
    if (leftEnd !== rightEnd) return leftEnd - rightEnd;
    return left.gameName.localeCompare(right.gameName);
  });
}

/** The page's cards, filtered and ordered. */
export function visibleQuests(quests: readonly Quest[], tab: StatusTab, type: TypeTab, search: string): Quest[] {
  return sortForPage(quests.filter((quest) => matchesFilters(quest, tab, type, search)));
}

export type QuestAction =
  | "enroll"
  | "start"
  | "running"
  | "paused"
  | "claim"
  | "done"
  | "expired"
  | "console"
  | "activity"
  | "achievement"
  | "unresolved"
  | "unsupported";

/** What the card's one button does, given what is running. */
export function primaryAction(quest: Quest, session: SessionSnapshot | null): QuestAction {
  const active = session?.quest;
  if (active && active.id === quest.id) {
    return session?.state === "paused" ? "paused" : "running";
  }
  if (quest.status === "expired") return "expired";
  if (quest.claimed) return "done";
  if (quest.completed) return "claim";
  // A console quest is for an Xbox or a PlayStation: nothing on this PC can count it.
  if (quest.task === "playOnXbox" || quest.task === "playOnPlaystation") return "console";
  if (quest.task === "unknown") return "unsupported";
  if (!quest.enrolled) return "enroll";
  // An activity quest counts while an activity runs in a voice channel, which
  // only the user can start; this page cannot do it for them.
  if (quest.task === "playActivity") return "activity";
  // An achievement inside an activity has to be earned by playing it.
  if (quest.task === "achievementInActivity") return "achievement";
  // A process quest needs the program Discord expects, and Discord does not
  // publish one for every game.
  if ((taskGroup(quest.task) === "play" || taskGroup(quest.task) === "stream") && !quest.executable) {
    return "unresolved";
  }
  return "start";
}

/** The label on that button. */
export function actionLabel(action: QuestAction): string {
  switch (action) {
    case "enroll":
      return "Enroll";
    case "start":
      return "Start";
    case "running":
      return "Running";
    case "paused":
      return "Paused";
    case "claim":
      return "Claim in Discord";
    case "done":
      return "Claimed";
    case "expired":
      return "Expired";
    case "console":
      return "Console only";
    case "activity":
      return "Launch in Discord";
    case "achievement":
      return "Launch in Discord";
    case "unresolved":
      return "Open in Discord";
    case "unsupported":
      return "Not supported";
  }
}

export function opensInDiscord(action: QuestAction): boolean {
  return action === "claim" || action === "activity" || action === "achievement" || action === "unresolved";
}

/** Whether the button can be pressed. */
export function actionEnabled(action: QuestAction): boolean {
  return action === "enroll" || action === "start" || opensInDiscord(action);
}

/** Why a card cannot act on its own, in one line, or nothing. */
export function actionNote(action: QuestAction): string | null {
  switch (action) {
    case "console":
      return "This quest counts on an Xbox or a PlayStation, so a PC cannot finish it.";
    case "activity":
      return "Only Discord can run this activity. The button opens Discord at its Quests page, where Launch Quest lives; the progress then shows here.";
    case "achievement":
      return "An achievement inside a Discord activity, played for real. The button opens Discord at the quest; the progress then shows here.";
    case "unresolved":
      return "The quest details are missing the game executable. Open Discord for the official play instructions.";
    case "claim":
      return "Discord wants a captcha for this reward, and only a person can answer one. The button opens Discord at its Quests page; the reward is claimed there.";
    case "unsupported":
      return "Discord is asking for a task this page does not know how to finish.";
    default:
      return null;
  }
}

/** A Discord token is three dot-separated parts, the middle one short. */
const TOKEN_SHAPE = /^[\w-]{20,}\.[\w-]{4,}\.[\w-]{20,}$/;

/** Whether what is in the field is shaped like a Discord token. */
export function looksLikeToken(value: string): boolean {
  return TOKEN_SHAPE.test(value.trim());
}

/**
 * A token pasted from a browser is usually wrapped: a whole `Copy as cURL`, an
 * `authorization:` line, quotes, or `Bearer `. All of that is unwrapped here, so
 * the field only ever holds the token itself.
 */
export function parseTokenInput(raw: string): string {
  let value = raw.replace(/\r/g, "");
  const header = value.match(/authorization["']?\s*:\s*["']?(?:Bearer\s+)?([^\s"',;]+)/i);
  if (header) {
    value = header[1];
  } else {
    const curl = value.match(/-H\s+["']authorization:\s*([^"']+)["']/i);
    if (curl) value = curl[1];
  }
  // Strip quotes and stray whitespace first, so a quoted token is still found.
  value = value.replace(/^["'\s]+/, "").replace(/["'`,;\s]+$/, "");
  value = value.split(/\s+/).find((part) => TOKEN_SHAPE.test(part)) ?? value;
  return value
    .replace(/^Bearer\s+/i, "")
    .replace(/["'`,;]+$/g, "")
    .trim();
}

/** A quest's picture, or nothing: the card draws its own then. */
export function artworkOf(quest: Quest): string | null {
  return quest.imageUrl && /^https?:\/\//i.test(quest.imageUrl) ? quest.imageUrl : null;
}

/** What a bar should show right now. */
export interface LiveProgress {
  seconds: number;
  fraction: number;
  etaSeconds: number | null;
  /** True when the seconds were counted forward from Discord's last word. */
  extrapolated: boolean;
}

/**
 * Discord reports a video quest's progress only when it answers a timestamp, and
 * a game quest's in bursts, so a bar drawn from those numbers alone jumps every
 * ten to sixty seconds. A video quest counts real time, so the seconds since the
 * last report can be added to it safely; a game quest's cannot, and is left at
 * Discord's own number.
 */
export function liveProgress(
  quest: Quest | null,
  session: SessionSnapshot | null,
  lastReportAt: number,
  now: number,
): LiveProgress {
  if (!quest) {
    return { seconds: 0, fraction: 0, etaSeconds: null, extrapolated: false };
  }
  const active = session?.quest?.id === quest.id ? session : null;
  const target = quest.targetSeconds > 0 ? quest.targetSeconds : active?.targetSeconds ?? 0;
  let seconds = active ? active.progressSeconds : quest.progressSeconds;
  const video = quest.task === "watchVideo" || quest.task === "watchVideoOnMobile";
  const extrapolated = video && active?.state === "running" && lastReportAt > 0;
  if (extrapolated) {
    seconds += Math.max(0, (now * 1000 - lastReportAt) / 1000);
  }
  seconds = Math.max(0, Math.min(seconds, target > 0 ? target : seconds));
  return {
    seconds,
    fraction: target > 0 ? Math.max(0, Math.min(1, seconds / target)) : 0,
    etaSeconds: target > 0 ? Math.max(0, Math.round(target - seconds)) : null,
    extrapolated,
  };
}

/** Something to show instead of the list, when Discord itself is holding it back. */
export interface Restriction {
  title: string;
  text: string;
}

function formatDay(seconds: number): string {
  return new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(seconds * 1000),
  );
}

/**
 * What Discord's own access fields mean right now, if anything. Both can be
 * null while the list is simply empty: that is Discord having nothing to offer,
 * not a restriction, and the page says so with a different sentence.
 */
export function restrictionOf(access: QuestAccess | null, now: number): Restriction | null {
  if (!access) {
    return null;
  }
  if (access.suspendedUntil !== null && access.suspendedUntil > now) {
    return {
      title: "Discord has paused quests for this account",
      text: `Discord is not showing this account any quests until ${formatDay(access.suspendedUntil)}. It is Discord's own limit, not MYLE's: the Discord client will show the same.`,
    };
  }
  if (access.enrolmentBlockedUntil !== null && access.enrolmentBlockedUntil > now) {
    return {
      title: "New quests cannot be accepted yet",
      text: `Discord blocks accepting new quests on this account until ${formatDay(access.enrolmentBlockedUntil)}. Quests already accepted can still be finished here.`,
    };
  }
  return null;
}
