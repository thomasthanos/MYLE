// BIOS / UEFI tools state.
import { isTauri } from "@tauri-apps/api/core";
import { tick } from "svelte";
import { operationGate } from "../../../lib/operation-gate.svelte";
import { toast } from "../../../lib/toast.svelte";
import {
  windowsOptimizationApi,
  type FirmwareRestartOutcome,
  type WindowsOptimizationSnapshot,
} from "./api";
import { errorMessage as message } from "../../../lib/errors";
const POLL_MS = 1500;
export const TOOLS_KEYS = ["firmware", "backend"] as const;
class WindowsOptimizationState {
  snapshot = $state<WindowsOptimizationSnapshot | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  firmwareRestartRequest = $state(false);
  biosDialogOpen = $state(false);
  #pollTimer: ReturnType<typeof setTimeout> | null = null;
  readonly firmwareRestartBusy = $derived(
    this.firmwareRestartRequest || this.snapshot?.firmwareRestart.active === true,
  );
  readonly externallyLocked = $derived(operationGate.lockedFor("windows-optimization"));
  /** The debloat run or a Start menu change (the same page): not at the same time as these. */
  readonly debloatRunning = $derived(operationGate.heldBesides("windows-optimization", TOOLS_KEYS));
  readonly locked = $derived(this.firmwareRestartBusy || this.externallyLocked || this.debloatRunning);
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
  private applySnapshot(snapshot: WindowsOptimizationSnapshot) {
    this.snapshot = snapshot;
    if (snapshot.firmwareRestart.active) {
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
      if (!this.snapshot?.firmwareRestart.active || this.firmwareRestartRequest) return;
      try {
        const snapshot = await windowsOptimizationApi.getState();
        this.snapshot = snapshot;
        if (snapshot.firmwareRestart.active) {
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
export const windowsOptimizationState = new WindowsOptimizationState();
