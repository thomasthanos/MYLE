// What the Settings page asks Windows and the browsers about. Kept while the page is away, so its switches never jump as it opens again.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { errorMessage } from "../../../lib/errors";
import { toast } from "../../../lib/toast.svelte";
import { passwordsApi, type BrowserSetup } from "../password-manager/api";

export interface Startup {
  enabled: boolean;
  minimized: boolean;
  /** Only the installed MYLE can start with Windows. */
  canChange: boolean;
}
type Work = "startup" | "publisher" | "service";

class SettingsState {
  startup = $state<Startup>({ enabled: false, minimized: true, canChange: false });
  /** Closing the window keeps the app running next to the clock. */
  keepInTray = $state(false);
  /** "Show ThomasT as the publisher": only offered by a copy signed with that certificate. */
  publisher = $state<{ name: string; machine: boolean } | null>(null);
  /** The service an older MYLE installed is still there. */
  oldService = $state(false);
  busy = $state<Work | null>(null);
  browsers = $state<BrowserSetup | null>(null);
  browsersError = $state("");

  /** Each on its own: what one cannot say does not hold up the rest. */
  async load() {
    void this.loadBrowsers();
    if (!isTauri()) return;
    const ask = <T>(command: string, take: (value: T) => void) => invoke<T>(command).then(take, () => {});
    await Promise.all([
      ask<Startup>("startup_get", (value) => (this.startup = value)),
      ask<boolean>("tray_get", (value) => (this.keepInTray = value)),
      ask<SettingsState["publisher"]>("publisher_get", (value) => (this.publisher = value)),
      ask<boolean>("cleanup_service_installed", (value) => (this.oldService = value)),
    ]);
  }
  async loadBrowsers() {
    try {
      this.browsers = await passwordsApi.browserGet();
      this.browsersError = "";
    } catch (error) {
      this.browsersError = errorMessage(error);
    }
  }

  async setStartup(field: "enabled" | "minimized", value: boolean) {
    this.startup[field] = value;
    this.busy = "startup";
    try {
      if (field === "enabled") await invoke("startup_set_enabled", { enabled: value });
      else await invoke("startup_set_minimized", { minimized: value });
    } catch (error) {
      this.startup[field] = !value;
      toast.error(`Could not save this: ${errorMessage(error)}`);
    } finally {
      this.busy = null;
    }
  }
  async setKeepInTray(value: boolean) {
    this.keepInTray = value;
    try {
      await invoke("tray_set", { enabled: value });
    } catch (error) {
      this.keepInTray = !value;
      toast.error(`Could not save this: ${errorMessage(error)}`);
    }
  }
  /** For every account on this PC, which the administrator prompt needs: Windows asks for approval. */
  async trustPublisher() {
    const publisher = this.publisher;
    if (!publisher || this.busy) return;
    await this.#work("publisher", async () => {
      if (!(await invoke<boolean>("publisher_trust_machine"))) {
        toast.info("Windows approval was declined.");
        return;
      }
      this.publisher = { ...publisher, machine: true };
      toast.success(`Windows now shows ${publisher.name} as MYLE's publisher in administrator prompts too.`);
    });
  }
  async removeOldService() {
    if (this.busy) return;
    await this.#work("service", async () => {
      await invoke("cleanup_service_remove");
      this.oldService = false;
      toast.success("The old cleanup service was removed.");
    });
  }
  async #work(what: Work, run: () => Promise<void>) {
    this.busy = what;
    try {
      await run();
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      this.busy = null;
    }
  }
}
export const settingsState = new SettingsState();
