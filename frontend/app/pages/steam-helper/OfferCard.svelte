<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Check from "@lucide/svelte/icons/check";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import { account } from "../../account/account.svelte";
  import Badge from "../../../lib/components/Badge.svelte";
  import type { FreeOffer } from "./api";
  import { timeLeft } from "./model";
  import { steamHelperState as helper } from "./state.svelte";

  let { offer, now }: { offer: FreeOffer; now: number } = $props();

  const left = $derived(timeLeft(offer.endsAt, now));
  const appid = $derived(offer.game.appid);
  const owned = $derived(helper.owned.has(appid));
  const adding = $derived(helper.adding.has(appid));
  const toKeep = $derived(offer.kind === "freeToKeep");
  /** A free weekend's game id can differ from the game's own, when it is a separate trial. */
  const trial = $derived(Number(offer.offerId.split(":")[0]) || appid);
</script>

<article class="offer surface">
  <button class="open" type="button" title="Open {offer.game.name} on Steam" onclick={() => void openUrl(offer.game.storeUrl)}>
    <span class="art">{#if offer.game.coverUrl}<img src={offer.game.coverUrl} alt="" loading="lazy" />{:else}<Gamepad2 size={20} />{/if}</span>
    <span class="body">
      <span class="name">{offer.game.name}</span>
      <span class="meta"><Badge tone={toKeep ? "good" : "info"}>{toKeep ? "Yours for good" : "Free to try"}</Badge>{#if left}{left} left{/if}</span>
    </span>
  </button>
  {#if owned}
    <span class="have"><Check size={13} /> In library</span>
  {:else if toKeep && account.owner}
    <button class="btn small primary" type="button" disabled={adding} onclick={() => void helper.addToAccount(appid, offer.game.name)}>{adding ? "Adding…" : "Claim"}</button>
  {:else if toKeep}
    <button class="btn small primary" type="button" onclick={() => void openUrl(offer.game.storeUrl)}>Get it on Steam</button>
  {:else}
    <button class="btn small" type="button" title="Installs it through Steam, for as long as it is free" onclick={() => void helper.install(trial)}>Play</button>
  {/if}
</article>

<style>
  .offer { display: flex; align-items: center; gap: 10px; min-width: 0; padding-right: 12px; overflow: hidden; transition: border-color var(--dur-fast); }

  .offer:hover,
  .offer:focus-within { border-color: rgb(255 255 255 / 0.2); }

  .open { display: flex; flex: 1; align-items: center; gap: 12px; min-width: 0; text-align: left; }

  .open:focus-visible { outline-offset: -3px; border-radius: var(--radius-md); }

  .art { display: grid; flex: 0 1 137px; place-items: center; min-width: 92px; height: 64px; background: var(--well); color: var(--text-3); }

  img { display: block; width: 100%; height: 100%; object-fit: cover; }

  .body { display: grid; flex: 1 1 150px; grid-template-columns: minmax(0, 1fr); gap: 4px; min-width: 0; }

  .name { overflow: hidden; font-size: var(--fs-md); font-weight: 700; text-overflow: ellipsis; white-space: nowrap; }

  .meta { display: flex; align-items: center; gap: 8px; overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); white-space: nowrap; }

  .have { display: inline-flex; flex: none; align-items: center; gap: 5px; color: var(--ok); font-size: var(--fs-sm); }
</style>
