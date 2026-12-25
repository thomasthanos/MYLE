<script lang="ts">
  // In place of the page's parts until Steam knows who the owner is.
  import Award from "@lucide/svelte/icons/award";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Layers from "@lucide/svelte/icons/layers";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Package from "@lucide/svelte/icons/package";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Banner from "../../../lib/components/Banner.svelte";
  import { steamAutomationState as page } from "./state.svelte";

  const expired = $derived(page.status?.communitySignedIn ?? false);

  const DOES = [
    { icon: Gamepad2, title: "Games", detail: "Your library with its playtime. Add hours to a game without playing it." },
    { icon: Layers, title: "Card farming", detail: "Collects the trading cards your games still have to give." },
    { icon: Award, title: "Achievements", detail: "See them, and unlock or lock them." },
    { icon: Package, title: "Inventory", detail: "Sells the cards you have twice and keeps one of each." },
  ];
</script>

<div class="connect surface">
  <span class="tile"><img src="/icons/installapps/Steam.svg" alt="" width="34" height="34" /></span>
  <h2>{expired ? "Steam signed you out" : "Sign in to Steam"}</h2>
  <p>{expired ? "Sign in again to go on where you left off." : "MYLE needs your Steam account for everything on this page."}</p>
  <button class="btn primary" type="button" disabled={page.signingIn} onclick={() => void page.signIn()}>
    {#if page.signingIn}<LoaderCircle size={15} class="spin" /> Finish in the Steam window…{:else}{expired ? "Sign in again" : "Sign in to Steam"}{/if}
  </button>

  {#if page.signingIn}
    <Banner title="Steam's own window is open">Sign in there, with Steam Guard if it asks. MYLE goes on by itself.</Banner>
  {/if}

  <ul>
    {#each DOES as part (part.title)}
      <li>
        <part.icon size={17} />
        <div><strong>{part.title}</strong><span>{part.detail}</span></div>
      </li>
    {/each}
  </ul>

  <p class="safe"><ShieldCheck size={15} /> You sign in on Valve's page (steamcommunity.com). MYLE never sees your password or your Steam Guard codes.</p>
</div>

<style>
  .connect { display: grid; justify-items: center; gap: 10px; width: min(620px, 100%); margin: auto; padding: 28px 28px 24px; text-align: center; }

  .tile { display: grid; place-items: center; width: 60px; height: 60px; border-radius: var(--radius-md); background: var(--tile-fill); box-shadow: var(--tile-shadow); }

  h2 { margin-top: 4px; font-size: var(--fs-xl); font-weight: 700; }

  p { color: var(--text-2); font-size: var(--fs-md); }

  .btn { margin: 6px 0; }

  ul { display: grid; grid-template-columns: 1fr 1fr; gap: 16px 24px; margin: 8px 0 4px; padding: 18px 20px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; text-align: left; }

  li { display: flex; gap: 12px; color: var(--text-2); }

  li :global(svg) { flex: none; margin-top: 1px; }

  li div { display: grid; align-content: start; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  li span { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; }

  .safe { display: flex; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); text-align: left; }

  .safe :global(svg) { flex: none; margin-top: 1px; color: var(--ok); }

  @media (max-width: 620px) {
    ul { grid-template-columns: 1fr; }
  }
</style>
