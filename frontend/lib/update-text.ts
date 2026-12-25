// What the updater says, the same words everywhere: the splash, the title bar, Settings, the setup and the phone.
import { ago, formatBytes, formatTransfer } from "./format";

export type UpdateStep =
  | "none"
  | "available"
  | "downloading"
  | "verifying"
  | "ready"
  | "authorizing"
  | "installing"
  | "restarting"
  /** In place, but the new version did not open: it does at the next start. */
  | "installed";

/** What Rust sends whenever something changes (backend/src/updater/state.rs). */
export interface UpdateState {
  current: string;
  step: UpdateStep;
  checking: boolean;
  release: { version: string; size: number } | null;
  /** Unix seconds. */
  checkedAt: number | null;
  problem: { during: "check" | "download" | "install"; text: string } | null;
  /** New versions come down by themselves. */
  automatic: boolean;
  /** Put off: it goes in at the next start, and nothing asks any more. */
  later: boolean;
  /** What MYLE finishes before it restarts. */
  waitingFor: string[];
  justUpdated: boolean;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  perSecond: number | null;
}

/** Something runs, and there is nothing to press meanwhile. */
export function isWorking(step: UpdateStep): boolean {
  return step === "verifying" || step === "authorizing" || step === "installing" || step === "restarting";
}

export function headline(state: UpdateState): string {
  const version = state.release?.version ?? "";
  switch (state.step) {
    case "none": return state.checking ? "Looking for updates…" : state.checkedAt ? "MYLE is up to date" : `MYLE ${state.current}`;
    case "available": return `MYLE ${version} is out`;
    case "downloading": return `Downloading MYLE ${version}`;
    case "verifying": return `Checking MYLE ${version}`;
    case "ready": return `MYLE ${version} is ready`;
    case "authorizing": return "Waiting for Windows";
    case "installing": return `Updating to ${version}`;
    case "restarting": return `Opening MYLE ${version}`;
    case "installed": return `MYLE ${version} is in place`;
  }
}

/** The line under it: what happens next, or what the user can do. */
export function detail(state: UpdateState, progress: UpdateProgress | null = null): string {
  switch (state.step) {
    case "none": {
      const looked = state.checkedAt ? `Version ${state.current}. Last checked ${ago(state.checkedAt)}.` : "";
      return state.checking ? `Version ${state.current}` : looked;
    }
    case "available": return state.release ? `You have ${state.current}. The download is ${formatBytes(state.release.size)}.` : "";
    case "downloading": return progress ? formatTransfer(progress) : "Starting…";
    case "verifying": return "Making sure it is whole and comes from MYLE";
    case "ready":
      if (state.waitingFor.length) return `MYLE restarts when this is done: ${state.waitingFor.join(", ")}`;
      return state.later ? "It goes in the next time MYLE starts." : "MYLE is back in a few seconds.";
    case "authorizing": return "An administrator has to trust MYLE's publisher once on this PC.";
    case "installing": return "It takes a few seconds";
    case "restarting": return "This window closes by itself";
    case "installed": return "It opens the next time MYLE starts.";
  }
}

/** 0…1; null while the size is not known. */
export function fraction(progress: UpdateProgress | null): number | null {
  return progress?.total ? Math.min(progress.downloaded / progress.total, 1) : null;
}
