// After the start, one page at a time and only while nothing else happens, every page's code is fetched and what it shows first is read, so opening one shows it at once instead of a loading screen.
import type { PageModule } from "./pages/registry";

interface WarmPage {
  id: string;
  load?: PageModule;
}

/* What a page shows first, where reading it is quick and changes nothing. Missing on purpose: Install Apps and Uninstall Apps (seconds of work, scheduled on their own), the Password Manager (reading it counts as using the vault), Game Saves (App.svelte does it for the badge), and Auto Clicker, whose load listens for its keys. */
const firstLook: Record<string, (signal: AbortSignal) => Promise<unknown>> = {
  "creative-hub": async () => (await import("./pages/creative-hub/state.svelte")).creativeState.load(),
  "spotify-hub": async () => (await import("./pages/spotify-hub/state.svelte")).spotifyHubState.load(),
  "discord-quests": async (signal) => {
    const { discordQuests } = await import("./pages/discord-quests/state.svelte");
    for (const url of await discordQuests.preload(signal)) {
      const image = new Image();
      image.referrerPolicy = "no-referrer";
      image.src = url;
    }
  },
  "windows-optimization": async () => (await import("./pages/windows-optimization/debloat/state.svelte")).debloat.load(),
  "system-cleaner": async () => (await import("./pages/system-cleaner/state.svelte")).cleanerState.load(),
  "system-maintenance": async () => (await import("./pages/system-maintenance/state.svelte")).maintenanceState.load(),
};

/** Resolves when the page has nothing better to do. */
function idle(): Promise<void> {
  return new Promise((resolve) => {
    if (typeof requestIdleCallback === "function") requestIdleCallback(() => resolve(), { timeout: 2000 });
    else setTimeout(resolve, 50);
  });
}

/** `isOpenable` is asked again for each page: an owner's page opens, or Discord Quests is hidden, meanwhile. */
export async function warmUp(
  pages: readonly WarmPage[],
  load: (id: string, module: PageModule) => Promise<void>,
  isOpenable: (id: string) => boolean,
  signal: AbortSignal,
  looks: typeof firstLook = firstLook,
  rest: () => Promise<void> = idle,
) {
  const steps = [
    // All the code first: it is the same wait for every page, and the smaller one.
    ...pages.flatMap(({ id, load: module }) => (module ? [{ id, run: () => load(id, module) }] : [])),
    ...pages.flatMap(({ id }) => (looks[id] ? [{ id, run: () => looks[id](signal) }] : [])),
  ];
  for (const step of steps) {
    await rest();
    if (signal.aborted) return;
    if (!isOpenable(step.id)) continue;
    // The page tries again, and says what is wrong, when it is opened.
    await Promise.resolve(step.run()).catch(() => {});
  }
}
