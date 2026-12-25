<script lang="ts">
  /* Everything that is set for the whole app, on one screen: MYLE itself and the account at the left, how it looks, starts, closes and reaches the browsers beside them. */
  import { onMount, tick } from "svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import AccountCard from "./AccountCard.svelte";
  import BrowserCard from "./BrowserCard.svelte";
  import MyleCard from "./MyleCard.svelte";
  import { CARDS, search } from "./search.svelte";
  import { settingsState } from "./state.svelte";
  import ThemeCard from "./ThemeCard.svelte";
  import WindowsCard from "./WindowsCard.svelte";

  let board = $state<HTMLElement>();
  const nothing = $derived(Object.values(CARDS).every((words) => search.away(words)));

  onMount(() => {
    void settingsState.load();
    return () => (search.query = "");
  });

  // In a small window what was found may be further down.
  $effect(() => {
    if (!search.terms.length) return;
    void tick().then(() => board?.querySelector(":scope > :not(.away)")?.scrollIntoView({ block: "nearest" }));
  });
</script>

<div class="settings">
  <PageHeader title="Settings" subtitle="Your account, how MYLE looks and starts, and its updates.">
    {#if nothing}<span class="page-status" role="status">Nothing here matches “{search.query.trim()}”</span>{/if}
    <span class="search"><SearchField main label="Search settings" bind:value={search.query} /></span>
  </PageHeader>

  <div class="room">
    <div class="board" bind:this={board}>
      <MyleCard away={search.away(CARDS.myle)} />
      <AccountCard />
      <ThemeCard />
      <WindowsCard />
      <BrowserCard />
    </div>
  </div>
</div>

<style>
  /* As high as the window, while the picture of the app keeps a window's shape. */
  .settings { display: flex; flex-direction: column; min-height: min(100cqh, calc(42cqw + 370px)); }

  @media (max-height: 800px) { .settings > :global(.page-header) { margin-bottom: 12px; } }

  .search { display: flex; width: clamp(220px, 26vw, 320px); }

  .room { display: grid; flex: 1 0 auto; container: room / inline-size; }

  /* One under the other, until there is room beside. */
  .board { display: grid; align-self: start; gap: 12px; min-width: 0; grid-template-areas: "myle" "account" "theme" "windows" "browser"; }

  @container room (min-width: 620px) {
    .board { grid-template: "myle theme" auto "account windows" auto "account browser" 1fr / minmax(0, 1fr) minmax(0, 1fr); }
  }

  /* Both sides end on the same line: the picture of the app takes what height is left. */
  @container room (min-width: 900px) {
    .board { align-self: stretch; grid-template: "myle theme theme" auto "account theme theme" 1fr "account windows browser" auto / minmax(320px, 0.92fr) minmax(0, 1.2fr) minmax(0, 1fr); }
  }

  @container room (min-width: 1900px) {
    .board { align-self: start; grid-template: "myle theme windows" auto "account theme browser" 1fr / minmax(0, 1fr) minmax(0, 2.2fr) minmax(0, 1fr); }
  }
</style>
