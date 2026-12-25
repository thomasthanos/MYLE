<script lang="ts">
  import BrowserFilling from "../password-manager/BrowserFilling.svelte";
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import PanelBottomClose from "@lucide/svelte/icons/panel-bottom-close";
  import Power from "@lucide/svelte/icons/power";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import SearchX from "@lucide/svelte/icons/search-x";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Logo from "../../../lib/components/Logo.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { whatsNew } from "../../../lib/whats-new.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import AccountCard from "./AccountCard.svelte";
  import SettingRow from "./SettingRow.svelte";
  import SyncedData from "./SyncedData.svelte";
  import ThemeComparison from "./ThemeComparison.svelte";
  import Updates from "./Updates.svelte";
  import { passwordsApi, type BrowserSetup } from "../password-manager/api";
  import { errorMessage as message } from "../../../lib/errors";

  const REPO_URL = "https://github.com/thomasthanos/MYLE";

  /** How the browsers reach MYLE, for the extension's line; null until known. */
  let browser = $state<BrowserSetup | null>(null);
  let browserError = $state("");
  let showBrowserSetup = $state(false);
  let version = $state("");

  /** Starting with Windows (the Startup shortcut), and how the app opens then. */
  let startup = $state({ enabled: false, minimized: true, canChange: false });
  let startupBusy = $state(false);

  let legacyCleanupService = $state(false);
  let removingCleanupService = $state(false);

  /** Closing the window keeps the app running next to the clock. */
  let keepInTray = $state(false);

  /** "Show ThomasT as the publisher": only offered by a copy signed with that certificate. */
  let publisher = $state<{ name: string; machine: boolean } | null>(null);
  let trusting = $state(false);

  /** For every account on this PC, which the administrator prompt needs: Windows asks for administrator rights. */
  async function trustMachine() {
    if (!publisher || trusting) return;
    trusting = true;
    try {
      if (await invoke<boolean>("publisher_trust_machine")) {
        publisher = { ...publisher, machine: true };
        toast.success(`Windows now shows ${publisher.name} as MYLE's publisher in administrator prompts too.`);
      } else {
        toast.info("Windows approval was declined.");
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
  const withExtension = $derived(installedBrowsers.filter((b) => b.contact));

  /** The extension's state in a few words: what the user can do next. */
  const extensionState = $derived.by(() => {
    if (browserError) return { title: "Browser connection unknown", detail: browserError };
    if (!browser) return { title: "Checking browser…", detail: "" };
    if (!browser.enabled) return { title: "Browser filling is off", detail: "MYLE does not fill in on websites." };
    if (browser.registrationError) return { title: "The browsers cannot find MYLE", detail: browser.registrationError };
    const all = new Intl.ListFormat("en");
    if (withExtension.length) return { title: `Connected to ${all.format(withExtension.map((b) => b.name))}`, detail: "Logins, passkeys and 2FA codes are filled in on websites." };
    if (!installedBrowsers.length) return { title: "Not connected yet", detail: "Add MYLE's extension to your browser to fill in on websites." };
    return { title: "Not connected yet", detail: `Add MYLE's extension to ${all.format(installedBrowsers.map((b) => b.name))} to fill in on websites.` };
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
    startWindows: "startup start with windows sign in boot launch autostart",
    startMinimized: "startup minimized minimised tray hidden background launch",
    tray: "tray close quit background notification area clock shortcut ctrl shift l browser filling",
    oldService: "cleanup silent administrator service remove",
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
    startWindows: shows("startWindows", "Start with Windows"),
    startMinimized: shows("startMinimized", "Start minimized"),
    tray: shows("tray", "Stay beside the clock when closed"),
    oldService: legacyCleanupService && shows("oldService", "Old cleanup service"),
    updates: shows("updates", "Updates"),
    extension: shows("extension", "Browser extension"),
    about: shows("about", "About MYLE"),
  });

  const sectionShown = $derived<Record<SectionId, boolean>>({
    account: showing.account,
    appearance: showing.theme,
    extension: showing.extension,
    startup: showing.startWindows || (showing.startMinimized && startup.enabled) || showing.tray,
    cleanup: showing.oldService,
    updates: showing.updates,
    about: showing.about,
  });

  const nothingFound = $derived(terms.length > 0 && !Object.values(sectionShown).some(Boolean));

  function open(url: string) {
    void openUrl(url).catch((error) => toast.error(`Could not open link: ${message(error)}`));
  }
</script>

<PageHeader title="Settings" subtitle="Your account, how MYLE looks and starts, and its updates.">
  <span class="search"><SearchField main label="Search settings" bind:value={query} /></span>
</PageHeader>

{#if nothingFound}
  <EmptyState icon={SearchX} title="No setting matches “{query}”">
    Try “theme”, “startup”, “tray”, “account” or “update”.
    {#snippet actions()}<button class="btn" onclick={() => (query = "")}>Show all settings</button>{/snippet}
  </EmptyState>
{/if}

<div class="content" class:filtered={terms.length > 0} hidden={nothingFound}>
  <div class="column">
    <section hidden={!sectionShown.account} aria-labelledby="account-heading">
      <h2 class="section-title" id="account-heading">Account</h2>
      <AccountCard />
      <div class="synced"><Disclosure title="What your account keeps, and what stays on this PC"><SyncedData /></Disclosure></div>
    </section>

    <section hidden={!sectionShown.startup} aria-labelledby="startup-heading">
      <h2 class="section-title" id="startup-heading">Starting and closing</h2>
      <div class="surface rows">
        {#if showing.startWindows}
          <SettingRow icon={Power} title="Start with Windows" detail={startup.canChange ? "Opens MYLE when you sign in to Windows." : "Only in the installed MYLE."} checked={startup.enabled} disabled={!startup.canChange || startupBusy} onchange={(on) => void setStartup("enabled", on)} />
        {/if}
        {#if showing.startMinimized && startup.enabled}
          <SettingRow icon={Minimize2} title="Start minimized" detail="Waits beside the clock instead of opening on the screen." checked={startup.minimized} disabled={startupBusy} onchange={(on) => void setStartup("minimized", on)} />
        {/if}
        {#if showing.tray}
          <SettingRow icon={PanelBottomClose} title="Stay beside the clock when closed" detail={keepInTray ? "Closing the window hides it. Ctrl+Shift+L still fills in your logins." : "Closing the window closes MYLE."} checked={keepInTray} onchange={(on) => void setKeepInTray(on)} />
        {/if}
      </div>
    </section>

    <section hidden={!sectionShown.extension} aria-labelledby="extension-heading">
      <h2 class="section-title" id="extension-heading">Browser extension</h2>
      <div class="surface rows">
        <SettingRow icon={Puzzle} title={extensionState.title} detail={extensionState.detail} busy={!browser && !browserError}>
          <button class="btn small" onclick={() => (showBrowserSetup = true)}>Set up</button>
        </SettingRow>
      </div>
    </section>

    <section hidden={!sectionShown.cleanup} aria-labelledby="cleanup-heading">
      <h2 class="section-title" id="cleanup-heading">Left from before</h2>
      <div class="surface rows">
        <SettingRow icon={ShieldCheck} title="Old cleanup service" detail="MYLE does not use it any more. Windows asks for your approval to remove it." busy={removingCleanupService}>
          <button type="button" class="btn small" disabled={removingCleanupService} onclick={removeCleanupService}>{removingCleanupService ? "Removing…" : "Remove"}</button>
        </SettingRow>
      </div>
    </section>
  </div>

  <div class="column">
    <section hidden={!sectionShown.appearance} aria-labelledby="appearance-heading">
      <h2 class="section-title" id="appearance-heading">Appearance <small>drag the line to compare the two</small></h2>
      <div class="surface theme"><ThemeComparison /></div>
    </section>

    <section hidden={!sectionShown.updates} aria-labelledby="updates-heading">
      <h2 class="section-title" id="updates-heading">Updates</h2>
      <Updates />
    </section>

    <section hidden={!sectionShown.about} aria-labelledby="about-heading">
      <h2 class="section-title" id="about-heading">About</h2>
      <div class="surface rows">
        <div class="about">
          <Logo size={34} />
          <span class="brand"><strong>MYLE {version}</strong><small>© 2026 ThomasThanos</small></span>
          <button class="btn small" onclick={() => whatsNew.showCurrent(version)}><Sparkles size={13} /> What's new</button>
          <button class="btn small" onclick={() => open(`${REPO_URL}/releases`)}><ExternalLink size={13} /> Releases</button>
          <button class="btn small" onclick={() => open(REPO_URL)}><ExternalLink size={13} /> GitHub</button>
        </div>
        {#if publisher}
          <SettingRow icon={ShieldCheck} busy={trusting} title={publisher.machine ? `Windows knows ${publisher.name}` : `Let Windows know ${publisher.name}`}
            detail={publisher.machine ? "It names MYLE's publisher in administrator prompts too." : "It then names MYLE's publisher in administrator prompts, for every account on this PC. This stays if you uninstall MYLE."}>
            {#if !publisher.machine}<button class="btn small" disabled={trusting} onclick={() => void trustMachine()}>{trusting ? "Waiting for Windows…" : "Approve"}</button>{/if}
          </SettingRow>
        {/if}
      </div>
    </section>
  </div>
</div>

{#if showBrowserSetup}<BrowserFilling onclose={() => (showBrowserSetup = false)} />{/if}

<style>
  .search { display: flex; width: clamp(220px, 26vw, 340px); }

  .content { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(420px, 100%), 1fr)); align-items: start; gap: 22px 20px; }

  .column { display: grid; min-width: 0; gap: 22px; }

  /* Only what was found, one after the other. */
  .filtered .column { display: contents; }

  [hidden] { display: none; }

  section { min-width: 0; }

  .rows { padding: 4px; }

  .theme { display: grid; gap: 12px; padding: 14px; }

  .synced { margin-top: 6px; }

  .about { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 10px 12px; }

  .about:not(:last-child) { border-bottom: 1px solid var(--line); }

  .brand { display: grid; flex: 1 1 130px; margin-left: 6px; }

  .brand strong { font-size: var(--fs-lg); }

  .brand small { color: var(--text-3); font-size: var(--fs-sm); }
</style>
