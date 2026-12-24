// The Auto Login card: MYLE downloads the tool, checks it, runs it and waits for it to close.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { errorMessage as message } from "../../../lib/errors";
import { channel } from "../../../lib/ipc";
import { toast } from "../../../lib/toast.svelte";
type Stage = "waiting" | "running";
type Outcome = "closed" | "cancelled" | "needsAdmin";
class AutoLoginState {
  /** Null while it is not running. */
  stage = $state<"downloading" | Stage | null>(null);
  readonly status = $derived(
    this.stage === "downloading" ? "Downloading…"
      : this.stage === "waiting" ? "Waiting for approval…"
      : this.stage === "running" ? "Open"
      : "",
  );
  async run() {
    if (this.stage || !isTauri()) return;
    this.stage = "downloading";
    try {
      const outcome = await invoke<Outcome>("autologin_run", {
        onStage: channel<Stage>((stage) => { if (this.stage) this.stage = stage; }),
      });
      if (outcome === "cancelled") toast.info("Administrator approval was declined. Auto Login was not opened.");
      else if (outcome === "needsAdmin") toast.error("Windows denied administrator rights to Auto Login.");
    } catch (error) {
      toast.error(`Auto Login: ${message(error)}`);
    } finally {
      this.stage = null;
    }
  }
}
export const autoLoginState = new AutoLoginState();
