import { readFlag, writeFlag } from "./storage";
const DARK_KEY = "myle.dark";
const DISCORD_QUESTS_KEY = "myle.discordQuests.show";
/** The old "Glass effects" switch: gone, so whatever it saved is dropped. */
const OLD_GLASS_KEY = "myle.glass";
/* Visual preferences that apply to the whole document. Panels are always solid (`:root.solid`; the splash and the setup window set it too). "Navy theme" uses matte navy layers and blurple actions (`:root.dark`, tokens.css). */
class Settings {
  dark = $state(readFlag(DARK_KEY, false));
  showDiscordQuests = $state(readFlag(DISCORD_QUESTS_KEY, false));
  constructor() {
    try {
      localStorage.removeItem(OLD_GLASS_KEY);
    } catch {
      // Storage blocked: nothing to clean up.
    }
    this.apply();
  }
  /** Re-reads the saved value (after account sync replaced it). */
  reload() {
    this.dark = readFlag(DARK_KEY, this.dark);
    // Account sync may have brought the page gate back after an update.
    this.showDiscordQuests = readFlag(DISCORD_QUESTS_KEY, this.showDiscordQuests);
    this.apply();
  }
  setDark(value: boolean) {
    this.dark = value;
    writeFlag(DARK_KEY, value);
    this.apply();
  }
  setShowDiscordQuests(value: boolean) {
    this.showDiscordQuests = value;
    writeFlag(DISCORD_QUESTS_KEY, value);
  }
  private apply() {
    const root = document.documentElement;
    root.classList.add("solid");
    root.classList.toggle("dark", this.dark);
  }
}
export const settings = new Settings();
