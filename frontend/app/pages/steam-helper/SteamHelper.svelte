<script lang="ts">
  // What is free on Steam now, this week's picks and the deals, all on one page. The backend does the asking; see backend/src/steam_helper/.
  import { onMount, untrack } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import User from "@lucide/svelte/icons/user";
  import Users from "@lucide/svelte/icons/users";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import { now as clock } from "../../../lib/clock";
  import type { Game } from "./api";
  import GameCard from "./GameCard.svelte";
  import OfferCard from "./OfferCard.svelte";
  import { isLive } from "./model";
  import { steamHelperState as helper, type SectionState, type SeeAllSection } from "./state.svelte";
  import { ago } from "../../../lib/format";

  const CARD_MIN = 165;
  const CARD_GAP = 10;
  const FILTERS = [
    { id: "onlineCoop", label: "Online co-op", icon: Users, tip: "Games to play with friends over the internet" },
    { id: "singlePlayer", label: "Single-player too", icon: User, tip: "Co-op games you can also play alone" },
    { id: "storyOnly", label: "With a story", icon: BookOpen, tip: "Only games with a story or a campaign" },
  ] as const;
  const TITLES: Record<SeeAllSection, string> = { picks: "This week's picks", deals: "Deals", freeToPlay: "Free to play" };

  let width = $state(1000);
  let sentinelVisible = $state(false);

  const now = $derived(clock() / 1000);
  const columns = $derived(Math.max(1, Math.floor((width + CARD_GAP) / (CARD_MIN + CARD_GAP))));
  const offers = $derived(helper.free.items.filter((offer) => isLive(offer.endsAt, now)));
  const anyToKeep = $derived(offers.some((offer) => offer.kind === "freeToKeep"));
  const sections = $derived([helper.free, helper.picks, helper.deals, helper.freeToPlay]);
  const refreshing = $derived(sections.some((section) => section.loading));
  const updated = $derived.by(() => {
    const times = sections.map((section) => section.updatedAt).filter((time): time is number => time !== null);
    return times.length ? `Updated ${ago(Math.min(...times))}` : "";
  });
  const allGames = $derived(helper.seeAll === "picks" ? helper.picks.items : helper.moreGames);
  const allLoading = $derived(helper.seeAll === "picks" ? helper.picks.loading : helper.moreLoading);

  onMount(() => {
    helper.load();
  });

  $effect(() => {
    if (sentinelVisible && helper.seeAll && helper.seeAll !== "picks" && !helper.moreLoading && !helper.moreDone && !helper.moreError) {
      untrack(() => void helper.loadMore());
    }
  });

  function watchEnd(node: HTMLElement) {
    const observer = new IntersectionObserver(([entry]) => (sentinelVisible = entry.isIntersecting), { rootMargin: "400px" });
    observer.observe(node);
    return {
      destroy() {
        observer.disconnect();
        sentinelVisible = false;
      },
    };
  }
</script>

