// The browsers MYLE's extension is for: their icons, and how each one stands. The same words in Settings and in the setup window (BrowserFilling.svelte).
import { bundledIconUrl } from "../install-apps/icons";
import type { BrowserSetup, InstalledBrowser } from "./api";

const ICONS: Record<string, string> = {
  Chrome: "Google-Chrome", Edge: "Microsoft-Edge", Brave: "Brave", Vivaldi: "Vivaldi", Opera: "Opera", Firefox: "Firefox", Zen: "Zen-Browser", LibreWolf: "LibreWolf",
};
/** The browser's own icon, if MYLE has it. */
export function browserIcon(name: string): string | null {
  return ICONS[name] ? bundledIconUrl(`/icons/installapps/${ICONS[name]}.svg`) : null;
}

export interface BrowserState {
  label: string;
  tone: "ok" | "warn" | "off";
}
export const CONNECTED: BrowserState = { label: "Connected", tone: "ok" };
/** An older copy from MYLE's folder: it is loaded again by hand once. */
export const RELOAD: BrowserState = { label: "Reload it", tone: "warn" };
/** The extension is there, and has not asked for anything yet. */
export const WAITING: BrowserState = { label: "Waiting", tone: "off" };
export const MISSING: BrowserState = { label: "Not added", tone: "off" };

/** Its extension is older than the one this MYLE brings. */
export function outdated({ contact }: InstalledBrowser, bundled: string | null): boolean {
  return !!contact?.version && !!bundled && contact.version.localeCompare(bundled, undefined, { numeric: true }) < 0;
}
/** How a browser stands. A store (Firefox's too) brings the newer extension by itself. */
export function browserState(browser: InstalledBrowser, bundled: string | null): BrowserState {
  const { contact } = browser;
  if (!contact) return browser.extensionInstalled ? WAITING : MISSING;
  return outdated(browser, bundled) && contact.copy !== "store" && contact.copy !== "firefox" ? RELOAD : CONNECTED;
}
/** What stands between MYLE and all the browsers. */
export function browserProblem(setup: BrowserSetup | null): { title: string; text: string; repair: boolean } | null {
  if (!setup?.enabled) return null;
  if (setup.elevated) return { title: "MYLE runs as administrator", text: "Browsers cannot reach it like this. Close MYLE and start it normally.", repair: false };
  if (setup.registrationError) return { title: "The browsers cannot find MYLE", text: setup.registrationError, repair: true };
  if (setup.serverListening === false) return { title: "MYLE does not hear the browsers", text: setup.serverError ?? "", repair: true };
  return null;
}
