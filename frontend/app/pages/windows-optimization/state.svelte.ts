// The Tools tab's state: Auto-Logon and the restart to BIOS / UEFI.
import { isTauri } from "@tauri-apps/api/core";
import { tick } from "svelte";
import { operationGate } from "../../../lib/operation-gate.svelte";
import { toast } from "../../../lib/toast.svelte";
import {
  windowsOptimizationApi,
  type AutoLogonDiagnostics,
  type AutoLogonOperation,
  type AutoLogonResult,
  type AutoLogonState,
  type FirmwareRestartOutcome,
  type WindowsOptimizationSnapshot,
} from "./api";
import { errorMessage as message } from "../../../lib/errors";
const POLL_MS = 1500;
/** The gate keys of this tab (Auto-Logon, the firmware restart, an operation the backend reports). */
export const TOOLS_KEYS = ["autologon", "firmware", "backend"] as const;
type AutoLogonReport = {
  operation: AutoLogonOperation;
  startedAt: string;
  result: AutoLogonResult;
  note: string;
  diagnostics: AutoLogonDiagnostics | null;
};
class WindowsOptimizationState {
  snapshot = $state<WindowsOptimizationSnapshot | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  autoLogonRequest = $state<AutoLogonOperation | null>(null);
  autoLogonDialog = $state<AutoLogonOperation | "report" | null>(null);
  autoLogonReport = $state<AutoLogonReport | null>(null);
  firmwareRestartRequest = $state(false);
  biosDialogOpen = $state(false);
  #pollTimer: ReturnType<typeof setTimeout> | null = null;
  readonly autoLogonBusy = $derived(
    this.autoLogonRequest !== null || isAutoLogonActive(this.snapshot?.autoLogon),
  );
  readonly firmwareRestartBusy = $derived(
    this.firmwareRestartRequest || this.snapshot?.firmwareRestart.active === true,
  );
  readonly ownBusy = $derived(this.autoLogonBusy || this.firmwareRestartBusy);
  readonly externallyLocked = $derived(operationGate.lockedFor("windows-optimization"));
  /** The debloat run or a Start menu change (the same page): not at the same time as these. */
  readonly debloatRunning = $derived(operationGate.heldBesides("windows-optimization", TOOLS_KEYS));
  readonly locked = $derived(this.ownBusy || this.externallyLocked || this.debloatRunning);
  async load() {
    if (!isTauri() || this.loading) return;
    this.loading = true;
    try {
      this.applySnapshot(await windowsOptimizationApi.getState());
      this.error = null;
    } catch (error) {
      this.error = message(error);
    } finally {
      this.loading = false;
    }
  }
  autoLogonStatus(): string {
    if (this.autoLogonRequest === "enable") return "Enabling";
    if (this.autoLogonRequest === "disable") return "Disabling";
    const state = this.snapshot?.autoLogon;
    if (!state) return this.loading ? "Checking" : "Unavailable";
    if (state.activeOperation === "enable") return "Enabling";
    if (state.activeOperation === "disable") return "Disabling";
    if (state.status === "enabled") return "Saved in Windows";
    return state.status.charAt(0).toUpperCase() + state.status.slice(1);
  }
  firmwareRestartStatus(): "Ready" | "Unavailable" | "Processing" {
    if (this.firmwareRestartBusy) return "Processing";
    return this.snapshot?.firmwareRestart.available ? "Ready" : "Unavailable";
  }
  openBiosDialog() {
    if (this.locked || !this.snapshot?.firmwareRestart.available) return;
    this.biosDialogOpen = true;
  }
  dismissBiosDialog() {
    if (!this.firmwareRestartBusy) this.biosDialogOpen = false;
  }
  async restartToFirmware() {
    if (this.locked || !this.snapshot?.firmwareRestart.available) return;
    if (!operationGate.begin("windows-optimization", "firmware")) {
      toast.info("Finish the current app task before restarting to BIOS / UEFI.");
      return;
    }
    this.firmwareRestartRequest = true;
    this.error = null;
    toast.info("Save your work now. Windows will request administrator approval next.");
    try {
      await tick();
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const outcome = await windowsOptimizationApi.restartToFirmware();
      this.reportFirmwareRestartOutcome(outcome);
      if (outcome.result === "scheduled") this.biosDialogOpen = false;
    } catch (error) {
      toast.error(`Restart to BIOS / UEFI: ${message(error)}`);
    } finally {
      this.firmwareRestartRequest = false;
      operationGate.end("windows-optimization", "firmware");
      await this.load();
    }
  }
  openAutoLogonDialog(operation: AutoLogonOperation) {
    if (this.canChangeAutoLogon(operation)) this.autoLogonDialog = operation;
  }
  openAutoLogonReport() {
    if (this.autoLogonReport) this.autoLogonDialog = "report";
  }
  dismissAutoLogonDialog() {
    if (!this.autoLogonRequest) this.autoLogonDialog = null;
  }
  private canChangeAutoLogon(operation: AutoLogonOperation): boolean {
    const state = this.snapshot?.autoLogon;
    if (this.locked || !state) return false;
    return operation === "enable" ? state.status === "disabled" : !!state.accountName && state.status !== "disabled";
  }
  async confirmAutoLogon() {
    const operation = this.autoLogonDialog;
    if (operation !== "enable" && operation !== "disable") return;
    if (!this.canChangeAutoLogon(operation)) return;
    if (!operationGate.begin("windows-optimization", "autologon")) {
      toast.info("Finish the current app task before changing Auto-Logon.");
      return;
    }
    const startedAt = new Date().toISOString();
    this.autoLogonRequest = operation;
    this.autoLogonReport = null;
    this.autoLogonDialog = "report";
    this.error = null;
    try {
      await tick();
      const outcome = await windowsOptimizationApi.setAutoLogon(operation === "enable");
      this.autoLogonReport = { ...outcome, operation, startedAt };
    } catch (error) {
      this.autoLogonReport = { operation, startedAt, result: "failed", note: message(error), diagnostics: null };
    } finally {
      this.autoLogonRequest = null;
      operationGate.end("windows-optimization", "autologon");
      await this.load();
    }
  }
  private applySnapshot(snapshot: WindowsOptimizationSnapshot) {
    this.snapshot = snapshot;
    if (isAutoLogonActive(snapshot.autoLogon) || snapshot.firmwareRestart.active) {
      operationGate.begin("windows-optimization", "backend");
      this.watchBackendOperation();
    } else {
      // Only its own hold: a debloat run on this page keeps the gate.
      operationGate.end("windows-optimization", "backend");
    }
  }
  private watchBackendOperation() {
    if (this.#pollTimer) return;
    const poll = async () => {
      this.#pollTimer = null;
      if (
        (!isAutoLogonActive(this.snapshot?.autoLogon) && !this.snapshot?.firmwareRestart.active) ||
        this.autoLogonRequest ||
        this.firmwareRestartRequest
      ) return;
      try {
        const snapshot = await windowsOptimizationApi.getState();
        this.snapshot = snapshot;
        if (isAutoLogonActive(snapshot.autoLogon) || snapshot.firmwareRestart.active) {
          this.#pollTimer = setTimeout(poll, POLL_MS);
        } else {
          operationGate.end("windows-optimization", "backend");
        }
      } catch {
        this.#pollTimer = setTimeout(poll, POLL_MS);
      }
    };
    this.#pollTimer = setTimeout(poll, POLL_MS);
  }
  private reportFirmwareRestartOutcome(outcome: FirmwareRestartOutcome) {
    const suffix = outcome.note ? ` ${outcome.note}` : "";
    if (outcome.result === "scheduled") {
      toast.info(`Windows accepted the BIOS / UEFI restart request.${suffix}`);
    } else if (outcome.result === "cancelled") {
      toast.error(`Administrator approval was cancelled. Your PC was not restarted.${suffix}`);
    } else if (outcome.result === "needsAdmin") {
      toast.error(`Administrator approval is required to restart to BIOS / UEFI.${suffix}`);
    } else {
      toast.error(`Restart to BIOS / UEFI is unavailable on this system.${suffix}`);
    }
  }
}
function isAutoLogonActive(state: AutoLogonState | null | undefined): boolean {
  return state?.status === "working" || state?.activeOperation != null;
}
export const windowsOptimizationState = new WindowsOptimizationState();
