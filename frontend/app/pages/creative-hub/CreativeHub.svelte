<script lang="ts">
  import { onMount } from "svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import AntivirusWarning from "./AntivirusWarning.svelte";
  import CreativeCard from "./CreativeCard.svelte";
  import { creativeState } from "./state.svelte";

  onMount(() => {
    void creativeState.load();
  });
</script>

<PageHeader
  title="Creative Suite"
  subtitle="Adobe 2026 apps, Clip Studio Paint EX and Office Pro Plus, ready to download and set up in one click."
/>

{#if creativeState.error}
  <div class="message">
    <Banner tone="bad">
      {creativeState.error}
      {#snippet actions()}<button class="btn small" disabled={creativeState.loading} onclick={() => void creativeState.load()}>Try again</button>{/snippet}
    </Banner>
  </div>
{/if}

{#if creativeState.loading && !creativeState.apps.length}
  <Skeleton shape="cards" count={8} label="Loading the apps" />
{:else}
  <div class="grid">
    {#each creativeState.apps as app (app.id)}
      <CreativeCard {app} />
    {/each}
  </div>
{/if}

<AntivirusWarning />

<style>
  .message { margin-bottom: 18px; }

  /* At most four columns. */
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(max(268px, 22%), 1fr));
    gap: 12px;
  }
</style>
