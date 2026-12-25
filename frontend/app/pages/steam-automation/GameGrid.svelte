<script lang="ts" generics="T extends { appid: number }, S extends string">
  // A list of games with the search and sort above it, and what to say while there are none.
  import type { Snippet } from "svelte";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Select from "../../../lib/components/Select.svelte";

  interface Props {
    games: T[];
    query: string;
    sort: S;
    sorts: readonly { value: S; label: string }[];
    placeholder: string;
    /** What it says when there are none, and what to do about it. */
    empty: string;
    hint?: string;
    loading?: boolean;
    error?: string | null;
    onretry?: () => void;
    chips?: Snippet;
    controls?: Snippet;
    note?: Snippet;
    tile: Snippet<[T]>;
  }

  let { games, query = $bindable(), sort = $bindable(), sorts, placeholder, empty, hint, loading = false, error = null, onretry, chips, controls, note, tile }: Props = $props();

  const SKELETONS = Array.from({ length: 14 }, (_, index) => index);
</script>

<div class="row">
  {@render chips?.()}
  <span class="grow"></span>
  <span class="search"><SearchField main label={placeholder} bind:value={query} /></span>
  <Select bind:value={sort} options={sorts} ariaLabel="Sort by" align="end" />
  {@render controls?.()}
</div>
{@render note?.()}

{#if games.length > 0}
  <div class="grid">
    {#each games as game (game.appid)}{@render tile(game)}{/each}
  </div>
{:else if loading}
  <div class="grid" role="status" aria-label="Loading your games">
    {#each SKELETONS as index (index)}<div class="ghost shimmer"></div>{/each}
  </div>
{:else if error}
  <Banner tone={error === "Sign in to Steam first." ? "info" : "bad"}>
    {error === "Sign in to Steam first." ? "Sign in to Steam to load your games." : error}
    {#snippet actions()}
      {#if onretry}<button class="btn small" type="button" onclick={onretry}>{error === "Sign in to Steam first." ? "Sign in to Steam" : "Try again"}</button>{/if}
    {/snippet}
  </Banner>
{:else}
  <EmptyState icon={Gamepad2} title={empty}>{hint}</EmptyState>
{/if}

<style>
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .grow { flex: 1 1 0; }

  .search { display: flex; flex: 0 1 280px; min-width: 180px; }

  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 12px; }

  .ghost { aspect-ratio: 2 / 3; border-radius: var(--radius-md); }
</style>
