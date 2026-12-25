<script lang="ts">
  import { onMount } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { onBackButtonPress } from "@tauri-apps/api/app";
  import { listen } from "@tauri-apps/api/event";
  import Lock from "@lucide/svelte/icons/lock";
  import Settings from "@lucide/svelte/icons/settings";
  import ConfirmHost from "../lib/components/ConfirmHost.svelte";
  import Logo from "../lib/components/Logo.svelte";
  import Toaster from "../lib/components/Toaster.svelte";
  import { confirmState } from "../lib/confirm.svelte";
  import { errorMessage } from "../lib/errors";
  import { toast } from "../lib/toast.svelte";
  import { passwordsApi as api } from "../app/pages/password-manager/api";
  import PasswordManager from "../app/pages/password-manager/PasswordManager.svelte";
  import { passwords as p } from "../app/pages/password-manager/state.svelte";
  import { account } from "./account.svelte";
  import Scanner from "./Scanner.svelte";
  import { scanner } from "./camera.svelte";
  import { shell } from "./shell.svelte";
  import UpdateBanner from "./UpdateBanner.svelte";
  import { updater } from "./updater.svelte";
  import Welcome from "./Welcome.svelte";

  /** This phone has a vault: null until known. */
  let hasVault = $state<boolean | null>(null);
  /* Out of sight: the page is covered. On iPhone this blur comes after the app switcher's picture, so the native side covers the window first; Android keeps the app out of Recents. */
  let away = $state(false);
  let settingsSheet = $state<Promise<typeof import("./SettingsSheet.svelte")> | null>(null);

  const welcome = $derived(account.loaded && !account.profile);

  // Loaded the first time it opens, whatever opens it: the bar's gear, the vault's menu or the sync mark.
  $effect(() => {
    if (!shell.settingsOpen) return;
    settingsSheet ??= import("./SettingsSheet.svelte").catch((error: unknown) => {
      settingsSheet = null;
      shell.settingsOpen = false;
      toast.error({ title: "Couldn't open Settings", detail: errorMessage(error) });
      throw error;
    });
  });

  $effect(() => {
    if (account.resetVersion) {
      hasVault = false;
    }
  });

  // The camera never stays open over a locked vault: Lock now, the idle lock, or the app put away.
  $effect(() => {
    if (p.status !== "unlocked" && scanner.active) scanner.stop();
  });

  onMount(() => {
    // Face ID's key can no longer open the vault (Face ID changed, or it was kept the old way): it turned itself off, and this says why. Before anything asks about it.
    const quickUnlockOff = listen<string>("passwords-quick-unlock-off", (event) => toast.error(event.payload)).catch(() => null);
    void account.init();
    void api
      .status()
      .then((info) => {
        hasVault = info.status !== "new";
        p.pageOpened();
      })
      .catch(() => (hasVault = true));
    void updater.check();

    const onVisibility = () => void visibilityChanged(document.visibilityState === "hidden");
    document.addEventListener("visibilitychange", onVisibility);
    const back = onBackButtonPress(goBack).catch(() => null);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      void back.then((listener) => listener?.unregister());
      void quickUnlockOff.then((unlisten) => unlisten?.());
    };
  });

  async function visibilityChanged(hidden: boolean) {
    if (hidden) {
      away = true;
      void api.appHidden(true).catch(() => {});
      return;
    }
    // Back from Android's sign-in tab without signing in (closed).
    account.resumed();
    const locked = await api.appHidden(false).catch(() => false);
    if (locked) {
      // Face ID or the fingerprint asks at once, as on opening the app.
      p.pageOpened();
      await p.lock();
    }
    away = false;
    if (p.status === "unlocked" || locked) void p.syncNow();
    updater.resumed();
  }

  /* Android's back button: closes what is open, then goes back a step; on the list, it leaves the app (the vault locks with it). */
  function goBack() {
    if (scanner.active) {
      scanner.stop();
    } else if (confirmState.current) {
      confirmState.answer(false);
    } else if (shell.settingsOpen && document.querySelector('.backdrop > [role="dialog"]')) {
      // A dialog opened from Settings (Change master password) closes first.
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    } else if (shell.settingsOpen) {
      shell.settingsOpen = false;
    } else if (document.querySelector('[role="dialog"], .popover > .panel')) {
      // Dialogs and menus close on Escape.
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    } else if (p.selecting) {
      p.stopSelecting();
    } else if (p.panel.kind === "edit" && p.panel.id) {
      void p.show({ kind: "view", id: p.panel.id });
    } else if (p.panel.kind !== "none" || p.screen !== "logins") {
      // Asks first when something in it is not saved.
      void p.show({ kind: "none" });
    } else if (isTauri()) {
      void invoke("mobile_leave");
    }
  }
</script>

<div class="app-backdrop" aria-hidden="true"></div>

<div class="shell" class:away>
  <header class="bar">
    <span class="brand"><Logo size={26} /><span>MYLE Passwords</span></span>
    {#if p.status === "unlocked"}
      <button class="icon-btn" title="Lock now" aria-label="Lock the vault" onclick={() => p.lock()}><Lock size={18} /></button>
    {/if}
    {#if !welcome}
      <button class="icon-btn account" class:signed-in={!!account.profile} aria-label="Settings" onclick={() => (shell.settingsOpen = true)}>
        <Settings size={18} />
      </button>
    {/if}
  </header>

  <UpdateBanner />

  <main>
    {#if !account.loaded || hasVault === null}
      <!-- A moment: whether this phone has a vault and an account. -->
    {:else if welcome}
      <Welcome />
    {:else}
      <PasswordManager />
    {/if}
  </main>
</div>

{#if settingsSheet}
  {#await settingsSheet then { default: SettingsSheet }}
    <SettingsSheet />
  {:catch}
    <!-- Said in a message, and closed again. -->
  {/await}
{/if}
<Toaster />
<ConfirmHost />
<Scanner />

<style>
  .shell { display: flex; flex-direction: column; height: 100%; padding-right: env(safe-area-inset-right); padding-left: env(safe-area-inset-left); }

  /* The bar: frosted glass over the page, lit along its lower edge, the same panel colours as MYLE's title bar on Windows. */
  .bar { position: relative; z-index: 5; display: flex; flex: none; align-items: center; gap: 6px; padding: calc(env(safe-area-inset-top) + 10px) 12px 10px 16px; border-bottom: 1px solid var(--glass-border); background: linear-gradient(180deg, rgb(255 255 255 / 0.05), rgb(255 255 255 / 0.01)), color-mix(in srgb, var(--bg-1) 82%, transparent); box-shadow: inset 0 -1px 0 rgb(255 255 255 / 0.04), 0 10px 28px -18px rgb(0 0 0 / 0.7); backdrop-filter: blur(18px) saturate(140%); -webkit-backdrop-filter: blur(18px) saturate(140%); }

  .brand :global(img) { filter: drop-shadow(0 4px 10px rgb(0 0 0 / 0.35)); }

  .brand { display: inline-flex; flex: 1; min-width: 0; align-items: center; gap: 10px; font-family: var(--font-sans); font-size: var(--fs-xl); font-weight: 650; }

  .brand > span { min-width: 0; overflow-wrap: anywhere; }


  .account.signed-in { color: var(--ok); }

  main { display: flex; flex: 1; flex-direction: column; min-height: 0; padding: 14px 14px calc(env(safe-area-inset-bottom) + 12px); overflow: auto; }

  /* Out of sight: nothing readable in the app switcher. */
  .away main { filter: blur(18px); }
</style>
