<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import { schedulePreload } from "../../preload";
  import { nav } from "../../../lib/nav.svelte";
  import { warmBundledIcons } from "../../../lib/bundled-icons";
  import AppCard from "./AppCard.svelte";
  import SelectionBar from "./SelectionBar.svelte";
  import Toolbar from "./Toolbar.svelte";
  import { appsState, type AppEntry } from "./state.svelte";
  import { iconSources } from "./icons";

  const desktop = isTauri();
  let preparing = $state(desktop && !appsState.checkedOnce && !appsState.wingetError);
  onMount(() => {
    const cancel = desktop ? schedulePreload(async (signal) => {
      try {
        await appsState.init(signal);
      } finally {
        preparing = false;
      }
    }) : undefined;
    return () => {
      cancel?.();
      appsState.forgetRecent();
    };
  });

  const nothingShown = $derived(appsState.shownCount === 0 && !appsState.showCatalog);
  const waitingForApps = $derived(nothingShown && (appsState.checking || preparing));
  const updatesFilter = $derived(appsState.filter === "updates");
  $effect(() => {
    if (nav.scrollOf("install-apps") > 160) return;
    const first = [...appsState.visiblePinned, ...appsState.groups.slice(0, 2).flatMap(group => group.apps.slice(0, 12))];
    warmBundledIcons(first.slice(0, 12).map(app => iconSources(app)[0]));
  });
</script>

{#snippet apps(list: AppEntry[])}
  <div class="apps">
    {#each list as app (app.id)}
      <AppCard {app} />
    {/each}
  </div>
{/snippet}

<PageHeader title="Install & Update Apps" subtitle="Install, update and keep track of your apps in one place." />

<Toolbar {waitingForApps} />

{#if appsState.wingetError && !waitingForApps}
  <div class="banner surface" role="alert">
    <CircleAlert size={18} />
    <span>{appsState.wingetError}</span>
  </div>
{/if}

{#if appsState.visiblePinned.length}
  <section>
    <h2>Pinned from catalog <span class="n">{appsState.visiblePinned.length}</span></h2>
    {@render apps(appsState.visiblePinned)}
  </section>
{/if}

{#each appsState.groups as group (group.title ?? "all")}
  <section class="lazy">
    {#if group.title}
      <h2>{group.title} <span class="n">{group.apps.length}</span></h2>
    {/if}
    {@render apps(group.apps)}
  </section>
{/each}

{#if appsState.showCatalog}
  <section>
    <h2>More from catalog</h2>
    {#if appsState.catalogLoading}
      <p class="hint"><LoaderCircle size={15} class="spin" /> Searching winget…</p>
    {:else if appsState.catalogResults.length}
      {@render apps(appsState.catalogResults)}
    {:else}
      <p class="hint">No matches in the winget catalog either.</p>
    {/if}
  </section>
{/if}

{#if waitingForApps}
  <div class="scan-state">
    <div class="scan-message surface" role="status">
      <span class="scan-icon" aria-hidden="true"><LoaderCircle size={21} class="spin" /></span>
      <strong>{updatesFilter ? "Checking for updates…" : "Checking installed apps…"}</strong>
    </div>
    <div class="scan-preview" aria-hidden="true">
      {#each [1, 2, 3] as card (card)}
        <div class="scan-card surface">
          <span class="scan-placeholder-icon"></span>
          <span class="scan-placeholder-lines"></span>
        </div>
      {/each}
    </div>
  </div>
{:else if nothingShown && !appsState.wingetError}
  <p class="empty">
    {updatesFilter && appsState.checkedOnce && !appsState.query.trim() && !appsState.activePack
      ? "Everything is up to date."
      : "No apps match these filters."}
  </p>
{/if}

<SelectionBar />

<style>
  section {
    margin-bottom: 26px;
  }

  /* Off-screen categories skip layout and paint until scrolled near. */
  section.lazy {
    content-visibility: auto;
    contain-intrinsic-size: auto 320px;
  }

  h2 {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 12px;
    color: var(--text-2);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .n {
    color: var(--text-3);
    font-weight: 500;
  }

  .apps {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 232px), 1fr));
    gap: 10px;
  }

  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 20px;
    padding: 12px 14px;
    border-color: rgb(var(--bad-rgb, 229 72 77) / 0.35);
    color: var(--bad, #ffb4b0);
    font-size: 13px;
  }

  .scan-state {
    display: grid;
    gap: 10px;
    inline-size: min(100%, 680px);
    margin: 24px auto;
  }

  .scan-message {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px;
    font-size: 15px;
    color: var(--text-1);
  }

  .scan-icon {
    display: grid;
    place-items: center;
    flex: 0 0 38px;
    height: 38px;
    border: 1px solid rgb(var(--accent-rgb) / 0.25);
    border-radius: 10px;
    background: rgb(var(--accent-rgb) / 0.12);
    color: rgb(var(--accent-soft-rgb));
  }

  .scan-preview {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 135px), 1fr));
    gap: 10px;
    opacity: 0.7;
  }

  .scan-card {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px;
  }

  .scan-placeholder-icon {
    flex: 0 0 32px;
    height: 32px;
    border-radius: 8px;
    background: var(--press);
  }

  .scan-placeholder-lines {
    flex: 1;
    display: grid;
    gap: 6px;
  }

  .scan-placeholder-lines::before,
  .scan-placeholder-lines::after {
    content: "";
    height: 5px;
    border-radius: 999px;
    background: var(--press);
  }

  .scan-placeholder-lines::before { width: 76%; }
  .scan-placeholder-lines::after { width: 48%; }

  .hint,
  .empty {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-3);
    font-size: 13px;
  }

  .empty {
    justify-content: center;
    padding: 48px 0;
  }
</style>
