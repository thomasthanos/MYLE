<script lang="ts">
  import { onMount } from "svelte";
  import Layers from "@lucide/svelte/icons/layers";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Banner from "../../../../lib/components/Banner.svelte";
  import EmptyState from "../../../../lib/components/EmptyState.svelte";
  import type { BadgeGame, LibraryGame } from "../api";
  import FeaturePanel from "../FeaturePanel.svelte";
  import GameTile from "../GameTile.svelte";
  import { farmPanel, plural, untilText } from "../model";
  import StartButton from "../StartButton.svelte";
  import { steamAutomationState as page } from "../state.svelte";
  import Skeleton from "../../../../lib/components/Skeleton.svelte";

  type CardGame = LibraryGame & { drops: number };
  let now = $state(Date.now() / 1000);

  const blank = (appid: number, name: string): LibraryGame => ({ appid, name, coverUrl: null, headerUrl: null, minutes: 0, achievementsUnlocked: 0, achievementsTotal: 0, achievementsOk: false, shared: false });
  const known = $derived(new Map((page.library ?? []).map((game) => [game.appid, game])));
  const skipped = $derived(page.settings?.cardBlacklist ?? []);
  const games = $derived(
    (page.drops ?? [])
      .map((game: BadgeGame): CardGame => ({ ...(known.get(game.appid) ?? blank(game.appid, game.name)), drops: game.drops, minutes: game.minutesPlayed }))
      .sort((a, b) => Number(skipped.includes(a.appid)) - Number(skipped.includes(b.appid)) || b.drops - a.drops || a.name.localeCompare(b.name)),
  );
  const chosen = $derived(games.filter((game) => !skipped.includes(game.appid)));
  const cards = $derived(chosen.reduce((sum, game) => sum + game.drops, 0));
  const status = $derived(page.status);
  const started = $derived(status?.started.farm ?? false);
  const current = $derived(chosen.find((game) => status?.running.includes(game.appid))?.name ?? null);
  const panel = $derived(farmPanel(started, status?.farm ?? { phase: "done", gamesLeft: 0, dropsLeft: 0 }, cards, chosen.length, current));
  const next = $derived(started && status?.farm.nextCheckAt ? untilText(status.farm.nextCheckAt, now) : "");
  const shared = $derived((page.library ?? []).filter((game) => game.shared).length);
  const total = $derived(page.library?.length ?? 0);

  onMount(() => {
    void page.loadDrops(false);
    const clock = setInterval(() => (now = Date.now() / 1000), 15_000);
    return () => clearInterval(clock);
  });
</script>

<FeaturePanel title={panel.title} detail={next ? `${panel.detail} Next check ${next}.` : panel.detail} active={started}>
  {#if page.settings}
    <label class="auto"><input class="switch" type="checkbox" checked={page.settings.farmOn} onchange={(event) => void page.change({ farmOn: event.currentTarget.checked })} />Start when MYLE opens</label>
  {/if}
  <StartButton feature="farm" disabled={chosen.length === 0} hint="No games to farm" />
</FeaturePanel>

{#if status?.unmatchedLicence && started}
  <p class="note">Games under 2 hours are waiting, in case one of them is "{status.unmatchedLicence}", which you can still refund.</p>
{:else if status?.farm.skippedRefundable && started}
  <p class="note">{plural(status.farm.skippedRefundable, "game")} left alone because you can still refund {status.farm.skippedRefundable === 1 ? "it" : "them"}.</p>
{/if}

<div class="row">
  <h2 class="section-title">Games with cards left <span class="count">{games.length}</span></h2>
  <button class="icon-btn" type="button" aria-label="Look for cards again" title="Look for cards again" disabled={page.dropsLoading} onclick={() => void page.loadDrops(true)}><RefreshCw size={15} class={page.dropsLoading ? "spin" : ""} /></button>
</div>

{#if games.length > 0}
  <div class="grid">
    {#each games as game (game.appid)}
      {@const on = !skipped.includes(game.appid)}
      <GameTile {game} drops={game.drops} running={status?.running.includes(game.appid)} muted={!on} state={status?.running.includes(game.appid) ? "Farming now" : ""}>
        {#snippet caption()}
          <label><input class="check" type="checkbox" checked={on} aria-label={`Farm cards in ${game.name}`} onchange={() => page.toggleSkipped(game.appid)} />{on ? "Will be farmed" : "Skipped"}</label>
        {/snippet}
      </GameTile>
    {/each}
  </div>
{:else if page.dropsLoading}
  <Skeleton shape="cards" label="Looking for cards" />
{:else if page.dropsError}
  <Banner tone={page.status?.communityOk ? "bad" : "info"}>
    {page.dropsError === "Sign in to Steam first." ? "Sign in to Steam to look for card drops." : page.dropsError}
    {#snippet actions()}<button class="btn small" type="button" onclick={() => void (page.status?.communityOk ? page.loadDrops(true) : page.signIn())}>{page.status?.communityOk ? "Try again" : "Sign in to Steam"}</button>{/snippet}
  </Banner>
{:else}
  <EmptyState icon={Layers} title="No card drops left">
    {status?.steamAccount ? `Steam says ${status.steamAccount} has none left. ` : ""}Playing gives only about half of each card set; a store page that still counts cards to collect means the other half, which comes from trading or the Market.
    {#if shared}{shared} of your {total} games {shared === 1 ? "comes" : "come"} through Steam Family, which never drops cards.{/if}
    {#snippet actions()}<button class="btn" type="button" onclick={() => void openUrl("https://steamcommunity.com/my/badges/")}>Open Steam's badges page</button>{/snippet}
  </EmptyState>
{/if}

<style>
  .row { display: flex; align-items: center; justify-content: space-between; }

  .section-title { margin: 0; }

  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 12px; }
</style>
