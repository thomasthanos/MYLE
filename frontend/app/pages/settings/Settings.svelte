<script lang="ts">
  import BrowserFilling from "../password-manager/BrowserFilling.svelte";
  import LocalExtensionUpdate from "../../../lib/components/LocalExtensionUpdate.svelte";
  import { onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { slide } from "svelte/transition";
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FolderSync from "@lucide/svelte/icons/folder-sync";
  import Gift from "@lucide/svelte/icons/gift";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import Moon from "@lucide/svelte/icons/moon";
  import PanelBottomClose from "@lucide/svelte/icons/panel-bottom-close";
  import Power from "@lucide/svelte/icons/power";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import Search from "@lucide/svelte/icons/search";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import Logo from "../../../lib/components/Logo.svelte";
  import { settings } from "../../../lib/settings.svelte";
  import { whatsNew } from "../../../lib/whats-new.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import AccountCard from "./AccountCard.svelte";
  import SyncedData from "./SyncedData.svelte";
  import ThemeComparison from "./ThemeComparison.svelte";
  import UpdateAction from "./UpdateAction.svelte";
  import { passwordsApi, type BrowserSetup } from "../password-manager/api";
  import { EXTENSION_URL } from "../../../lib/extension";
  import { FIREFOX_EXTENSION_URL } from "../../../lib/extension";
  import { errorMessage as message } from "../../../lib/errors";

  const REPO_URL = "https://github.com/thomasthanos/MYLE";

  /** How the browsers reach MYLE, for the extension's line; null until known. */
  let browser = $state<BrowserSetup | null>(null);
  let browserError = $state("");
  let showBrowserSetup = $state(false);
  let showSyncedData = $state(false);
  let version = $state("");

  /** Starting with Windows (the Startup shortcut), and how the app opens then. */
  let startup = $state({ enabled: false, minimized: true, canChange: false });
  let startupBusy = $state(false);

  let legacyCleanupService = $state(false);
  let removingCleanupService = $state(false);

  /** Closing the window keeps the app running next to the clock. */
  let keepInTray = $state(false);

  /** "Show ThomasT as the publisher": only offered by a copy signed with that certificate. */
  let publisher = $state<{ name: string; trusted: boolean; machine: boolean } | null>(null);
  let trusting = $state(false);

  /** For every account on this PC, which the administrator prompt needs: Windows asks for administrator rights. */
  async function trustMachine() {
    if (!publisher || trusting) return;
    trusting = true;
    try {
      if (await invoke<boolean>("publisher_trust_machine")) {
        publisher = { ...publisher, trusted: true, machine: true };
        toast.success(`Windows now shows ${publisher.name} as MYLE's publisher in administrator prompts too.`);
      } else {
        toast.info("Nothing changed: administrator rights were declined.");
      }
    } catch (error) {
      toast.error(message(error));
    } finally {
      trusting = false;
    }
  }

  /** Windows asks the user itself; this waits for their answer. */
  async function trustPublisher() {
    if (!publisher || trusting) return;
    trusting = true;
    try {
      if (await invoke<boolean>("publisher_trust")) {
        publisher = { ...publisher, trusted: true };
        toast.success(`Windows now shows ${publisher.name} as MYLE's publisher.`);
      } else {
        toast.info("Not trusted: Windows was told no.");
      }
    } catch (error) {
      toast.error(message(error));
    } finally {
      trusting = false;
    }
  }

  onMount(() => {
    if (!isTauri()) return;
    void getVersion().then((v) => (version = v)).catch(() => {});
    void invoke<typeof publisher>("publisher_get").then((value) => (publisher = value)).catch(() => {});
    void invoke<typeof startup>("startup_get").then((value) => (startup = value)).catch(() => {});
    void invoke<boolean>("tray_get").then((value) => (keepInTray = value)).catch(() => {});
    void invoke<boolean>("cleanup_service_installed")
      .then((value) => (legacyCleanupService = value))
      .catch(() => {});
    void passwordsApi.browserGet().then(
      (setup) => (browser = setup),
      (error) => (browserError = message(error)),
    );
  });

  const installedBrowsers = $derived(browser?.installedBrowsers ?? []);
  const installedWithExtension = $derived(installedBrowsers.filter((b) => b.extensionInstalled));
  const hasInstalledExtension = $derived(!!browser?.lastContact || installedWithExtension.length > 0);
  const showChromeInstall = $derived(
    !hasInstalledExtension &&
      EXTENSION_URL.startsWith("https://") &&
      (installedBrowsers.length === 0 || installedBrowsers.some((b) => b.family === "chromium")),
  );
  const showFirefoxInstall = $derived(
    !hasInstalledExtension &&
      FIREFOX_EXTENSION_URL.startsWith("https://") &&
      (installedBrowsers.length === 0 || installedBrowsers.some((b) => b.family === "firefox")),
  );

  function formatBrowserList(names: string[]): string {
    if (names.length <= 1) return names[0] ?? "";
    if (names.length === 2) return `${names[0]} or ${names[1]}`;
    return `${names.slice(0, -1).join(", ")} or ${names[names.length - 1]}`;
  }

  /** The extension's state in a few words: what the user can do next. */
  const extensionState = $derived.by(() => {
    if (browserError) return { title: "Browser connection unknown", detail: browserError };
    if (!browser) return { title: "Checking browser…", detail: "" };
    if (!browser.enabled) return { title: "Browser filling is off", detail: "Turn it on in Password Manager → Browser filling." };
    if (browser.registrationError) return { title: "Cannot reach MYLE", detail: browser.registrationError };
    if (browser.lastContact) return { title: `Connected to ${browser.lastContact.browser}`, detail: "Autofill is active on web login fields." };
    if (installedWithExtension.length > 0) {
      return {
        title: `Installed in ${formatBrowserList(installedWithExtension.map((b) => b.name))}`,
        detail: "Open your browser to connect and fill passwords.",
      };
    }
    if (installedBrowsers.length > 0) {
      const names = formatBrowserList(installedBrowsers.map((b) => b.name));
      return { title: "Not connected yet", detail: `Install the extension in ${names} to fill passwords.` };
    }
    return { title: "Not connected yet", detail: "Install extension to fill passwords in browser." };
  });

  async function setKeepInTray(value: boolean) {
    keepInTray = value;
    try {
      await invoke("tray_set", { enabled: value });
    } catch (error) {
      keepInTray = !value;
      toast.error(`Could not save setting: ${message(error)}`);
    }
  }

  async function setStartup(field: "enabled" | "minimized", value: boolean) {
    startup[field] = value;
    startupBusy = true;
    try {
      if (field === "enabled") await invoke("startup_set_enabled", { enabled: value });
      else await invoke("startup_set_minimized", { minimized: value });
    } catch (error) {
      startup[field] = !value;
      toast.error(`Could not save setting: ${message(error)}`);
    } finally {
      startupBusy = false;
    }
  }


  async function removeCleanupService() {
    removingCleanupService = true;
    try {
      await invoke("cleanup_service_remove");
      legacyCleanupService = false;
      toast.success("The old cleanup service was removed.");
    } catch (error) {
      toast.error(message(error));
    } finally {
      removingCleanupService = false;
    }
  }


  // --- Sections and the search ---------------------
  type SectionId = "account" | "appearance" | "extension" | "startup" | "cleanup" | "updates" | "about";

  /** The words each setting is found by, beyond its title. */
  const words: Record<string, string> = {
    account: "account sign in sign out discord google sync cloud profile saved data preferences backup login",
    theme: "appearance theme dark light navy matte slate blurple discord charcoal black grey gray colour color blue default look",
    discordQuests: "appearance sidebar quest home desktop mobile video game rewards",
    startWindows: "startup start with windows sign in boot launch autostart",
    startMinimized: "startup minimized minimised tray hidden background launch",
    tray: "tray close quit background notification area clock shortcut ctrl shift l browser filling",
    silentCleanup: "cleanup silent administrator admin elevated uac prompt approve leftovers uninstall service permission",
    updates: "updates update version check install download release",
    extension: "browser extension chrome web store edge brave firefox passwords autofill fill passkeys 2fa install",
    about: "about github repository releases what's new changelog notes version",
  };

  let query = $state("");
  const terms = $derived(query.toLowerCase().split(/\s+/).filter(Boolean));

  /** Whether a setting shows for the search (always, with none). */
  function shows(key: string, title: string): boolean {
    if (!terms.length) return true;
    const text = `${title} ${words[key] ?? ""}`.toLowerCase();
    return terms.every((term) => text.includes(term));
  }

  const showing = $derived({
    account: shows("account", "Account & sync"),
    theme: shows("theme", "Theme"),
    discordQuests: shows("discordQuests", "Show Discord Quests"),
    startWindows: shows("startWindows", "Start with Windows"),
    startMinimized: shows("startMinimized", "Start minimized"),
    tray: shows("tray", "Keep running in the tray"),
    silentCleanup: shows("silentCleanup", "Cleanup permissions"),
    updates: shows("updates", "Updates"),
    extension: shows("extension", "Browser extension"),
    about: shows("about", "About MYLE"),
  });

  const sectionShown = $derived<Record<SectionId, boolean>>({
    account: showing.account,
    appearance: showing.theme || showing.discordQuests,
    extension: showing.extension,
    startup: showing.startWindows || (showing.startMinimized && startup.enabled) || showing.tray,
    cleanup: showing.silentCleanup,
    updates: showing.updates,
    about: showing.about,
  });

  const resultCount = $derived(Object.values(sectionShown).filter(Boolean).length);
  const nothingFound = $derived(terms.length > 0 && resultCount === 0);
  const hiddenSection = (id: SectionId) => !sectionShown[id];

  function onKey(event: KeyboardEvent) {
    // Ctrl+F (or "/") searches the settings.
    const target = event.target as HTMLElement | null;
    const typing = !!target?.closest("input, textarea, [contenteditable='true']");
    if ((event.ctrlKey && event.key.toLowerCase() === "f") || (event.key === "/" && !typing)) {
      event.preventDefault();
      document.getElementById("settings-search")?.focus();
    }
  }

  function open(url: string) {
    void openUrl(url).catch((error) => toast.error(`Could not open link: ${message(error)}`));
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="frame">
  <div class="settings-header">
    <div class="header-titles">
      <h1 class="page-title">Settings</h1>
      <p class="page-subtitle">Your account, how MYLE looks and starts, and updates.</p>
    </div>
    <label class="search-bar" aria-label="Search settings">
      <Search size={13} />
      <input id="settings-search" type="search" placeholder="Search settings… (Ctrl+F)" autocomplete="off" spellcheck="false" bind:value={query} onkeydown={(e) => e.key === "Escape" && query && ((query = ""), e.stopPropagation())} />
      {#if query}
        <button class="clear" aria-label="Clear search" onclick={() => (query = "")}>
          <X size={12} />
        </button>
      {/if}
    </label>
  </div>

  {#if nothingFound}
    <div class="empty">
      <Search size={22} />
      <strong>No setting matches “{query}”</strong>
      <small>Try searching for “theme”, “startup”, “tray”, “account” or “update”.</small>
      <button class="btn small" onclick={() => (query = "")}>Clear search</button>
    </div>
  {/if}

  <div class="content" class:filtered={terms.length > 0} class:multiple-results={resultCount > 1} hidden={nothingFound}>
    <div class="column">
      <section id="settings-account" class="group" hidden={hiddenSection("account")} aria-labelledby="account-heading">
        <header class="group-head">
          <h2 id="account-heading">Account &amp; sync</h2>
        </header>
        <div class="stack">
          <AccountCard />
          <div class="more" class:open={showSyncedData}>
            <button
              type="button"
              class="more-summary"
              aria-expanded={showSyncedData}
              onclick={() => (showSyncedData = !showSyncedData)}
            >
              <span class="more-label">
                <FolderSync size={13} />
                <span>What is saved in your account vs. this PC</span>
              </span>
              <span class="more-chevron" aria-hidden="true">
                <ChevronDown size={13} />
              </span>
            </button>
            {#if showSyncedData}
              <div
                class="more-body"
                transition:slide={{ duration: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : 180, easing: cubicOut }}
              >
                <SyncedData />
              </div>
            {/if}
          </div>
        </div>
      </section>

      <section id="settings-startup" class="group" hidden={hiddenSection("startup")} aria-labelledby="startup-heading">
        <header class="group-head">
          <h2 id="startup-heading">Startup &amp; tray</h2>
        </header>
        <div class="panel rows">
          {#if showing.startWindows}
            <label class="row">
              <span class="row-icon"><Power size={13} /></span>
              <span class="text">
                <strong>Start with Windows</strong>
                <small>{startup.canChange ? "Opens MYLE when you sign in to Windows." : "Available in installed app."}</small>
              </span>
              <input type="checkbox" class="switch" checked={startup.enabled} disabled={!startup.canChange || startupBusy} onchange={(e) => void setStartup("enabled", e.currentTarget.checked)} />
            </label>
          {/if}
          {#if showing.startMinimized && startup.enabled}
            <label class="row">
              <span class="row-icon"><Minimize2 size={13} /></span>
              <span class="text">
                <strong>Start minimized</strong>
                <small>
                  {startup.enabled
                    ? "Waits in system tray instead of opening on screen."
                    : "Turn on “Start with Windows” first."}
                </small>
              </span>
              <input type="checkbox" class="switch" checked={startup.minimized} disabled={!startup.enabled || startupBusy} onchange={(e) => void setStartup("minimized", e.currentTarget.checked)} />
            </label>
          {/if}
          {#if showing.tray}
            <label class="row">
              <span class="row-icon"><PanelBottomClose size={13} /></span>
              <span class="text">
                <strong>Keep running in the tray</strong>
                <small>
                  {keepInTray
                    ? "Closing window keeps MYLE in tray (Ctrl+Shift+L works)."
                    : "Closing window quits MYLE completely."}
                </small>
              </span>
              <input type="checkbox" class="switch" checked={keepInTray} onchange={(e) => void setKeepInTray(e.currentTarget.checked)} />
            </label>
          {/if}
        </div>
      </section>

      <section id="settings-cleanup" class="group" hidden={hiddenSection("cleanup")} aria-labelledby="cleanup-heading">
        <header class="group-head">
          <h2 id="cleanup-heading">Uninstall cleanup</h2>
        </header>
        <div class="panel rows">
          <div class="row">
            <span class="row-icon"><ShieldCheck size={13} /></span>
            <span class="text">
              <strong>Cleanup permissions</strong>
              <small>Cleanup uses your Windows account. Administrator approval from that account can be reused in Uninstall Apps for up to five minutes.</small>
            </span>
          </div>
          {#if legacyCleanupService}
            <div class="row">
              <span class="text">
                <strong>Old cleanup service</strong>
                <small>Windows asks for approval to remove this service.</small>
              </span>
              <button type="button" class="btn" disabled={removingCleanupService} onclick={removeCleanupService}>
                {removingCleanupService ? "Removing…" : "Remove service"}
              </button>
            </div>
          {/if}
        </div>
      </section>

      <section id="settings-extension" class="group" hidden={hiddenSection("extension")} aria-labelledby="extension-heading">
        <header class="group-head">
          <h2 id="extension-heading">Browser extension</h2>
        </header>
        <div class="panel extension-panel">
          <div class="extension-row">
            <span class="row-icon"><Puzzle size={13} /></span>
            <span class="text">
              <strong>{extensionState.title}</strong>
              {#if extensionState.detail}<small>{extensionState.detail}</small>{/if}
            </span>
            <div class="extension-actions">
              <button class="btn small" onclick={() => (showBrowserSetup = true)}>Browser Setup</button>
              {#if showChromeInstall}
                <button class="btn small primary" onclick={() => open(EXTENSION_URL)}>
                  <Download size={12} /> Install from Chrome Web Store
                </button>
              {/if}
              {#if showFirefoxInstall}
                <button class="btn small primary" onclick={() => open(FIREFOX_EXTENSION_URL)}>
                  <Download size={12} /> Install from Firefox Add-ons
                </button>
              {/if}
            </div>
          </div>
        </div>
      </section>
    </div>

    <div class="column">
      <section id="settings-appearance" class="group" hidden={hiddenSection("appearance")} aria-labelledby="appearance-heading">
        <header class="group-head">
          <h2 id="appearance-heading">Appearance</h2>
        </header>
        <div class="panel">
          <div class="theme-setting" hidden={!showing.theme}>
            <div class="setting-head">
              <span class="row-icon"><Moon size={13} /></span>
              <span class="text">
                <strong>Theme</strong>
                <small>Drag the handle to compare themes.</small>
              </span>
            </div>
            <ThemeComparison />
          </div>
          <div class="sidebar-setting" hidden={!showing.discordQuests}>
            <label class="row">
              <span class="row-icon"><Gift size={13} aria-hidden="true" /></span>
              <span class="text">
                <strong id="discord-quests-label">Show Discord Quests</strong>
                <small id="discord-quests-hint">Add a shortcut to Quest Home to the sidebar on this PC.</small>
              </span>
              <input
                type="checkbox"
                class="switch"
                aria-labelledby="discord-quests-label"
                aria-describedby="discord-quests-hint"
                checked={settings.showDiscordQuests}
                onchange={(event) => settings.setShowDiscordQuests(event.currentTarget.checked)}
              />
            </label>
          </div>
        </div>
      </section>

      <section id="settings-updates" class="group" hidden={hiddenSection("updates")} aria-labelledby="updates-heading">
        <header class="group-head">
          <h2 id="updates-heading">Updates</h2>
        </header>
        <LocalExtensionUpdate />
        <UpdateAction {version} />
      </section>

      <section id="settings-about" class="group" hidden={hiddenSection("about")} aria-labelledby="about-heading">
        <header class="group-head">
          <h2 id="about-heading">About</h2>
        </header>
        <div class="panel about-panel">
          <div class="about-main">
            <div class="about-row">
              <span class="brand-mark"><Logo size={26} /></span>
              <div class="text">
                <strong class="brand">MYLE</strong>
                <small>© 2026 ThomasThanos</small>
              </div>
            </div>
            <div class="links">
              <button class="btn small" disabled={whatsNew.loading} onclick={() => void whatsNew.showCurrent()}>
                {#if whatsNew.loading}<LoaderCircle size={12} class="spin" />{:else}<Sparkles size={12} />{/if} What's new
              </button>
              <button class="btn small" onclick={() => open(`${REPO_URL}/releases`)}>
                <ExternalLink size={12} /> Releases
              </button>
              <button class="btn small" onclick={() => open(REPO_URL)}>
                <ExternalLink size={12} /> GitHub
              </button>
            </div>
          </div>
          {#if publisher}
            {#if publisher.machine}
              <p class="publisher-note"><ShieldCheck size={13} /> Windows shows {publisher.name} as MYLE's publisher, in administrator prompts too.</p>
            {:else if publisher.trusted}
              <p class="publisher-note"><ShieldCheck size={13} /> Windows shows {publisher.name} as MYLE's publisher.</p>
              <div class="publisher-offer">
                <span class="text">
                  <strong>In administrator prompts too</strong>
                  <small>
                    Windows' administrator prompt only reads what every account on this PC trusts. Trusting
                    {publisher.name} for every account needs administrator rights once; uninstalling MYLE takes it back
                    the same way.
                  </small>
                </span>
                <button class="btn small" disabled={trusting} onclick={() => void trustMachine()}>
                  {#if trusting}<LoaderCircle size={12} class="spin" />{:else}<ShieldCheck size={12} />{/if}
                  {trusting ? "Waiting for Windows…" : "Trust for every account"}
                </button>
              </div>
            {:else}
              <div class="publisher-offer">
                <span class="text">
                  <strong>Show {publisher.name} as the publisher</strong>
                  <small>
                    MYLE is signed with {publisher.name}'s own certificate, so Windows calls its publisher unknown.
                    Trust it for your Windows account and Windows shows {publisher.name} instead. Windows asks you to
                    confirm; no administrator rights are needed, and uninstalling MYLE takes it back.
                  </small>
                </span>
                <button class="btn small" disabled={trusting} onclick={() => void trustPublisher()}>
                  {#if trusting}<LoaderCircle size={12} class="spin" />{:else}<ShieldCheck size={12} />{/if}
                  {trusting ? "Waiting for Windows…" : `Trust ${publisher.name}`}
                </button>
              </div>
            {/if}
          {/if}
        </div>
      </section>
    </div>
  </div>
</div>

{#if showBrowserSetup}<BrowserFilling local onclose={() => (showBrowserSetup = false)} />{/if}

<style>
  .frame {
    container: settings-page / inline-size;
    inline-size: 100%;
    max-inline-size: 1360px;
    margin-inline: auto;
  }

  /* --- Top Header with Integrated Search --- */
  .settings-header { display: flex; align-items: center; justify-content: space-between; gap: 14px 24px; margin-bottom: clamp(16px, 2cqw, 26px); }
  .header-titles { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .page-title { font-family: var(--font-handwritten); font-size: clamp(24px, 2.4cqw, 32px); font-weight: 700; font-synthesis: none; line-height: 1.25; letter-spacing: 0; background: linear-gradient(180deg, var(--text-1) 15%, var(--text-2) 100%); -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; filter: drop-shadow(0 2px 8px rgb(0 0 0 / 0.45)); margin: 0; }
  .page-subtitle { margin: 0; color: var(--text-3); font-size: 13px; line-height: 1.35; }

  /* Compact search bar */
  .search-bar { display: flex; align-items: center; gap: 8px; flex: 0 1 clamp(220px, 26cqw, 320px); min-width: 175px; height: 36px; padding: 0 8px 0 12px; border: 1px solid var(--glass-border); border-radius: 10px; background: var(--input-fill); color: var(--text-3); box-shadow: inset 0 1px 2px rgb(0 0 0 / 0.2); transition: border-color var(--dur-fast), background var(--dur-fast); }
  .search-bar:focus-within { border-color: rgb(var(--accent-rgb) / 0.6); background: var(--surface-fill); box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.14); color: rgb(var(--accent-soft-rgb)); }
  .search-bar input { flex: 1; min-width: 0; height: 100%; padding: 0; border: 0; outline: none; background: transparent; color: var(--text-1); font: inherit; font-size: 13px; }
  .search-bar input::placeholder { color: var(--text-3); }
  .search-bar input::-webkit-search-cancel-button { display: none; }
  .clear { display: grid; place-items: center; width: 18px; height: 18px; border-radius: 5px; color: var(--text-3); }
  .clear:hover { background: var(--hover); color: var(--text-1); }

  .content {
    --section-gap: clamp(14px, 1.5cqw, 20px);
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: start;
    gap: var(--section-gap) clamp(16px, 1.85cqw, 26px);
  }

  .column { display: grid; min-width: 0; gap: var(--section-gap); }
  .filtered .column { display: contents; }

  @container settings-page (min-width: 840px) {
    .content:not(.filtered) {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr);
    }

    .filtered { grid-template-columns: minmax(0, 700px); }
    .filtered.multiple-results { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }

  .group { min-width: 0; display: grid; gap: 7px; scroll-margin-top: 10px; }

  .content[hidden],
  .group[hidden],
  .theme-setting[hidden],
  .sidebar-setting[hidden] { display: none; }
  .group-head { padding-inline-start: 2px; }
  .group-head h2 { font-size: 12px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-3); margin: 0; }

  .stack { display: grid; gap: 8px; }

  /* --- Panels --- */
  .panel { display: grid; gap: 12px; padding: clamp(12px, 1.25cqw, 18px); border: 1px solid var(--glass-border); border-radius: var(--radius-md); background: var(--surface-fill); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.05), var(--surface-depth); }
  .panel.rows { gap: 0; padding: 4px; }
  .theme-setting { display: grid; gap: 11px; min-width: 0; }
  .theme-setting:not([hidden]) + .sidebar-setting { padding-top: 8px; border-top: 1px solid var(--glass-border); }
  .sidebar-setting .row { padding: 6px 0; }
  .setting-head { display: flex; align-items: center; gap: 9px; }

  .row { --row-radius: 8px; display: flex; align-items: center; gap: 10px; padding: 8px 10px; border-radius: 0; cursor: pointer; transition: background var(--dur-fast); }
  .row:first-child { border-top-left-radius: var(--row-radius); border-top-right-radius: var(--row-radius); }
  .row:last-child { border-bottom-left-radius: var(--row-radius); border-bottom-right-radius: var(--row-radius); }
  .row + .row { border-top: 1px solid rgb(255 255 255 / 0.04); }
  .row:hover { background: var(--hover); }
  .row:has(input:disabled) { cursor: default; }
  .row:has(input:disabled) .text { opacity: 0.7; }

  .row-icon { display: grid; place-items: center; width: 30px; height: 30px; flex: none; border: 1px solid rgb(var(--accent-rgb) / 0.2); border-radius: 8px; background: rgb(var(--accent-rgb) / 0.08); color: rgb(var(--accent-soft-rgb)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08); }

  .text { display: grid; gap: 1px; flex: 1; min-width: 0; }
  strong { font-size: 13px; font-weight: 600; }
  small { color: var(--text-3); font-size: 12px; line-height: 1.35; }

  /* --- Accordion Details --- */
  .more { border: 1px solid var(--glass-border); border-radius: var(--radius-sm); background: var(--surface-fill); overflow: hidden; }
  .more.open { border-color: rgb(var(--accent-rgb) / 0.28); }
  .more-summary { display: flex; width: 100%; text-align: left; align-items: center; justify-content: space-between; gap: 8px; padding: 8px 12px; cursor: pointer; user-select: none; color: var(--text-2); font-size: 12px; font-weight: 500; scale: none; translate: none; transition: background var(--dur-fast), color var(--dur-fast); }
  .more-summary:focus-visible { outline-offset: -2px; }
  .more.open > .more-summary { background: rgb(var(--accent-rgb) / 0.08); color: var(--text-1); }
  .more-summary:hover { background: rgb(var(--accent-rgb) / 0.12); color: var(--text-1); }
  .more-label { display: flex; align-items: center; gap: 7px; min-width: 0; }
  .more-label :global(svg) { flex: none; color: rgb(var(--accent-soft-rgb)); }
  .more-chevron { display: grid; place-items: center; color: var(--text-3); transition: transform 200ms cubic-bezier(0.16, 1, 0.3, 1); }
  .more.open .more-chevron { transform: rotate(180deg); color: rgb(var(--accent-soft-rgb)); }
  .more-body { padding: 6px; border-top: 1px solid var(--glass-border); background: rgb(0 0 0 / 0.15); }

  @media (prefers-reduced-motion: reduce) {
    .more-chevron { transition: none; }
  }

  .extension-row { display: flex; flex-wrap: wrap; align-items: center; gap: 9px; }
  .extension-row .text { flex-basis: 120px; }
  .extension-actions { display: flex; flex-wrap: wrap; gap: 6px; }
  .extension-actions .btn { min-height: 29px; max-width: 100%; padding: 4px 10px; white-space: normal; text-align: start; font-size: 12px; }

  /* --- About Compact Panel --- */
  .about-panel { gap: 8px; padding: 10px 12px; }
  .about-main { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 16px; min-height: 36px; }
  .about-row { display: flex; align-items: center; gap: 10px; }
  .brand { font-family: var(--font-brand); font-size: 14px; line-height: 1.25; color: var(--text-1); }
  .brand-mark { display: grid; place-items: center; flex: none; }
  .links { display: flex; flex-wrap: wrap; gap: 6px; }
  .links .btn { min-height: 29px; padding: 0 10px; font-size: 12px; }
  /* "Show ThomasT as the publisher" */
  .publisher-offer { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding-top: 8px; border-top: 1px solid var(--glass-border); }
  .publisher-offer .text { display: grid; gap: 3px; flex: 1 1 200px; min-width: 0; }
  .publisher-offer strong { color: var(--text-1); font-size: 12px; }
  .publisher-offer small { color: var(--text-3); font-size: 11px; line-height: 1.45; }
  .publisher-offer .btn { min-height: 29px; max-width: 100%; padding: 4px 10px; white-space: normal; text-align: start; font-size: 12px; }
  .publisher-note { display: inline-flex; align-items: center; gap: 6px; margin: 0; padding-top: 6px; color: var(--text-3); font-size: 11px; }

  /* --- Empty State --- */
  .empty { display: grid; justify-items: center; gap: 5px; padding: 30px 16px; border: 1px dashed rgb(255 255 255 / 0.12); border-radius: var(--radius-md); background: rgb(0 0 0 / 0.1); color: var(--text-3); text-align: center; }
  .empty strong { color: var(--text-1); font-size: 13px; overflow-wrap: anywhere; }
  .empty .btn { margin-top: 8px; height: 26px; font-size: 11px; }


  @container settings-page (max-width: 520px) {
    .settings-header { flex-direction: column; align-items: stretch; }
    .search-bar { flex-basis: auto; min-width: 0; }
  }
</style>
