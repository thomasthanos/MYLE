<script lang="ts">
  import { onMount } from "svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import AdminShield from "./AdminShield.svelte";
  import type { SectionId } from "./api";
  import AutoLoginCard from "./AutoLoginCard.svelte";
  import BiosCard from "./BiosCard.svelte";
  import BiosRestartDialog from "./BiosRestartDialog.svelte";
  import { biosState as bios } from "./bios.svelte";
  import { roomy } from "./layout.svelte";
  import MaintenanceTile from "./MaintenanceTile.svelte";
  import OutputPanel from "./OutputPanel.svelte";
  import { maintenanceState as s } from "./state.svelte";

  onMount(() => {
    void s.load();
    void bios.load();
  });

  const cardsOf = (section: SectionId) => s.cards.filter((card) => card.section === section);
  const shown = $derived(s.cards.find((card) => card.id === s.shown));
</script>

<div class="maintenance-page" class:roomy={roomy.current} aria-busy={s.loading}>
  <PageHeader title="System Maintenance" subtitle="Quick fixes, repairs and Windows setup, one at a time.">
    <span class="page-status"><AdminShield /> Asks for administrator approval</span>
  </PageHeader>

  {#if s.error}
    <div class="message">
      <Banner tone="bad">
        {s.error}
        {#snippet actions()}<button class="btn small" disabled={s.loading} onclick={() => void s.load()}>Try again</button>{/snippet}
      </Banner>
    </div>
  {/if}

  {#if s.loading}
    <Skeleton shape="cards" count={8} label="Loading the tools" />
  {:else}
    {#if cardsOf("quick").length}
      <section data-section="quick">
        <h2 class="section-title">Quick fixes</h2>
        <div class="quick">
          {#each cardsOf("quick") as card (card.id)}<MaintenanceTile {card} />{/each}
        </div>
      </section>
    {/if}
    <div class="columns">
      {#if cardsOf("repair").length}
        <section data-section="repair">
          <h2 class="section-title">Repair</h2>
          <div class="rows">
            {#each cardsOf("repair") as card (card.id)}<MaintenanceTile {card} row />{/each}
          </div>
        </section>
      {/if}
      <section data-section="setup">
        <h2 class="section-title">Windows setup</h2>
        <div class="rows">
          {#each cardsOf("setup") as card (card.id)}<MaintenanceTile {card} row />{/each}
          <BiosCard />
          <AutoLoginCard />
        </div>
      </section>
    </div>
  {/if}

  {#if shown}<OutputPanel card={shown} />{/if}
</div>

{#if bios.dialogOpen}<BiosRestartDialog />{/if}

<style>
  /* The shortest windows fit this page below the usual minimum of a page that fills. */
  :global(.page.fill:has(> .maintenance-page)) { min-height: 0; }

  .maintenance-page { container-name: maintenance; container-type: inline-size; display: flex; flex: 1 0 auto; flex-direction: column; }

  .message { margin-bottom: 14px; }

  section { min-width: 0; }

  section[data-section="quick"] { margin-bottom: 20px; }

  .quick { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; }

  .columns { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: start; gap: 20px 14px; }

  .rows { display: grid; gap: 10px; }

  /* 1280×720 at 125% scaling, and smaller. */
  @media (max-height: 640px) {
    .maintenance-page :global(.page-header) { margin-bottom: 12px; }
    section[data-section="quick"] { margin-bottom: 12px; }
    .section-title { margin-bottom: 6px; }
    .rows,
    .quick { gap: 6px; }
  }

  @container maintenance (max-width: 560px) {
    .quick { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .columns { grid-template-columns: minmax(0, 1fr); }
  }
</style>
