// What the Discord Quests page sends to Rust, and what comes back. The shapes
// are the backend's own (`backend/src/discord_quests/models.rs`), camel-cased.
import { invoke } from "@tauri-apps/api/core";

export type QuestTask =
  | "watchVideo"
  | "watchVideoOnMobile"
  | "playOnDesktop"
  | "streamOnDesktop"
  | "playActivity"
  | "achievementInActivity"
  | "playOnXbox"
  | "playOnPlaystation"
  | "unknown";

export type QuestMethod = "pcVideo" | "mobileVideo" | "gameProcess" | "discordActivity" | "unsupported";
export type QuestStatus = "available" | "inProgress" | "readyToClaim" | "completed" | "expired";
export type RunState = "running" | "paused";

export interface Reward {
  name: string;
  kind: string | null;
}

export interface Quest {
  id: string;
  applicationId: string;
  gameName: string;
  questName: string;
  task: QuestTask;
  taskRaw: string;
  targetSeconds: number;
  progressSeconds: number;
  enrolled: boolean;
  completed: boolean;
  claimed: boolean;
  /** Unix seconds. */
  enrolledAt: number | null;
  expiresAt: number | null;
  reward: Reward;
  imageUrl: string | null;
  /** The game's square icon, for the tile beside its name. */
  iconUrl: string | null;
  /** The program Discord watches for, when it could be worked out. */
  executable: string | null;
  status: QuestStatus;
  progressRatio: number;
}

export interface AccountInfo {
  id: string;
  username: string;
  displayName: string;
  avatarUrl: string | null;
}

/** Discord's own limits on the account, from the same answer as the list. */
export interface QuestAccess {
  /** Unix seconds: until then Discord shows this account no quests at all. */
  suspendedUntil: number | null;
  /** Unix seconds: until then no new quest can be accepted. */
  enrolmentBlockedUntil: number | null;
  /** How many quests Discord left out of the answer. */
  excluded: number;
}

/** Everything one answer from Discord's quest list carries. */
export interface QuestPage {
  quests: Quest[];
  access: QuestAccess;
}

export interface Presence {
  running: boolean;
  ipc: boolean;
  pid: number | null;
  note: string | null;
}

export interface QueueItem {
  questId: string;
  gameName: string;
  task: QuestTask;
  targetSeconds: number;
  progressSeconds: number;
}

export interface SessionSnapshot {
  /** null when nothing is running. */
  state: RunState | null;
  autoPilot: boolean;
  quest: Quest | null;
  method: QuestMethod | null;
  startedAt: number | null;
  progressSeconds: number;
  targetSeconds: number;
  fraction: number;
  etaSeconds: number | null;
  queue: QueueItem[];
  completed: number;
  stoppedReason: string | null;
  lastError: string | null;
}

export interface DbSettings {
  autoPilot: boolean;
  richPresence: boolean;
  notifyOnComplete: boolean;
  /** Accept available quests so Auto-Pilot can run them. */
  autoEnrol: boolean;
  videoIntervalSeconds: number;
  heartbeatIntervalSeconds: number;
}

/** Whether the user's MYLE account has a copy of the token, sealed with their own vault. */
export type TokenBackup = "saved" | "vaultLocked" | "noVault" | "signedOut";

export interface Status {
  hasToken: boolean;
  /** Discord ended the sign-in that token belongs to. */
  tokenRefused: boolean;
  tokenBackup: TokenBackup;
  account: AccountInfo | null;
  presence: Presence;
  settings: DbSettings;
  session: SessionSnapshot;
  unsupportedTasks: string[];
}

export type LogLevel = "info" | "warn" | "error";

export interface LogLine {
  at: number;
  level: LogLevel;
  text: string;
}

export interface ProgressEvent {
  questId: string;
  progressSeconds: number;
  targetSeconds: number;
  fraction: number;
  etaSeconds: number | null;
  at: number;
}

export interface ClaimOutcome {
  claimed: boolean;
  needsCaptcha: boolean;
  message: string;
}

/** The three events the engine reports on. */
export const QUESTS_EVENTS = {
  status: "discord-quests://status",
  progress: "discord-quests://progress",
  log: "discord-quests://log",
} as const;

export const discordQuestsApi = {
  status: () => invoke<Status>("discord_quests_status"),
  session: () => invoke<SessionSnapshot>("discord_quests_session"),
  presence: () => invoke<Presence>("discord_quests_presence"),
  account: () => invoke<AccountInfo>("discord_quests_account"),
  setToken: (token: string) => invoke<AccountInfo>("discord_quests_set_token", { token }),
  clearToken: () => invoke<void>("discord_quests_clear_token"),
  quests: () => invoke<QuestPage>("discord_quests_quests"),
  enroll: (questId: string) => invoke<void>("discord_quests_enroll", { questId }),
  start: (questId: string, autoPilot: boolean) => invoke<void>("discord_quests_start", { questId, autoPilot }),
  autoPilot: (on: boolean) => invoke<void>("discord_quests_auto_pilot", { on }),
  /** Brings Discord forward (its own window), for what only Discord can do. */
  openDiscord: () => invoke<boolean>("discord_quests_open_discord"),
  pause: (paused: boolean) => invoke<void>("discord_quests_pause", { paused }),
  stop: () => invoke<void>("discord_quests_stop"),
  claim: (questId: string) => invoke<ClaimOutcome>("discord_quests_claim", { questId }),
  settings: () => invoke<DbSettings>("discord_quests_settings"),
  setSettings: (settings: DbSettings) => invoke<DbSettings>("discord_quests_set_settings", { settings }),
  logs: () => invoke<LogLine[]>("discord_quests_logs"),
  clearLogs: () => invoke<void>("discord_quests_clear_logs"),
  clearCache: () => invoke<number>("discord_quests_clear_cache"),
};
