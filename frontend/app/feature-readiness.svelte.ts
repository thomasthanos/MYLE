import { invoke } from "@tauri-apps/api/core";

interface Readiness {
  passwordManager: boolean | null;
  gameSaves: boolean | null;
  discordQuests: boolean | null;
}

class FeatureReadiness {
  #status = $state.raw<Readiness>({ passwordManager: null, gameSaves: null, discordQuests: null });
  #request = 0;

  async refresh() {
    const request = ++this.#request;
    try {
      const status = await invoke<Readiness>("feature_readiness");
      if (request === this.#request && (status.passwordManager !== this.#status.passwordManager
          || status.gameSaves !== this.#status.gameSaves || status.discordQuests !== this.#status.discordQuests)) {
        this.#status = status;
      }
    } catch {
      // Discovery is optional. Opening a page still uses its usual setup and error handling.
    }
  }

  status(id: string): boolean | null {
    switch (id) {
      case "password-manager": return this.#status.passwordManager;
      case "game-saves": return this.#status.gameSaves;
      case "discord-quests": return this.#status.discordQuests;
      default: return true;
    }
  }

  setupLabel(id: string): string | undefined {
    if (this.status(id) !== false) return;
    return id === "discord-quests" ? "Connect" : "Set up";
  }
}

export const featureReadiness = new FeatureReadiness();