{#snippet skeletons()}
  <div class="grid">
    {#each { length: columns } as _}<div class="skeleton shimmer"></div>{/each}
  </div>
{/snippet}

{#snippet failed(message: string)}
  <Banner tone="bad" title="This part could not be loaded">
    {message}
    {#snippet actions()}<button class="btn small" type="button" onclick={() => helper.load(true)}>Try again</button>{/snippet}
  </Banner>
{/snippet}

{#snippet stale()}
  <p class="note">Steam did not answer, so this is the last saved list.</p>
{/snippet}

{#snippet nothing(text: string)}
  <p class="nothing surface">{text}</p>
{/snippet}

{#snippet gameSection(section: SectionState<Game>, id: SeeAllSection, note: string, none: string)}
  <section>
    <header class="head">
      <h2 class="section-title">{TITLES[id]} <small>{note}</small></h2>
      {#if section.items.length}<button class="btn small ghost" type="button" onclick={() => helper.openSeeAll(id)}>See all</button>{/if}
    </header>
    {#if section.items.length}
      <div class="grid">
        {#each section.items.slice(0, columns) as game (game.appid)}
          <GameCard {game} {now} showModes={id === "picks"} />
        {/each}
      </div>
      {#if section.stale}{@render stale()}{/if}
    {:else if section.loading}
      {@render skeletons()}
    {:else if section.error}
      {@render failed(section.error)}
    {:else}
      {@render nothing(none)}
    {/if}
  </section>
{/snippet}

<div class="page" bind:clientWidth={width}>
  <PageHeader title="Steam Game Helper" subtitle="Deals, free games and what's worth playing this week.">
    {#if updated}<span class="page-status">{updated}</span>{/if}
    <button class="btn" type="button" disabled={refreshing} onclick={() => helper.load(true)}><RefreshCw size={14} class={refreshing ? "spin" : undefined} /> Refresh</button>
  </PageHeader>

  <div class="filters" role="group" aria-label="Show games with">
    {#each FILTERS as { id, label, icon: Icon, tip } (id)}
      {@const on = helper.filters[id]}
      <button class="chip" class:active={on} type="button" aria-pressed={on} title={tip} onclick={() => helper.setFilter(id, !on)}><Icon size={14} /> {label}</button>
    {/each}
  </div>

  {#if helper.seeAll}
    <section>
      <header class="head">
        <button class="btn small back" type="button" onclick={() => helper.back()}><ArrowLeft size={14} /> Back</button>
        <h2 class="section-title">{TITLES[helper.seeAll]}</h2>
      </header>
      {#if allGames.length}
        <div class="grid">
          {#each allGames as game (game.appid)}
            <GameCard {game} {now} showModes={helper.seeAll === "picks"} />
          {/each}
        </div>
      {:else if !allLoading && !helper.moreError}
        {@render nothing("No games match these filters.")}
      {/if}
      {#if allLoading}<div class="more-gap">{@render skeletons()}</div>{/if}
      {#if helper.moreError}
        <div class="more-gap">
          <Banner tone="bad">
            {helper.moreError}
            {#snippet actions()}<button class="btn small" type="button" onclick={() => void helper.loadMore()}>Try again</button>{/snippet}
          </Banner>
        </div>
      {/if}
      {#if helper.seeAll !== "picks"}<div class="end" use:watchEnd></div>{/if}
    </section>
  {:else}
    <section>
      <h2 class="section-title">Free right now <small>what ends first comes first</small></h2>
      {#if offers.length}
        <div class="offers">
          {#each offers as offer (offer.offerId)}<OfferCard {offer} {now} />{/each}
        </div>
        {#if !anyToKeep}<p class="note">No games are 100% off right now.</p>{/if}
        {#if helper.free.stale}{@render stale()}{/if}
      {:else if helper.free.loading}
        <div class="skeleton offer-skeleton shimmer"></div>
      {:else if helper.free.error}
        {@render failed(helper.free.error)}
      {:else}
        {@render nothing("Nothing is free on Steam right now.")}
      {/if}
    </section>

    {@render gameSection(helper.picks, "picks", "changes every Monday", "No picks for these filters this week.")}
    {@render gameSection(helper.deals, "deals", "best reviewed first", "No deals match these filters.")}
    {@render gameSection(helper.freeToPlay, "freeToPlay", "always free, best reviewed first", "No free games match these filters.")}
  {/if}
</div>

<style>
  .filters { display: flex; flex-wrap: wrap; gap: 6px; }

  section { margin-top: 20px; }

  .head { display: flex; align-items: baseline; gap: 12px; }

  /* Its words, not its padding, end where the page does. */
  .head .btn { align-self: flex-start; margin: -5px calc(-1 * var(--side-room, 0px)) 0 auto; }

  .head .back { margin: -5px 0 0; }

  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(165px, 1fr)); gap: 10px; }

  .offers { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 10px; }

  .skeleton { aspect-ratio: 1; border-radius: var(--radius-md); }

  .offer-skeleton { aspect-ratio: auto; height: 64px; }

  .note { margin-top: 8px; color: var(--text-3); font-size: var(--fs-sm); }

  .nothing { padding: 20px; color: var(--text-3); font-size: var(--fs-md); text-align: center; }

  .more-gap { margin-top: 10px; }

  .end { height: 1px; }
</style>
