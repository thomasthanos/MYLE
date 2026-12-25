<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Check from "@lucide/svelte/icons/check";
  import Clock from "@lucide/svelte/icons/clock";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import ThumbsUp from "@lucide/svelte/icons/thumbs-up";
  import type { Game } from "./api";
  import { dealOver, reviewLabel, reviewTone, timeLeft } from "./model";
  import { steamHelperState as helper } from "./state.svelte";

  let { game, now, showModes = false }: { game: Game; now: number; showModes?: boolean } = $props();

  const tone = $derived(reviewTone(game.reviewPercent, game.reviewCount));
  const review = $derived(reviewLabel(game.reviewPercent, game.reviewCount));
  const over = $derived(dealOver(game.discountPercent, game.dealEndsAt, now));
  const left = $derived(game.discountPercent > 0 ? timeLeft(game.dealEndsAt, now) : null);
  const modes = $derived([game.onlineCoop && "Online co-op", game.story && "Story", game.singlePlayer && "Single-player"].filter(Boolean).join(" · "));
  const owned = $derived(helper.owned.has(game.appid));
</script>

<article class="game surface">
  <button class="open" type="button" title="Open {game.name} on Steam" onclick={() => void openUrl(game.storeUrl)}>
    <span class="art">
      {#if game.coverUrl}<img src={game.coverUrl} alt="" loading="lazy" />{:else}<Gamepad2 size={24} />{/if}
      {#if !game.isFree && !over && game.discountPercent > 0}<b>-{game.discountPercent}%</b>{/if}
    </span>
    <span class="body">
      <span class="name">{game.name}</span>
      <span class="review {tone}">{#if tone !== "none"}<ThumbsUp size={12} />{/if} {review}</span>
      {#if showModes}<span class="modes">{modes || "\u00A0"}</span>{/if}
    </span>
  </button>

  <div class="foot">
    <span class="price">
      {#if game.isFree}
        <span class="free">Free</span>
      {:else if over}
        <span class="quiet">Deal ended</span>
      {:else}
        {#if game.discountPercent > 0 && game.originalPrice}<s>{game.originalPrice}</s>{/if}
        {game.price ?? ""}
      {/if}
    </span>
    {#if game.isFree && owned}
      <span class="free small"><Check size={12} /> In library</span>
    {:else if game.isFree}
      <button class="btn small" type="button" title="Add {game.name} to your Steam library" onclick={() => void helper.install(game.appid)}>Add</button>
    {:else if left}
      <span class="left" title="The deal ends in {left}"><Clock size={12} /> {left}</span>
    {/if}
  </div>
</article>

<style>
  .game { display: flex; flex-direction: column; min-width: 0; overflow: hidden; transition: border-color var(--dur-fast); }

  .game:hover,
  .game:focus-within { border-color: rgb(255 255 255 / 0.2); }

  .open { display: flex; flex: 1; flex-direction: column; min-width: 0; text-align: left; }

  .open:focus-visible { outline-offset: -3px; border-radius: var(--radius-md); }

  .art { position: relative; display: grid; place-items: center; width: 100%; aspect-ratio: 460 / 215; background: var(--well); color: var(--text-3); }

  img { display: block; width: 100%; height: 100%; object-fit: cover; }

  /* Steam's own green, as its store shows a discount. */
  .art b { position: absolute; right: 6px; bottom: 6px; padding: 1px 6px; border-radius: var(--radius-xs); background: #a4d007; color: #121f00; font-size: var(--fs-sm); }

  .body { display: grid; gap: 3px; min-width: 0; padding: 9px 11px 8px; }

  .name { overflow: hidden; font-size: var(--fs-md); font-weight: 700; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }

  .review { display: flex; align-items: center; gap: 5px; color: var(--text-3); font-size: var(--fs-xs); }

  .good { color: var(--ok); }

  .mid { color: var(--warn); }

  .modes { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .foot { display: flex; align-items: center; justify-content: space-between; gap: 6px; min-height: 42px; padding: 0 8px 0 11px; border-top: 1px solid var(--line); }

  .price { display: flex; align-items: baseline; gap: 6px; min-width: 0; font-size: var(--fs-md); font-weight: 700; font-variant-numeric: tabular-nums; }

  s,
  .quiet { color: var(--text-3); font-size: var(--fs-xs); font-weight: 400; }

  .free { color: var(--ok); }

  .small,
  .left { display: inline-flex; flex: none; align-items: center; gap: 4px; font-size: var(--fs-xs); white-space: nowrap; }

  .left { color: var(--text-3); }
</style>
