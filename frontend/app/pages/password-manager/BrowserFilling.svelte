<script lang="ts">
  /* Filling in on websites: on or off, how each browser on this PC stands with MYLE's extension, and the websites it never offers to save on. */
  import { onMount } from "svelte";
  import Copy from "@lucide/svelte/icons/copy";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Globe from "@lucide/svelte/icons/globe";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import Wrench from "@lucide/svelte/icons/wrench";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { EXTENSION_URL, FIREFOX_EXTENSION_URL } from "../../../lib/extension";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type BrowserSetup, type InstalledBrowser } from "./api";
  import { passwords as p } from "./state.svelte";
  import { ago } from "../../../lib/format";

  let { onclose }: { onclose: () => void } = $props();

  let setup = $state<BrowserSetup | null>(null);
  let saving = $state(false);
  let loadError = $state<string | null>(null);
  /** The websites the extension never offers to save on; null while the vault is locked. */
  let never = $state<string[] | null>(null);

  async function load() {
    try {
      setup = await api.browserGet();
      loadError = null;
    } catch (error) {
      loadError = errorMessage(error);
    }
  }
  // Read again whenever the vault opens or changes (another "Never here" in a browser).
  $effect(() => {
    void [p.status, p.entries];
    void api.never().then((sites) => (never = sites), () => (never = null));
  });

  onMount(() => {
    void load();
    let stop: (() => void) | undefined;
    // Closed before the listener was in place: it is removed as soon as it is.
    let closed = false;
    void api.onBrowserContact(() => void load()).then((unlisten) => (closed ? unlisten() : (stop = unlisten)));
    return () => {
      closed = true;
      stop?.();
    };
  });

  const icons: Record<string, string> = {
    Chrome: "Google-Chrome", Edge: "Microsoft-Edge", Brave: "Brave", Vivaldi: "Vivaldi", Opera: "Opera", Firefox: "Firefox", Zen: "Zen-Browser", LibreWolf: "LibreWolf",
  };
  /** Where each browser keeps its extensions. */
  const pages: Record<string, string> = {
    Edge: "edge://extensions", Brave: "brave://extensions", Vivaldi: "vivaldi://extensions", Opera: "opera://extensions",
  };
  const pageOf = (browser: InstalledBrowser) => (browser.family === "firefox" ? "about:debugging#/runtime/this-firefox" : pages[browser.name] ?? "chrome://extensions");
  const storeOf = (browser: InstalledBrowser) => (browser.family === "firefox" ? FIREFOX_EXTENSION_URL : EXTENSION_URL);

  const browsers = $derived(setup?.installedBrowsers ?? []);
  const older = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true }) < 0;

  /** How a browser stands, in a few words. */
  function stateOf(browser: InstalledBrowser): { text: string; tone: "ok" | "warn" | "off"; install?: boolean } {
    const { contact } = browser;
    if (contact) {
      const version = contact.version ? `Extension ${contact.version}` : "Connected";
      const outdated = !!contact.version && !!setup?.bundledVersion && older(contact.version, setup.bundledVersion);
      if (outdated && contact.copy !== "store") {
        return { tone: "warn", text: `${version}, from MYLE's folder. Press Reload on it once in ${pageOf(browser)}: from then on it updates itself.` };
      }
      return { tone: "ok", text: `${version} · asked ${ago(contact.at)}${outdated ? ". Its store brings the newer one by itself." : ""}` };
    }
    if (browser.extensionInstalled) return { tone: "off", text: "The extension is there. It connects the next time you use the browser." };
    return { tone: "off", text: "Without the extension", install: true };
  }

  /** What stands between MYLE and all the browsers. */
  const problem = $derived.by(() => {
    if (!setup?.enabled) return null;
    if (setup.elevated) return { title: "MYLE runs as administrator", text: "Browsers cannot reach it like this. Close MYLE and start it normally.", repair: false };
    if (setup.registrationError) return { title: "The browsers cannot find MYLE", text: setup.registrationError, repair: true };
    if (setup.serverListening === false) return { title: "MYLE does not hear the browsers", text: setup.serverError ?? "", repair: true };
    return null;
  });
  /** A start MYLE turned away after the last good one. */
  const refusal = $derived(setup?.lastRefusal && setup.lastRefusal.at > (setup.lastContact?.at ?? 0) ? setup.lastRefusal : null);

  async function toggle(input: HTMLInputElement) {
    const on = input.checked;
    saving = true;
    try {
      await api.browserSet(on);
      await load();
    } catch (error) {
      input.checked = !on;
      toast.error(errorMessage(error));
    } finally {
      saving = false;
    }
  }

  /** Writes the browsers' registration again (no setting changes). */
  async function repair() {
    saving = true;
    try {
      await api.browserRepair();
      await load();
      if (!problem) toast.success("The browsers know where MYLE is again.");
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      saving = false;
    }
  }

  /** The extension's page in the browser's own store, in that browser. */
  async function install(browser: InstalledBrowser) {
    try {
      await api.browserOpenStore(browser.name, storeOf(browser));
    } catch (error) {
      toast.error({ title: `Could not open the store in ${browser.name}`, detail: errorMessage(error) });
    }
  }

  async function openFolder() {
    try {
      await api.openExtensionDir();
      await load();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  async function askAgain(site: string) {
    try {
      await api.neverRemove(site);
      never = (never ?? []).filter((had) => had !== site);
      void p.syncNow();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast.success(`Copied ${text}`);
    } catch {
      toast.error("Could not copy. Select the text and copy it instead.");
    }
  }
</script>

<Dialog title="Browser filling" icon={Globe} width={620} {onclose}>
  <label class="power">
    <span class="text"><strong>Fill in logins in your browsers</strong><small>MYLE's extension fills logins, passkeys and 2FA codes on websites, and offers to save new ones. Everything stays between the browser and MYLE on this PC.</small></span>
    <input type="checkbox" class="switch" role="switch" checked={setup?.enabled ?? false} disabled={!setup || saving} onchange={(event) => toggle(event.currentTarget)} />
  </label>

  {#if loadError}
    <Banner tone="bad" title="The browsers could not be checked">{loadError}{#snippet actions()}<button type="button" class="btn small" onclick={load}>Try again</button>{/snippet}</Banner>
  {:else if problem}
    <Banner tone="bad" title={problem.title}>
      {problem.text}
      {#snippet actions()}{#if problem.repair}<button type="button" class="btn small" disabled={saving} onclick={repair}><Wrench size={13} /> Repair</button>{/if}{/snippet}
    </Banner>
  {/if}
  {#if setup?.enabled && refusal}
    <Banner tone="info" title="{refusal.program} was turned away {ago(refusal.at)}">{refusal.reason}. MYLE works with Chrome, Edge, Brave, Vivaldi, Opera, Arc, Thorium, Firefox, Zen, LibreWolf, Waterfox and Floorp.</Banner>
  {/if}

  {#if setup?.enabled}
    {#if browsers.length}
      <ul class="browsers" aria-label="Browsers on this PC">
        {#each browsers as browser (browser.name)}
          {@const state = stateOf(browser)}
          <li>
            <span class="tile" aria-hidden="true">{#if icons[browser.name]}<img src="/icons/installapps/{icons[browser.name]}.svg" alt="" draggable="false" />{:else}<Globe size={18} />{/if}</span>
            <span class="text"><strong>{browser.name}</strong><small>{state.text}</small></span>
            {#if state.install}
              <button type="button" class="btn small" onclick={() => install(browser)}><Puzzle size={13} /> Get the extension</button>
            {:else}
              <span class="state {state.tone}"><i aria-hidden="true"></i>{state.tone === "ok" ? "Connected" : state.tone === "warn" ? "Reload it" : "Waiting"}</span>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p>No browser that MYLE works with was found on this PC. It works with Chrome, Edge, Firefox and the browsers built on them.</p>
    {/if}

    <Disclosure title="Websites it never offers to save on" note={never === null ? "" : never.length ? String(never.length) : "None"}>
      {#if never?.length}
        <ul class="never">
          {#each never as site (site)}
            <li>{site}<button type="button" class="icon-btn" title="Offer on {site} again" aria-label="Offer on {site} again" onclick={() => askAgain(site)}><X size={14} /></button></li>
          {/each}
        </ul>
      {:else}
        <p class="quiet">{never === null ? "Unlock your vault to see them." : "“Never here”, on the card that offers to save a login, adds the website."}</p>
      {/if}
    </Disclosure>

    <Disclosure title="Load the extension from MYLE's folder">
      <div class="folder">
        <p class="quiet">For a browser without its store. MYLE keeps the folder up to date, and the extension follows by itself.</p>
        <div class="path">
          <code title={setup.extensionDir ?? undefined}>{setup.extensionDir ?? "The extension's folder was not found."}</code>
          {#if setup.extensionDir}
            <button type="button" class="icon-btn" title="Copy the folder's path" aria-label="Copy the folder's path" onclick={() => copy(setup!.extensionDir!)}><Copy size={14} /></button>
            <button type="button" class="icon-btn" title="Open the folder" aria-label="Open the folder" onclick={openFolder}><FolderOpen size={15} /></button>
          {/if}
        </div>
        <ol>
          <li>Open the browser's own page for extensions:
            <span class="pages">
              {#each [...new Set(browsers.map(pageOf))] as page (page)}<button type="button" class="chip" title="Copy the address" onclick={() => copy(page)}><Copy size={12} /> {page}</button>{/each}
            </span>
          </li>
          <li>Chrome, Edge and the like: turn on <b>Developer mode</b>, press <b>Load unpacked</b> and paste the folder's path in the window's address bar.</li>
          <li>Firefox and the like: press <b>Load Temporary Add-on…</b> and choose <code>firefox\manifest.json</code> in the folder. Firefox forgets it when it closes.</li>
        </ol>
      </div>
    </Disclosure>
  {/if}
</Dialog>

<style>
  p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { font-size: var(--fs-md); }

  .text small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; text-wrap: pretty; }

  .power { display: flex; align-items: center; gap: 16px; padding: 2px 2px 4px; cursor: pointer; }

  .browsers { display: grid; margin: 0; padding: 4px; border: 1px solid var(--line); border-radius: var(--radius-md); list-style: none; }

  .browsers li { display: flex; align-items: center; gap: 12px; min-width: 0; padding: 8px 10px 8px 8px; }

  .browsers li + li { border-top: 1px solid var(--line); }

  .tile { display: grid; place-items: center; flex: none; width: 36px; height: 36px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .tile img { width: 22px; height: 22px; object-fit: contain; }

  .state { display: inline-flex; flex: none; align-items: center; gap: 7px; color: var(--text-3); font-size: var(--fs-sm); }

  .state i { width: 7px; height: 7px; border-radius: 50%; background: var(--idle); }

  .state.ok i { background: var(--ok); }

  .state.warn { color: var(--warn); }

  .state.warn i { background: var(--warn); }

  .quiet { padding: 0 8px 4px 29px; color: var(--text-3); font-size: var(--fs-sm); }

  .never { display: flex; flex-wrap: wrap; gap: 6px; max-height: 168px; margin: 0; padding: 2px 8px 6px 29px; overflow-y: auto; list-style: none; }

  .never li { display: flex; align-items: center; gap: 2px; height: 30px; padding-left: 12px; border-radius: 999px; background: var(--chip-fill); box-shadow: var(--btn-sheen); font-size: var(--fs-sm); }

  .never .icon-btn { width: 26px; height: 26px; margin-right: 2px; border-radius: 50%; }

  .folder { display: grid; gap: 10px; }

  .path { display: flex; align-items: center; gap: 2px; margin-left: 29px; padding: 3px 4px 3px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  .path code { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  ol { display: grid; gap: 8px; margin: 0; padding: 0 8px 0 46px; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.55; }

  ol code { font-size: var(--fs-xs); }

  .pages { display: flex; flex-wrap: wrap; gap: 6px; padding-top: 5px; }

  .pages .chip { height: 26px; padding: 0 10px; font: var(--fs-xs) var(--font-mono); }
</style>
