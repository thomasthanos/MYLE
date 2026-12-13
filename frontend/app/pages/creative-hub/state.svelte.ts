// State of the Creative Hub page: the fixed catalog and the running jobs. The list ships with the app; nothing here can change it.
import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { toast } from "../../../lib/toast.svelte";
import type { JobEvent, JobOutcome, Stage } from "../install-apps/api";
import { errorMessage as message } from "../../../lib/errors";
export const CLIP_STUDIO_ID = "creative.clipstudiopaint.5.1.4";
export const GITHUB_TOOL_ID = "creative.impulse";
export interface CreativeApp {
  id: string;
  name: string;
  description: string;
  category: string;
  icon: string | null;
  sizeHint: number | null;
  /** False while the entry has no download link yet. */
  configured: boolean;
  /** "Download & Setup", or "Download & Extract" for plain packages. */
  actionLabel: string;
  /** Explains why an entry is temporarily unavailable, if disabled. */
  disabledReason?: string | null;
}
export interface Job {
  phase: Stage;
  progress: number | null;
  note?: string;
  /** Name of the file being downloaded, so the card can show it. */
  file?: string;
  downloaded?: number;
  total?: number;
  /** Bytes per second, smoothed; only while downloading. */
  speed?: number;
}

export interface GithubToolStatus {
  installed: boolean;
  installedVersion: string | null;
  latestVersion: string | null;
  updateAvailable: boolean;
}

/** Whether Clip Studio is installed, and whether a revert is possible. */
export interface ClipStudioStatus {
  installed: boolean;
  restoreAvailable: boolean;
  restoreFolder: string | null;
}

/** Speed samples at most this often, averaged so the number does not jump. */
const SPEED_SAMPLE_MS = 500;
class CreativeState {
  apps = $state<CreativeApp[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);
  jobs = $state<Record<string, Job>>({});
  /** The app a click asked to install, while the antivirus warning is shown.
   *  Null when no warning is up. */
  pendingInstall = $state<CreativeApp | null>(null);
  /** What the Clip Studio card can say: installed, revertible, from where. */
  clipStudioStatus = $state<ClipStudioStatus>({ installed: false, restoreAvailable: false, restoreFolder: null });
  clipStudioRestoreReady = $state(false);
  /** True when the app can be run again in this MYLE session. */
  githubToolReady = $state(false);
  /** Version status and update availability for the app. */
  githubToolStatus = $state<GithubToolStatus>({
    installed: false,
    installedVersion: null,
    latestVersion: null,
    updateAvailable: false,
  });
  #loaded = false;
  /** Reads whether Clip Studio is installed and whether a revert is possible. */
  async refreshClipStudio() {
    this.clipStudioStatus = await invoke<ClipStudioStatus>("creative_clip_studio_status");
    this.clipStudioRestoreReady = this.clipStudioStatus.restoreAvailable;
  }
  async load() {
    if (!isTauri() || this.loading || this.#loaded) return;
    this.loading = true;
    try {
      this.apps = await invoke<CreativeApp[]>("creative_catalog");
      this.error = null;
      this.#loaded = true;
      // Quick synchronous fs checks — no perceptible delay.
      await this.refreshClipStudio();
      this.githubToolStatus = await invoke<GithubToolStatus>(
        "creative_github_tool_status",
      ).catch(() => ({
        installed: false,
        installedVersion: null,
        latestVersion: null,
        updateAvailable: false,
      }));
      this.githubToolReady = this.githubToolStatus.installed;
    } catch (err) {
      this.error = message(err);
    } finally {
      this.loading = false;
    }
  }
  /** Every install/update/re-download button goes through here first: it raises
   *  the antivirus warning, and the install only starts once the user confirms.
   *  Antivirus software often removes parts of these setups as they run. */
  requestInstall(app: CreativeApp) {
    if (this.jobs[app.id]) return;
    this.pendingInstall = app;
  }
  confirmPendingInstall() {
    const app = this.pendingInstall;
    this.pendingInstall = null;
    if (app) void this.install(app);
  }
  cancelPendingInstall() {
    this.pendingInstall = null;
  }
  async install(app: CreativeApp) {
    if (this.jobs[app.id]) return;
    this.jobs[app.id] = { phase: "resolving", progress: null };
    let sample: { at: number; bytes: number } | null = null;
    const onEvent = new Channel<JobEvent>();
    onEvent.onmessage = (e) => {
      const job = this.jobs[app.id];
      if (!job) return;
      if (e.event === "stage") {
        job.phase = e.data.stage;
        job.progress = null;
        job.speed = undefined;
        sample = null;
      } else if (e.event === "progress") {
        // No total: the size is unknown, so the bar has nothing to fill.
        job.progress = e.data.total ? e.data.fraction : null;
        job.downloaded = e.data.downloaded ?? undefined;
        job.total = e.data.total ?? undefined;
        const bytes = e.data.downloaded;
        if (job.phase === "downloading" && bytes !== null) {
          const now = performance.now();
          if (!sample) sample = { at: now, bytes };
          else if (now - sample.at >= SPEED_SAMPLE_MS) {
            const current = ((bytes - sample.bytes) * 1000) / (now - sample.at);
            job.speed = job.speed === undefined ? current : job.speed * 0.7 + current * 0.3;
            sample = { at: now, bytes };
          }
        }
      } else if (e.event === "file") {
        job.file = e.data.name;
        job.total = e.data.total ?? undefined;
      } else {
        job.note = e.data.text;
      }
    };
    let finished = false;
    try {
      const outcome = await invoke<JobOutcome>("creative_install", { id: app.id, onEvent });
      if (outcome.result === "done") {
        finished = true;
        // What the steps after the setup did (files replaced, registry added)
        // stays on screen under the name, not inside one long line.
        toast.success({ title: `${app.name} is set up.`, detail: outcome.note ?? undefined });
      } else if (outcome.result === "cancelled") {
        toast.info(`${app.name}: cancelled.`);
      }
    } catch (err) {
      toast.error(`${app.name}: ${message(err)}`);
    } finally {
      delete this.jobs[app.id];
      // Re-check immediately after any install — no polling, no delay.
      // A failed check reads as "not ready": thrown here, in `finally`, it would end up unhandled.
      if (app.id === CLIP_STUDIO_ID) {
        await this.refreshClipStudio().catch(() => {});
        // A setup that finished but left nothing behind used to say nothing at
        // all; now it says so, and points at the one place it could be.
        if (finished && !this.clipStudioStatus.installed) {
          toast.info(
            "The setup finished, but Clip Studio Paint was not found under CELSYS. If its window asked for something, run the installer again from Downloads.",
          );
        }
      }
      if (app.id === GITHUB_TOOL_ID) {
        this.githubToolStatus = await invoke<GithubToolStatus>(
          "creative_github_tool_status",
        ).catch(() => ({
          installed: false,
          installedVersion: null,
          latestVersion: null,
          updateAvailable: false,
        }));
        this.githubToolReady = this.githubToolStatus.installed;
      }
    }
  }
  cancel(app: CreativeApp) {
    void invoke("apps_cancel", { id: app.id });
  }
  async swapExe() {
    try {
      const note = await invoke<string>("creative_clip_studio_swap_exe");
      toast.success(note);
    } catch (err) {
      toast.error(`Swap failed: ${message(err)}`);
    }
  }
  async launchGithubTool() {
    try {
      const note = await invoke<string>("creative_github_tool_launch");
      toast.success(note);
    } catch (err) {
      toast.error(`Launch failed: ${message(err)}`);
    }
  }
}
export const creativeState = new CreativeState();
