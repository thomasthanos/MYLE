<script lang="ts">
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import SearchX from "@lucide/svelte/icons/search-x";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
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

<PageHeader title="Install & Update Apps" subtitle="Install, update and keep track of your apps in one place.">
  {#if appsState.checking && !waitingForApps}
    <span class="page-status" role="status"><LoaderCircle size={13} class="spin" /> Checking what is installed…</span>
  {:else if !waitingForApps}
    <span class="page-status">{appsState.shownCount} {appsState.shownCount === 1 ? "app" : "apps"}</span>
  {/if}
</PageHeader>

<Toolbar {waitingForApps} />

{#if appsState.wingetError && !waitingForApps}
  <div class="message">
    <Banner tone="bad">
      {appsState.wingetError}
      {#snippet actions()}<button class="btn small" disabled={appsState.checking} onclick={() => appsState.checkInstalled()}>Try again</button>{/snippet}
    </Banner>
  </div>
{/if}

{#if appsState.visiblePinned.length}
  <section>
    <h2 class="section-title">Pinned from the catalog <span class="count">{appsState.visiblePinned.length}</span></h2>
    {@render apps(appsState.visiblePinned)}
  </section>
{/if}

{#each appsState.groups as group (group.title ?? "all")}
  <section class="lazy">
    {#if group.title}
      <h2 class="section-title">{group.title} <span class="count">{group.apps.length}</span></h2>
    {/if}
    {@render apps(group.apps)}
  </section>
{/each}

{#if appsState.showCatalog}
  <section>
    <h2 class="section-title">More from the winget catalog</h2>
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
  {#if updatesFilter && appsState.checkedOnce && !appsState.query.trim() && !appsState.activePack}
    <EmptyState icon={CircleCheck} title="Everything is up to date" />
  {:else}
    <EmptyState icon={SearchX} title="No apps match these filters">
      {#snippet actions()}<button class="btn" onclick={() => { appsState.setQuery(""); appsState.applyPack(null); appsState.setFilter("all"); }}>Show all apps</button>{/snippet}
    </EmptyState>
  {/if}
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

  .apps {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 232px), 1fr));
    gap: 10px;
  }

  .message { margin-bottom: 18px; }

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
    font-size: var(--fs-lg);
    color: var(--text-1);
  }

  .scan-icon {
    display: grid;
    place-items: center;
    flex: 0 0 38px;
    height: 38px;
    border: 1px solid rgb(var(--accent-rgb) / 0.25);
    border-radius: var(--radius-sm);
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
    border-radius: var(--radius-sm);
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

  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-3);
    font-size: var(--fs-md);
  }
</style>
