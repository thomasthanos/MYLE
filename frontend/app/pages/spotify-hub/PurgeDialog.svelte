<script lang="ts">
  import { onMount } from "svelte";
  import Database from "@lucide/svelte/icons/database";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { spotifyHubState as hub } from "./state.svelte";

  const phrase = "REMOVE SPOTIFY";
  let typed = $state("");
  let now = $state(Date.now());
  const preview = $derived(hub.purgePreview);
  const expired = $derived(preview ? preview.expiresAt <= now : true);
  const ready = $derived(typed === phrase && !expired && !hub.locked);

  onMount(() => {
    const clock = setInterval(() => (now = Date.now()), 1_000);
    return () => clearInterval(clock);
  });
</script>

{#if preview}
  <Dialog title="Remove all of Spotify?" icon={TriangleAlert} width={600} busy={!!hub.startingAction} onclose={() => hub.dismissPurgePreview()} onsubmit={() => { if (ready) void hub.confirmPurge(); }}>
    <p>Downloads for offline listening, the sign-in and the settings on this Windows account go too. Your Spotify account, playlists and library stay.</p>

    <div class="what">
      <section>
        <h3><HardDrive size={15} /> Programs</h3>
        <ul>{#each preview.detectedVariants as variant, i (i)}<li>{variant}</li>{:else}<li>None was found</li>{/each}</ul>
      </section>
      <section>
        <h3><Database size={15} /> Data</h3>
        <ul>{#each preview.categories as category, i (i)}<li>{category}</li>{/each}</ul>
      </section>
    </div>

    {#each preview.warnings as warning, i (i)}<Banner tone="warn">{warning}</Banner>{/each}
    {#if expired}<Banner tone="warn">This list is old by now. Close it and look again.</Banner>{/if}

    <label>
      <span>Type <code>{phrase}</code> to go on. What is deleted cannot be brought back.</span>
      <input bind:value={typed} class="input" data-autofocus autocomplete="off" spellcheck="false" placeholder={phrase} />
    </label>

    {#snippet actions()}
      <button type="button" class="btn" disabled={!!hub.startingAction} onclick={() => hub.dismissPurgePreview()}>Cancel</button>
      <button type="submit" class="btn danger" disabled={!ready}>Remove Spotify</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .what { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }

  section { min-width: 0; padding: 12px 16px 14px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  h3 { display: flex; align-items: center; gap: 9px; font-size: var(--fs-md); font-weight: 700; }

  h3 :global(svg) { color: var(--text-3); }

  ul { display: grid; gap: 3px; margin: 8px 0 0; padding: 0; color: var(--text-2); font-size: var(--fs-sm); list-style: none; }

  label { display: grid; gap: 8px; color: var(--text-2); font-size: var(--fs-md); }

  code { color: var(--text-1); font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 700; }

  @media (max-width: 620px) {
    .what { grid-template-columns: 1fr; }
  }
</style>
