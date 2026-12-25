// The page's search. Everything stays where it is: what has all the words that were typed keeps its light, the rest steps back.
class SettingsSearch {
  query = $state("");
  terms = $derived(this.query.toLowerCase().split(/\s+/).filter(Boolean));
  /** Whether something found by these words steps back. */
  away(words: string): boolean {
    return this.terms.length > 0 && !this.terms.every((term) => words.includes(term));
  }
}
export const search = new SettingsSearch();

/** What each setting is found by. */
export const WORDS = {
  updates: "myle version updates check install download release automatic metered what's new changelog notes about github",
  account: "account sign in out discord google sync cloud profile picture saved data preferences backup login apps projects game saves files passwords",
  theme: "appearance theme dark light navy matte black grey gray colour color blue look",
  startup: "startup start with windows sign in boot launch autostart",
  minimized: "startup start minimized minimised tray hidden background clock launch",
  tray: "tray stay close quit background notification area beside the clock shortcut ctrl shift l",
  publisher: "publisher windows administrator prompt trust certificate approve",
  service: "old cleanup service administrator remove",
  browser: "browser extension chrome web store edge brave firefox zen opera vivaldi passwords autofill fill passkeys 2fa set up",
};
/** A card's words are those of everything in it. */
export const CARDS = {
  myle: WORDS.updates,
  account: WORDS.account,
  theme: WORDS.theme,
  windows: [WORDS.startup, WORDS.minimized, WORDS.tray, WORDS.publisher, WORDS.service].join(" "),
  browser: WORDS.browser,
};
