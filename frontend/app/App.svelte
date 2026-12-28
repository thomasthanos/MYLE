<script lang="ts">
  import ConfirmHost from "../lib/components/ConfirmHost.svelte";
  import LeavingHost from "../lib/components/LeavingHost.svelte";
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
  import { mainEntered, mainReady, whenOpened, whenShown } from "../lib/startup";
  import { toast } from "../lib/toast.svelte";
  import { updater } from "../lib/updater.svelte";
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
  /** The window is open: it fades in over the splash, which goes once it is covered (backend/src/opening.rs). */
  let entered = $state(!isTauri());
  let NotesHost = $state<Component>();
  let PinOffer = $state<Component>();
  const modules = new PageModules();
  const warmUp = new WarmUp((work) => schedulePreload(work));
  const recentKey = "myle.recentPages";
  let recent = $state.raw(readJson<PageId[]>(recentKey, [], (value) => Array.isArray(value) && value.every(id => typeof id === "string")));
  let backgroundReady = $state(false);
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
  // The notices at the corner of the screen run on their own and cannot read this window's theme.
  $effect(() => {
    if (isTauri()) void invoke("set_notice_theme", { navy: settings.dark }).catch(() => {});
  });

  $effect(() => {
    document.documentElement.classList.toggle("maximized", maximized);
  });

  $effect(() => {
    if (whatsNew.open && !NotesHost) {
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

  // An update that did not go in is said once, wherever the user is; its own dialog shows it by itself.
  const notInstalled = $derived(updater.state.problem?.during === "install" ? updater.state.problem.text : "");
  $effect(() => {
    if (notInstalled) untrack(() => {
      if (!whatsNew.open) toast.error({ title: "The update was not installed", detail: notInstalled }, { label: "See what to do", run: () => whatsNew.showUpcoming() });
    });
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
      const priority = page.id === "system-cleaner" ? 9
        : page.ownerOnly ? 22 + (last < 0 ? 8 : last)
        : last >= 0 ? 12 + last
        : ["settings", "system-maintenance", "password-manager", "game-saves"].includes(page.id) ? 35
        : null;
      if (!canOpen(page, ownerAccess)
          || featureReadiness.status(page.id) !== true || priority === null) {
        warmUp.remove(page.id);
        continue;
      }
      const load = page.load;
      if (page.id === "install-apps" || !load) continue;
      warmUp.enqueue(page.id, priority, async (signal) => {
        if (signal.aborted || !canOpen(page, ownerAccess)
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
        } else if (page.id === "github-releases") {
          const { githubReleases } = await import("./pages/github-releases/state.svelte");
          if (!signal.aborted && ownerAccess) githubCleanup = () => githubReleases.forget();
        }
      });
    }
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
    const unlistenEntry = listen<string>("passwords-show-entry", (event) => {
      if (disposed) return;
      navigate("password-manager");
      void import("./pages/password-manager/state.svelte").then(({ passwords }) => {
        if (!disposed) return passwords.showEntry(event.payload);
      }).catch(() => {});
    });
    const refreshFeatures = () => { if (!disposed) void featureReadiness.refresh(); };
    const unlistenFeatures = ["passwords-changed", "myle-feature-readiness"]
      .map(event => listen(event, refreshFeatures).catch(() => undefined));
    const offRestore = onStorageRestored(refreshFeatures);
    window.addEventListener("focus", refreshFeatures);
    // Rust can release queued navigation once these listeners are registered.
    const boot = Promise.allSettled([unlisten, unlistenUnlock, unlistenWindows, unlistenEntry])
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
    void whenOpened().then(() => (entered = true));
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
    const cancelNotices = schedulePreload(async (signal) => {
      const { default: Pin } = await import("../lib/components/TaskbarPin.svelte");
      if (signal.aborted) return;
      PinOffer = Pin;
      await whatsNew.checkAfterStart();
    });
    void updater.start().catch(() => {});
    return () => {
      disposed = true;
      cancelBackground();
      warmUp.close();
      cancelNotices();
      offRestore();
      window.removeEventListener("focus", refreshFeatures);
      for (const listener of unlistenFeatures) void listener.then((off) => off?.());
      void unlisten.then((off) => off()).catch(() => {});
      void unlistenUnlock.then((off) => off()).catch(() => {});
      void unlistenWindows.then((off) => off()).catch(() => {});
      void unlistenEntry.then((off) => off()).catch(() => {});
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
      pages.filter((p) => canOpen(p, ownerAccess)),
      e,
    );
    if (page && !document.querySelector('[aria-modal="true"], dialog[open]')) {
      e.preventDefault();
      nav.go(page.id);
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="shell" class:collapsed={nav.collapsed} class:maximized class:waiting={!entered} ontransitionend={(event) => event.target === event.currentTarget && event.propertyName === "opacity" && mainEntered()}>
  <div class="app-backdrop" aria-hidden="true"></div>
  <Titlebar bind:maximized />
  <Sidebar {modules} />
  <ContentArea {modules} {launchKnown} />
</div>

{#if PinOffer}<PinOffer />{/if}
{#if NotesHost}<NotesHost />{/if}
<ConfirmHost />
<LeavingHost />
<TooltipHost />
<ContextMenuHost appActions />

<style>
  .shell { --frame-gap: var(--gap); position: relative; isolation: isolate; display: grid; grid-template-areas: "title title" "side main"; grid-template-rows: var(--titlebar-h) minmax(0, 1fr); grid-template-columns: var(--sidebar-w) minmax(0, 1fr); gap: var(--chrome-gap) var(--frame-gap); width: calc(100vw - var(--window-inset) * 2); height: calc(100vh - var(--window-inset) * 2); margin: var(--window-inset); border-radius: var(--window-radius); padding: 0 var(--frame-gap) var(--frame-gap); overflow: hidden; }

  .shell > :global(.app-backdrop) { position: absolute; inset: 0; z-index: 0; border-radius: inherit; }

  .shell > :global(.titlebar),
  .shell > :global(.sidebar),
  .shell > :global(.content) { z-index: 1; }

  .shell > :global(.sidebar),
  .shell > :global(.content) { border-color: var(--shell-rim); }

  /* The page stands on the window itself. */
  .shell > :global(.content) { background: none; box-shadow: none; }

  /* One continuous masked rim avoids doubled lines and clipped corner highlights. */
  .shell::before { content: ""; position: absolute; z-index: 4; inset: 0; padding: 1px; border-radius: inherit; background: var(--window-border); mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0); mask-composite: exclude; pointer-events: none; }

  .shell.collapsed { grid-template-columns: var(--sidebar-w-collapsed) minmax(0, 1fr); }

  .shell { opacity: 1; transition: opacity 220ms var(--ease-out); }

  /* Not 0: Chromium holds a page's first paint back for half a second while nothing in it can be seen, and the fade would be over before it. */
  .shell.waiting { opacity: 0.01; }

  .shell.maximized { width: 100vw; height: 100vh; margin: 0; border-radius: 0; box-shadow: none; }

  .shell.maximized::before { opacity: 0; }

  .shell { background: var(--shell-fill); }
</style>
