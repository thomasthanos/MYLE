<script lang="ts">
  import ConfirmHost from "../lib/components/ConfirmHost.svelte";
  import TooltipHost from "../lib/components/TooltipHost.svelte";
  import ContextMenuHost from "../lib/components/ContextMenuHost.svelte";
  import { whatsNew } from "../lib/whats-new.svelte";
  import { onMount, tick, type Component } from "svelte";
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
  import ContentArea from "./shell/ContentArea.svelte";
  import { PageModules } from "./shell/page-modules.svelte";
  import Sidebar from "./shell/Sidebar.svelte";
  import Titlebar from "./shell/Titlebar.svelte";

  let maximized = $state(false);
  let launchKnown = $state(!isTauri());
  let NotesHost = $state<Component>();
  let PinOffer = $state<Component>();
  const modules = new PageModules();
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
  let projectBackupsStarted = false;
  $effect(() => {
    if (!isTauri() || account.owner === projectBackupsStarted) return;
    projectBackupsStarted = account.owner;
    const start = projectBackupsStarted;
    void import("./pages/project-backups/state.svelte").then(({ projectBackupsState }) => {
      if (start !== account.owner) return;
      if (start) return projectBackupsState.startDetection();
      projectBackupsState.stopDetection();
      projectBackupsState.forget();
    });
    // What the owner's pages knew does not stay in memory after they sign out.
    if (!start) void import("./pages/github-releases/state.svelte").then(({ githubReleases }) => githubReleases.forget());
  });

  onMount(() => {
    if (!isTauri()) return;
    let disposed = false;
    let navigated = false;
    const initialPage = nav.current;
    let stopGameWatcher: (() => void) | undefined;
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
    // Save-change notifications also work when MYLE starts directly in the tray.
    void shown.then(async () => {
      if (disposed) return;
      const { gameSavesState } = await import("./pages/game-saves/state.svelte");
      if (disposed) return;
      gameSavesState.startWatcher();
      stopGameWatcher = () => gameSavesState.stopWatcher();
    }).catch(() => {});
    const cancelGamePreload = schedulePreload(async (signal) => {
      const { gameSavesState } = await import("./pages/game-saves/state.svelte");
      if (!signal.aborted) await gameSavesState.preload();
    }, 5_000);
    const cancelWarmUp = schedulePreload(async (signal) => {
      const { warmUp } = await import("./warm-up");
      if (signal.aborted) return;
      const candidates = pages.filter(({ id }) => id !== "password-manager" && id !== "uninstall-apps");
      await warmUp(candidates, (id, load) => modules.load(id, load), (id) => {
        const page = candidates.find((item) => item.id === id);
        return !!page && canOpen(page, account.owner, settings.showDiscordQuests);
      }, signal);
    }, 20_000);
    // Reading the installed apps takes seconds (Windows lists the Store's through PowerShell), so it waits until the start is over.
    const cancelUninstallPreload = schedulePreload(async (signal) => {
      const page = pages.find((item) => item.id === "uninstall-apps");
      if (page?.load) void modules.load(page.id, page.load);
      const { uninstallState } = await import("./pages/uninstall-apps/state.svelte");
      await uninstallState.preload(signal);
    }, 15_000);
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
      cancelGamePreload();
      cancelWarmUp();
      cancelUninstallPreload();
      cancelNotices();
      stopGameWatcher?.();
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
      pages.filter((p) => canOpen(p, account.owner, settings.showDiscordQuests)),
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
