<script lang="ts">
  import ConfirmHost from "../lib/components/ConfirmHost.svelte";
  import TooltipHost from "../lib/components/TooltipHost.svelte";
  import ContextMenuHost from "../lib/components/ContextMenuHost.svelte";
  import { whatsNew } from "../lib/whats-new.svelte";
  import { onMount, tick, untrack, type Component } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { pages, type PageId } from "./pages/registry";
  import { canOpen, isSidebarToggle, pageForShortcut } from "../lib/sidebar";
  import { nav } from "../lib/nav.svelte";
  import { settings } from "../lib/settings.svelte";
  import { account } from "./account/account.svelte";
  import type { Profile } from "./account/api";
  import type { WindowsTarget } from "./pages/password-manager/state.svelte";
  import { mainReady, whenShown } from "../lib/startup";
  import { toast } from "../lib/toast.svelte";
  import { schedulePreload } from "./preload";
  import { WarmUp } from "./warm-up";
  import { featureReadiness } from "./feature-readiness.svelte";
  import { onStorageRestored, readJson, writeJson } from "../lib/storage";
  import ContentArea from "./shell/ContentArea.svelte";
  import { PageModules } from "./shell/page-modules.svelte";
  import Sidebar from "./shell/Sidebar.svelte";
  import Titlebar from "./shell/Titlebar.svelte";

  let maximized = $state(false);
  let launchKnown = $state(!isTauri());
  let NotesHost = $state<Component>();
  let PinOffer = $state<Component>();
  const modules = new PageModules();
  const warmUp = new WarmUp((work) => schedulePreload(work));
  const recentKey = "myle.recentPages";
  let recent = $state.raw(readJson<PageId[]>(recentKey, [], (value) => Array.isArray(value) && value.every(id => typeof id === "string")));
  let backgroundReady = $state(false);
  let inventoryReady = $state(false);
  const ownerAccess = $derived(account.accessKnown && account.owner);
  const gameEnabled = $derived(featureReadiness.status("game-saves") === true);
  let githubCleanup: (() => void) | undefined;
  interface Bootstrap {
    page: PageId | null;
    profileReady: boolean;
    profile: Profile | null;
    accountError: string | null;
  }
  // Modals cover the frame, or the whole window while it is maximized (tokens.css, lib/portal.ts).
  $effect(() => {
    document.documentElement.classList.toggle("maximized", maximized);
  });

  $effect(() => {
    if (whatsNew.shown && !NotesHost) {
      void import("../lib/components/WhatsNewHost.svelte").then(({ default: Host }) => { NotesHost = Host; }).catch(() => {});
    }
  });

  // Notices changed project folders for the owner, whichever page is open. Only the page's state is loaded here; the page itself stays lazy.
  // It stops again when the owner signs out.
  $effect(() => {
    if (!isTauri() || !ownerAccess) return;
    let active = true;
    let stop: (() => void) | undefined;
    warmUp.enqueue("owner:project-watch", 45, async (signal) => {
      const { projectBackupsState } = await import("./pages/project-backups/state.svelte");
      if (signal.aborted || !active) return;
      stop = () => {
        projectBackupsState.stopDetection();
        projectBackupsState.forget();
      };
      await projectBackupsState.startDetection();
    });
    return () => {
      active = false;
      warmUp.remove("owner:project-watch");
      if (stop) stop();
      else if (modules.loaded["project-backups"]) {
        void import("./pages/project-backups/state.svelte").then(({ projectBackupsState }) => {
          if (!ownerAccess) projectBackupsState.forget();
        }).catch(() => {});
      }
      if (githubCleanup) githubCleanup();
      else if (modules.loaded["github-releases"]) {
        void import("./pages/github-releases/state.svelte").then(({ githubReleases }) => {
          if (!ownerAccess) githubReleases.forget();
        }).catch(() => {});
      }
      githubCleanup = undefined;
      if (modules.loaded["steam-automation"]) {
        void import("./pages/steam-automation/state.svelte").then(({ forgetSteamAutomation }) => {
          if (!ownerAccess) forgetSteamAutomation();
        }).catch(() => {});
      }
    };
  });

  let previousPage: PageId = "install-apps";
  $effect(() => {
    const id = nav.current;
    if (!isTauri() || !launchKnown || id === previousPage) return;
    const previous = previousPage;
    previousPage = id;
    untrack(() => {
      const next = [id, ...recent.filter(page => page !== id)].slice(0, 5);
      recent = next;
      writeJson(recentKey, next);
      if (featureReadiness.setupLabel(previous) || previous === "game-saves") void featureReadiness.refresh();
    });
  });

  $effect(() => {
    if (!backgroundReady) return;
    for (const page of pages) {
      const last = recent.indexOf(page.id);
      const priority = page.id === "uninstall-apps" ? 0
        : page.id === "system-cleaner" ? 9
        : page.ownerOnly ? 22 + (last < 0 ? 8 : last)
        : last >= 0 ? 12 + last
        : ["settings", "system-maintenance", "password-manager", "game-saves", "discord-quests"].includes(page.id) ? 35
        : null;
      if (!canOpen(page, ownerAccess, settings.showDiscordQuests)
          || featureReadiness.status(page.id) !== true || priority === null) {
        warmUp.remove(page.id);
        continue;
      }
      const load = page.load;
      if (page.id === "install-apps" || !load) continue;
      warmUp.enqueue(page.id, priority, async (signal) => {
        if (signal.aborted || !canOpen(page, ownerAccess, settings.showDiscordQuests)
            || featureReadiness.status(page.id) !== true) return;
        await modules.load(page.id, load);
        if (signal.aborted) return;
        if (page.id === "system-cleaner") {
          const { cleanerState } = await import("./pages/system-cleaner/state.svelte");
          if (!signal.aborted) await cleanerState.load(true);
        } else if (page.id === "system-maintenance") {
          const { maintenanceState } = await import("./pages/system-maintenance/state.svelte");
          if (!signal.aborted) await maintenanceState.load();
        } else if (page.id === "game-saves") {
          const { gameSavesState } = await import("./pages/game-saves/state.svelte");
          if (!signal.aborted) await gameSavesState.preload();
        } else if (page.id === "discord-quests") {
          const { discordQuests } = await import("./pages/discord-quests/state.svelte");
          if (signal.aborted) return;
          const artwork = await discordQuests.preload(signal);
          if (signal.aborted || featureReadiness.status(page.id) !== true) return;
          for (const url of new Set(artwork)) {
            const image = new Image();
            image.referrerPolicy = "no-referrer";
            image.src = url;
          }
        } else if (page.id === "github-releases") {
          const { githubReleases } = await import("./pages/github-releases/state.svelte");
          if (!signal.aborted && ownerAccess) githubCleanup = () => githubReleases.forget();
        }
      });
    }
    if (inventoryReady) warmUp.enqueue("uninstall-inventory", 18, async (signal) => {
      const { uninstallState } = await import("./pages/uninstall-apps/state.svelte");
      await uninstallState.preload(signal);
    });
  });

  let handoverComplete = $state(false);
  $effect(() => {
    if (!handoverComplete || !gameEnabled) return;
    let active = true;
    let stop: (() => void) | undefined;
    void import("./pages/game-saves/state.svelte").then(({ gameSavesState }) => {
      if (!active) return;
      gameSavesState.startWatcher();
      stop = () => gameSavesState.stopWatcher();
    }).catch(() => {});
    return () => {
      active = false;
      stop?.();
    };
  });

  onMount(() => {
    if (!isTauri()) return;
    let disposed = false;
    let navigated = false;
    const initialPage = nav.current;
    let unlockRequest: Promise<void> | null = null;

    function navigate(page: PageId) {
      if (disposed) return;
      navigated = true;
      nav.go(page);
      launchKnown = true;
    }

    function openVault() {
      if (disposed) return;
      navigate("password-manager");
      unlockRequest ??= import("./pages/password-manager/state.svelte")
        .then(({ passwords }) => { if (!disposed) return passwords.wantUnlock(); })
        .catch(() => {})
        .finally(() => { unlockRequest = null; });
    }

    const unlisten = listen<PageId>("myle-navigate", (event) => navigate(event.payload));
    const unlistenUnlock = listen("myle-unlock-wanted", () => {
      openVault();
    });
    const unlistenWindows = listen<WindowsTarget>("passwords-windows-target", (event) => {
      if (disposed) return;
      navigate("password-manager");
      void import("./pages/password-manager/state.svelte").then(({ passwords }) => {
        if (!disposed) passwords.windowsTarget = event.payload;
      }).catch(() => {});
    });
    const refreshFeatures = () => { if (!disposed) void featureReadiness.refresh(); };
    const unlistenFeatures = ["passwords-changed", "discord-quests://status", "myle-feature-readiness"]
      .map(event => listen(event, refreshFeatures).catch(() => undefined));
    const offRestore = onStorageRestored(refreshFeatures);
    window.addEventListener("focus", refreshFeatures);
    // Rust can release queued navigation once these listeners are registered.
    const boot = Promise.allSettled([unlisten, unlistenUnlock, unlistenWindows])
      .then(() => disposed ? undefined : invoke<Bootstrap>("bootstrap_app")).catch(() => undefined);
    void boot.then((data) => {
      const page = data?.page;
      if (disposed || navigated || nav.current !== initialPage || !page) return;
      if (page === "password-manager") openVault();
      else navigate(page);
    }).finally(async () => {
      if (disposed) return;
      launchKnown = true;
      await tick();
      if (!disposed) mainReady();
    });

    const shown = whenShown();
    void account.init(shown, boot.then((data) => {
      if (data?.accountError) throw new Error(data.accountError);
      return data?.profileReady ? { profile: data.profile } : undefined;
    }));
    // The feature probe also runs in the tray, where configured save watchers still work.
    void shown.then(() => {
      if (disposed) return;
      handoverComplete = true;
      refreshFeatures();
    });
    const cancelBackground = schedulePreload(async () => { backgroundReady = true; }, 2500);
    const cancelInventory = schedulePreload(async () => { inventoryReady = true; }, 10_000);
    const cancelNotices = schedulePreload(async (signal) => {
      const { default: Pin } = await import("../lib/components/TaskbarPin.svelte");
      if (signal.aborted) return;
      PinOffer = Pin;
      await whatsNew.checkAfterStart();
      if (signal.aborted) return;
      const { settingsUpdater } = await import("../lib/updater-state.svelte");
      if (signal.aborted) return;
      if (await settingsUpdater.check({ deferred: true }) && !signal.aborted) {
        toast.info("A MYLE update is available.", { label: "Open Settings", run: () => nav.go("settings") });
      }
    });
    return () => {
      disposed = true;
      cancelBackground();
      cancelInventory();
      warmUp.close();
      cancelNotices();
      offRestore();
      window.removeEventListener("focus", refreshFeatures);
      for (const listener of unlistenFeatures) void listener.then((off) => off?.());
      void unlisten.then((off) => off()).catch(() => {});
      void unlistenUnlock.then((off) => off()).catch(() => {});
      void unlistenWindows.then((off) => off()).catch(() => {});
    };
  });

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented) return;
    if (isSidebarToggle(e)) {
      e.preventDefault();
      nav.toggleSidebar();
      return;
    }
    // Ctrl+1 … Ctrl+9, Ctrl+0 and Ctrl+. (lib/sidebar.ts), unless a dialog is open.
    const page = pageForShortcut(
      pages.filter((p) => canOpen(p, ownerAccess, settings.showDiscordQuests)),
      e,
    );
    if (page && !document.querySelector('[aria-modal="true"], dialog[open]')) {
      e.preventDefault();
      nav.go(page.id);
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="shell" class:collapsed={nav.collapsed} class:maximized>
  <div class="app-backdrop" aria-hidden="true"></div>
  <Titlebar bind:maximized />
  <Sidebar {modules} />
  <ContentArea {modules} {launchKnown} />
</div>

{#if PinOffer}<PinOffer />{/if}
{#if NotesHost}<NotesHost />{/if}
<ConfirmHost />
<TooltipHost />
<ContextMenuHost appActions />

<style>
  .shell { --frame-gap: var(--gap); position: relative; isolation: isolate; display: grid; grid-template-areas: "title title" "side main"; grid-template-rows: var(--titlebar-h) minmax(0, 1fr); grid-template-columns: var(--sidebar-w) minmax(0, 1fr); gap: var(--chrome-gap) var(--frame-gap); width: calc(100vw - var(--window-inset) * 2); height: calc(100vh - var(--window-inset) * 2); margin: var(--window-inset); border-radius: var(--window-radius); padding: 0 var(--frame-gap) var(--frame-gap); overflow: hidden; background: linear-gradient(180deg, var(--window-fill-top), var(--window-fill-bottom)); box-shadow: var(--window-shadow); transition: grid-template-columns var(--dur-med) var(--ease-out); }

  .shell > :global(.app-backdrop) { position: absolute; inset: 0; z-index: 0; border-radius: inherit; }

  .shell > :global(.titlebar),
  .shell > :global(.sidebar),
  .shell > :global(.content) { z-index: 1; }

  .shell > :global(.sidebar),
  .shell > :global(.content) { border-color: color-mix(in srgb, var(--glass-border), var(--text-2) 18%); }

  /* One continuous masked rim avoids doubled lines and clipped corner highlights. */
  .shell::before { content: ""; position: absolute; z-index: 4; inset: 0; padding: 1px; border-radius: inherit; background: var(--window-border); mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0); mask-composite: exclude; pointer-events: none; }

  .shell.collapsed { grid-template-columns: var(--sidebar-w-collapsed) minmax(0, 1fr); }

  .shell.maximized { width: 100vw; height: 100vh; margin: 0; border-radius: 0; box-shadow: none; }

  .shell.maximized::before { opacity: 0; }

  :global(:root.solid) .shell { background: var(--shell-fill); }
</style>
