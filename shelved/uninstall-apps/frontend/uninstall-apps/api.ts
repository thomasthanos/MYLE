import { invoke } from "@tauri-apps/api/core";
import { channel } from "../../../lib/ipc";

export interface InstalledApp {
  id: string;
  name: string;
  publisher: string;
  version: string;
  aboutUrl: string | null;
  helpUrl: string | null;
  scope: "user" | "machine";
  kind: "win32" | "msi" | "store" | "driver";
  steamStatus?: "installed" | "filesOnly" | "unverified" | "noFiles" | null;
  steamLocalRemoval?: boolean;
  localFolderRemoval?: boolean;
  location: string | null;
  filesLocation: string | null;
  registration: string;
  startMenuOnly?: boolean;
  protected: boolean;
  canUninstall: boolean;
  quietUninstaller: boolean;
  canReviewStale: boolean;
  /** Force uninstall applies: no uninstaller MYLE can run, or its file is missing. */
  canForce: boolean;
  component: boolean;
  sizeBytes: number | null;
  sizeSource: SizeSource | null;
  folderSizeBytes?: number;
  sizePending: boolean;
  installedOn: string | null;
  dateSource: "registry" | "store" | "windowsInstaller" | "registryKeyUpdated" | "folderCreated" | "executableCreated" | "driverDevice" | null;
  hasIcon: boolean;
}
type SizeSource = "registry" | "adobeInstaller" | "steam" | "steamLibrary" | "steamEstimate" | "compatibilityDatabase" | "installFolder" | "packageFolder" | "installerFolder" | "driverStore" | "steamClient" | "rustToolchains" | "playStationRuntime";
export interface MeasuredSize { appId: string; sizeBytes: number; sizeSource: SizeSource }
export function installationDetails(app: InstalledApp): string {
  return [app.publisher, app.version, app.scope === "machine" ? "All users" : "Current user"].filter(Boolean).join(" · ");
}
export interface Inventory { apps: InstalledApp[]; desktopError: string | null; storeError: string | null; sizeScanId: string }
export type Status = "running" | "removed" | "cancelled" | "rebootRequired" | "stillInstalled" |
  "verificationUnavailable" | "awaitingLauncher" | "failed" | "needsSettings" | "staleEntry";
export interface Job { id: string; name: string; version: string; at: number; status: Status; message: string; code: number | null; cleanup?: CleanupSummary; appId?: string; canBackUpFolder?: boolean }
export interface BatchResult { results: Job[]; error: string | null; restoreIssue?: string }
export interface Change {
  id: string; jobId: string; label: string; status: string; message: string | null; canRestore: boolean;
  /** The app the change belongs to (cleanup results only). */
  app?: string;
}
/** A finding the automatic cleanup left in place, with the reason. */
export interface KeptItem { app: string; label: string; reason: string }
export interface AppliedCleanup { changes: Change[]; remaining: number; message: string | null; kept?: KeptItem[] }
export interface History { jobs: Job[]; changes: Change[] }
export type FindingGroup = "files" | "cache" | "appData" | "registry" | "services" | "tasks" | "firewall";
export type FindingLevel = "veryGood" | "good" | "questionable" | "bad";
export interface Finding {
  id: string; label: string; detail: string; eligible: boolean; tool: WindowsTool | null;
  group: FindingGroup; level: FindingLevel;
  /** Why the item got its level, one line each. */
  reasons: string[];
  sizeBytes: number | null; needsAdmin: boolean; containsPersonalData: boolean;
}
export interface PreviewApp { id: string; name: string; firstFinding: number; findingCount: number }
export interface Preview { id: string; name: string; findings: Finding[]; apps?: PreviewApp[]; skippedApps?: number }
export interface ReviewProgress { checked: number; total: number }
export interface DriverDetail {
  name: string;
  path: string;
  kind: string;
  state: string | null;
  startup: string | null;
  filePresent: boolean | null;
}
export interface CleanupSummary { removed: number; alreadyGone?: number; scheduled?: number; remaining: number; failed: number; freedBytes?: number; error?: string | null; preview?: Preview | null }
export type LiveCategory = "cache" | "files" | "appData" | "registry" | "drivers" | "system";
export type LiveStatus = "found" | "review" | "removed" | "recycled" | "backedUp" | "alreadyGone" | "scheduled" | "waitingForFiles" | "kept";
export interface LiveFinding { key: string; label: string; category: LiveCategory; sizeBytes: number | null; detail?: string; status: LiveStatus }
export type Progress =
  | { kind: "started"; appName: string; jobId: string; action: "uninstall" | "steam" | "steamEntry" | "localFiles" | "force"; index?: number; total?: number }
  | { kind: "verifying"; jobId: string }
  | { kind: "waitingForSteam"; appName: string }
  | { kind: "scanningLeftovers" | "cleaningLeftovers"; appName: string }
  | { kind: "leftoversFound"; jobId: string; total: number; complete: boolean; findings: LiveFinding[] }
  | { kind: "leftoverHandled"; jobId: string; key: string; status: LiveStatus }
  | { kind: "finished"; jobId: string; status: Status; removed?: number; freedBytes?: number; review?: number };
