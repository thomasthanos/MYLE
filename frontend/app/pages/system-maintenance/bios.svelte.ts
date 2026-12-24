// State of the Restart to BIOS / UEFI card.
import { isTauri } from "@tauri-apps/api/core";
import { tick } from "svelte";
import { operationGate } from "../../../lib/operation-gate.svelte";
import { toast } from "../../../lib/toast.svelte";
import { biosApi, type FirmwareRestartOutcome, type FirmwareRestartSnapshot } from "./bios-api";
import { maintenanceState } from "./state.svelte";
import { errorMessage as message } from "../../../lib/errors";
const POLL_MS = 1500;
class BiosState {
  snapshot = $state<FirmwareRestartSnapshot | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  requesting = $state(false);
  dialogOpen = $state(false);
  #pollTimer: ReturnType<typeof setTimeout> | null = null;
  readonly busy = $derived(this.requesting || this.snapshot?.active === true);
  readonly externallyLocked = $derived(operationGate.lockedFor("firmware-restart"));
  readonly locked = $derived(this.busy || this.externallyLocked || maintenanceState.locked);
  async load() {
    if (!isTauri() || this.loading) return;
    this.loading = true;
    try {
      this.applySnapshot(await biosApi.getState());
      this.error = null;
    } catch (error) {
      this.error = message(error);
    } finally {
      this.loading = false;
    }
  }
  openDialog() {
    if (this.locked || !this.snapshot?.available) return;
    this.dialogOpen = true;
  }
  dismissDialog() {
    if (!this.busy) this.dialogOpen = false;
  }
  async restart() {
    if (this.locked || !this.snapshot?.available) return;
    if (!operationGate.begin("firmware-restart", "run")) {
      toast.info("Finish the current app task before restarting to BIOS / UEFI.");
      return;
    }
    this.requesting = true;
    this.error = null;
    toast.info("Save your work now. Windows will request administrator approval next.");
    try {
      await tick();
      await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
      const outcome = await biosApi.restart();
      this.report(outcome);
      if (outcome.result === "scheduled") this.dialogOpen = false;
    } catch (error) {
      toast.error(`Restart to BIOS / UEFI: ${message(error)}`);
    } finally {
      this.requesting = false;
      operationGate.end("firmware-restart", "run");
      await this.load();
    }
  }
  private applySnapshot(snapshot: FirmwareRestartSnapshot) {
    this.snapshot = snapshot;
    if (snapshot.active) {
      operationGate.begin("firmware-restart", "backend");
      this.watchBackendOperation();
    } else {
      operationGate.end("firmware-restart", "backend");
    }
  }
  private watchBackendOperation() {
    if (this.#pollTimer) return;
    const poll = async () => {
      this.#pollTimer = null;
      if (!this.snapshot?.active || this.requesting) return;
      try {
        const snapshot = await biosApi.getState();
        this.snapshot = snapshot;
        if (snapshot.active) {
          this.#pollTimer = setTimeout(poll, POLL_MS);
        } else {
          operationGate.end("firmware-restart", "backend");
        }
      } catch {
        this.#pollTimer = setTimeout(poll, POLL_MS);
      }
    };
    this.#pollTimer = setTimeout(poll, POLL_MS);
  }
  private report(outcome: FirmwareRestartOutcome) {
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
export const biosState = new BiosState();
