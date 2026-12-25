<script lang="ts">
  // One game as tall library art, with its playtime, its progress and what can be done with it.
  import type { Snippet } from "svelte";
  import Clock from "@lucide/svelte/icons/clock";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Layers from "@lucide/svelte/icons/layers";
  import Star from "@lucide/svelte/icons/star";
  import Trophy from "@lucide/svelte/icons/trophy";
  import { achievementsText, playtimeText } from "./model";

  interface TileGame {
    name: string;
    coverUrl: string | null;
    headerUrl: string | null;
    minutes: number;
    achievementsUnlocked: number;
    achievementsTotal: number;
    shared: boolean;
  }

  interface Props {
    game: TileGame;
    drops?: number;
    running?: boolean;
    muted?: boolean;
    favorite?: boolean;
    /** What is happening with this game right now. */
    state?: string;
    /** Appears over the art on hover. */
    actions?: Snippet;
    /** Always on show, under the art. */
    caption?: Snippet;
  }

  let { game, drops, running = false, muted = false, favorite = false, state: label = "", actions, caption }: Props = $props();

  // A game may have no tall art at that address, so its wide header is tried next.
  let attempt = $state(0);
  const sources = $derived([game.coverUrl, game.headerUrl].filter((url): url is string => !!url));
  const src = $derived(sources[attempt]);
  const playtime = $derived(playtimeText(game.minutes));
  const progress = $derived(achievementsText(game));
  const complete = $derived(game.achievementsTotal > 0 && game.achievementsUnlocked === game.achievementsTotal);
</script>

<article class="tile" class:muted>
  <div class="art" class:running>
    {#if src}
      <img {src} alt="" loading="lazy" decoding="async" onerror={() => (attempt += 1)} />
    {:else}
      <div class="blank"><Gamepad2 size={28} /></div>
    {/if}
    <div class="shade"></div>
    {#if playtime}<span class="badge left"><Clock size={11} />{playtime}</span>{/if}
    {#if drops !== undefined}
      <span class="badge right"><Layers size={11} />{drops}</span>
    {:else if progress}
      <span class="badge right" class:gold={complete}><Trophy size={11} />{progress}</span>
    {/if}
    <div class="foot">
      {#if label}<span class="state">{label}</span>{/if}
      {#if game.shared}<span class="family" title="Shared through your Steam Family. It drops no cards.">Family</span>{/if}
      <h3>{#if favorite}<Star class="star" size={12} />{/if}{game.name}</h3>
    </div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </div>
  {#if caption}<div class="caption">{@render caption()}</div>{/if}
</article>

<style>
  .tile { min-width: 0; content-visibility: auto; contain-intrinsic-size: auto 140px auto 210px; }

  .tile.muted .art { opacity: 0.45; }

  .art { position: relative; aspect-ratio: 2 / 3; overflow: hidden; border: 1px solid var(--panel-border); border-radius: var(--radius-md); background: var(--well); transition: opacity var(--dur-fast); }

  .art.running { border-color: var(--ok); box-shadow: 0 0 0 1px var(--ok); }

  img,
  .blank { display: block; width: 100%; height: 100%; object-fit: cover; }

  .blank { display: grid; place-items: center; color: var(--text-3); }

  .shade { position: absolute; inset: 45% 0 0; background: linear-gradient(transparent, rgb(0 0 0 / 0.86)); pointer-events: none; }

  /* On the art, whatever it shows: light letters on black. */
  .badge { position: absolute; top: 7px; display: inline-flex; align-items: center; gap: 4px; height: 20px; padding: 0 7px; border-radius: var(--radius-xs); background: rgb(0 0 0 / 0.72); color: #fff; font-size: var(--fs-xs); font-weight: 700; font-variant-numeric: tabular-nums; }

  .badge.left { left: 7px; }

  .badge.right { right: 7px; }

  .badge.gold { color: var(--warn); }

  .foot { position: absolute; right: 10px; bottom: 9px; left: 10px; display: grid; justify-items: start; gap: 4px; }

  .state,
  .family { padding: 1px 7px; border-radius: var(--radius-xs); font-size: var(--fs-xs); }

  .state { background: var(--ok); color: #10261a; font-weight: 700; }

  .family { background: rgb(0 0 0 / 0.72); color: #e6e6e8; }

  h3 { display: -webkit-box; overflow: hidden; color: #fff; font-size: var(--fs-md); font-weight: 700; line-height: 1.2; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; }

  h3 :global(.star) { margin-right: 5px; vertical-align: -1px; color: var(--warn); fill: var(--warn); }

  .actions { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; gap: 6px; background: rgb(0 0 0 / 0.62); opacity: 0; transition: opacity var(--dur-fast); }

  .art:hover .actions,
  .art:focus-within .actions { opacity: 1; }

  .caption { display: flex; align-items: center; gap: 8px; min-height: 34px; padding: 5px 2px 0; font-size: var(--fs-sm); }

  .caption :global(label) { display: flex; align-items: center; gap: 8px; min-width: 0; cursor: pointer; }

  @media (prefers-reduced-motion: reduce) {
    .art,
    .actions { transition: none; }
  }
</style>