export interface MonitorStatus {
  starting: boolean;
  awaitingApproval: boolean;
  cancelled: boolean;
  active: boolean; mode: "automatic" | "manual" | null; tracking: number; incomplete: boolean; error: string | null;
}
export interface MonitorLog {
  id: string; name: string; at: number; incomplete: boolean; appId: string | null;
  events: { kind: "file" | "registry"; path: string }[];
}
export type WindowsTool = "installed" | "recycle" | "services" | "tasks" | "components";

export const api = {
  list: (onDesktop: (apps: InstalledApp[]) => void) =>
    invoke<Inventory>("uninstall_list", { onDesktop: channel(onDesktop) }),
  /** Measures the apps of this list, without the ones in `skip`. */
  sizes: (sizeScanId: string, onMeasured: (size: MeasuredSize) => void, skip: string[] = []) =>
    invoke<MeasuredSize[]>("uninstall_sizes", { sizeScanId, skip, onMeasured: channel(onMeasured) }),
  icon: (appId: string) => invoke<string | null>("uninstall_icon", { appId }),
  openFolder: (appId: string) => invoke<void>("uninstall_open_folder", { appId }),
  backUpFolder: (jobId: string) => invoke<Job>("uninstall_back_up_folder", { jobId }),
  registeredDrivers: (appId: string) => invoke<DriverDetail[]>("uninstall_registered_drivers", { appId }),
  createRestorePoint: () => invoke<void>("uninstall_create_restore_point"),
  start: (appId: string, localRemoval: boolean, steamEntryOnly: boolean, autoCleanup: boolean, onEvent: (event: Progress) => void, force = false) =>
    invoke<Job>("uninstall_start", { appId, localRemoval, steamEntryOnly, autoCleanup, force, onEvent: channel(onEvent) }),
  batch: (appIds: string[], localRemovals: string[], steamEntries: string[], autoCleanup: boolean, onEvent: (event: Progress) => void, restorePoint = false) =>
    invoke<BatchResult>("uninstall_batch", { appIds, localRemovals, steamEntries, autoCleanup, onEvent: channel(onEvent), restorePoint }),
  cancelQueue: () => invoke<void>("uninstall_cancel_queue"),
  preview: (jobId: string) => invoke<Preview>("uninstall_preview", { jobId }),
  previewAll: (onProgress: (progress: ReviewProgress) => void, jobIds?: string[]) =>
    invoke<Preview>("uninstall_preview_all", { onProgress: channel(onProgress), jobIds }),
  stale: (appId: string) => invoke<Preview>("uninstall_stale_preview", { appId }),
  apply: (previewId: string, findingIds: string[]) =>
    invoke<AppliedCleanup>("uninstall_apply", { previewId, findingIds }),
  applyAutomatic: (previewId: string, onProgress: (progress: ReviewProgress) => void) =>
    invoke<AppliedCleanup>("uninstall_apply_automatic", { previewId, onProgress: channel(onProgress) }),
  history: () => invoke<History>("uninstall_history"),
  recheck: (jobId: string, onEvent: (event: Progress) => void) =>
    invoke<Job>("uninstall_recheck", { jobId, onEvent: channel(onEvent) }),
  restore: (changeId: string) => invoke<Change>("uninstall_restore", { changeId }),
  open: (tool: WindowsTool) => invoke<void>("uninstall_open_tool", { tool }),
  isElevated: () => invoke<boolean>("cleaner_is_elevated"),
  relaunchNormally: () => invoke<void>("uninstall_relaunch_normally"),
  /** Shows a leftover file or folder in File Explorer (MYLE's shared command: drive paths only, never a network path). */
  reveal: (path: string) => invoke<void>("cleaner_health_reveal", { path }),
  monitorStart: (automatic: boolean) => invoke<MonitorStatus>("uninstall_monitor_start", { automatic }),
  monitorStop: () => invoke<void>("uninstall_monitor_stop"),
  monitorStatus: () => invoke<MonitorStatus>("uninstall_monitor_status"),
  monitorLogs: () => invoke<MonitorLog[]>("uninstall_monitor_logs"),
};
