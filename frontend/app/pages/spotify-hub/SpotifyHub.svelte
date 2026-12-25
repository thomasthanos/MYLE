<script lang="ts">
  import { onMount } from "svelte";
  import Download from "@lucide/svelte/icons/download";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Banner from "../../../lib/components/Banner.svelte";
  import Facts, { type Fact } from "../../../lib/components/Facts.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import HubCard from "./HubCard.svelte";
  import PurgeDialog from "./PurgeDialog.svelte";
  import { spotifyHubState as hub } from "./state.svelte";

  onMount(() => {
    void hub.load();
  });

  const state = $derived(hub.snapshot);
  const facts = $derived(([
    { label: "Spotify", part: state?.desktop, tone: "good" },
    { label: "Spotify from the Store", part: state?.store, tone: "warn" },
    { label: "Spicetify", part: state?.spicetify, tone: state?.spicetify.healthy ? "good" : "warn" },
    { label: "Marketplace", part: state?.marketplace, tone: "good" },
  ] as const).map(({ label, part, tone }): Fact => ({
    label,
    value: hub.loading && !state ? "Checking…" : part?.installed ? (part.version ?? "Installed") : "Not installed",
    tone: part?.installed ? tone : "off",
  })));
</script>

<PageHeader title="Spotify Hub" subtitle="Customize Spotify safely, go back to the stock app, or remove every part of it." />

<Facts {facts} label="What is installed" />

<div class="messages">
  {#if hub.error}
    <Banner tone="bad">
      {hub.error}
      {#snippet actions()}<button class="btn small" disabled={hub.loading} onclick={() => void hub.load(true)}>Try again</button>{/snippet}
    </Banner>
  {/if}
  {#if hub.updateError}
    <Banner tone="warn">{hub.updateError} Use “Check for updates” to try again.</Banner>
  {:else if hub.releases && state?.marketplace.installed && !state.marketplace.version}
    <Banner>Marketplace is installed, but its version could not be read. Repair notes the verified release, for the next update check.</Banner>
  {/if}
  {#if state?.prerequisites.message}
    <Banner tone={state.prerequisites.supported ? "info" : "warn"}>{state.prerequisites.message}</Banner>
  {/if}
  {#if hub.installAppsBusy && !hub.ownBusy}
    <Banner>Another task of Install &amp; Update Apps is running. These wait until it is over.</Banner>
  {/if}
</div>

  <div class="cards">
    <HubCard
      action="installSpicetify"
      title={state?.spicetify.installed ? "Spicetify & Marketplace" : "Install Spicetify"}
      description="Checks installed versions against the latest verified stable CLI and Marketplace releases."
      detail="Existing extensions and themes are kept, and a custom theme in use is never replaced."
      icon={Download}
    />
    <HubCard
      action="restoreSpotify"
      title="Restore stock Spotify"
      description="Run the official restore first, then remove Spicetify, Marketplace and this app's PATH entry."
      detail="If the restore does not finish, its recovery files stay where they are."
      icon={RotateCcw}
    />
    <HubCard
      action="purgeAll"
      title="Full uninstall Spotify"
      description="Remove the Desktop and Store apps with their local data and shortcuts."
      detail="You see what goes and type REMOVE SPOTIFY before anything is deleted."
      danger
      icon={Trash2}
    />
  </div>

{#if hub.purgePreview}<PurgeDialog />{/if}

<style>
  .messages { display: grid; gap: 10px; margin-bottom: 14px; }

  .messages:not(:has(*)) { display: none; }

  .cards { display: grid; gap: 10px; }
</style>
