<script lang="ts">
  import { onMount } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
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
  <div class="top">
    <PageHeader title="System Maintenance" subtitle="Quick fixes, repairs and Windows setup, one at a time." />
    <span class="legend"><AdminShield /> Asks for administrator approval</span>
  </div>

  {#if s.error}
    <div class="banner surface" role="alert">
      <CircleAlert size={18} />
      <span>{s.error}</span>
    </div>
  {/if}

  {#if s.loading}
    <div class="quick" aria-label="Loading maintenance tools">
      {#each Array(4) as _}<div class="skeleton tall shimmer"></div>{/each}
    </div>
    <div class="columns">
      {#each Array(6) as _}<div class="skeleton shimmer"></div>{/each}
    </div>
  {:else}
    {#if cardsOf("quick").length}
      <section data-section="quick">
        <h2>Quick fixes</h2>
        <div class="quick">
          {#each cardsOf("quick") as card (card.id)}<MaintenanceTile {card} />{/each}
        </div>
      </section>
    {/if}
    <div class="columns">
      {#if cardsOf("repair").length}
        <section data-section="repair">
          <h2>Repair</h2>
          <div class="rows">
            {#each cardsOf("repair") as card (card.id)}<MaintenanceTile {card} row />{/each}
          </div>
        </section>
      {/if}
      <section data-section="setup">
        <h2>Windows setup</h2>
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

  /* In a small window the tiles share the height that is left, up to a limit; in a large one they are as tall as their text. */
  .maintenance-page { container-name: maintenance; container-type: inline-size; display: flex; flex: 1 0 auto; flex-direction: column; }

  .top { display: flex; align-items: flex-start; justify-content: space-between; gap: 4px 16px; flex-wrap: wrap; }
  .legend { display: inline-flex; align-items: center; gap: 6px; margin-top: 8px; color: var(--text-3); font-size: 11.5px; }

  .banner { display: flex; align-items: center; gap: 10px; margin-bottom: 16px; padding: 12px 14px; border-color: rgb(var(--bad-rgb, 229 72 77) / 0.35); color: var(--bad, #ffb4b0); font-size: 13px; }

  section { display: flex; flex-direction: column; min-width: 0; }
  section[data-section="quick"] { --section-tone: var(--tile-ink); margin-bottom: 18px; }
  section[data-section="repair"] { --section-tone: rgb(var(--accent-soft-rgb)); }
  section[data-section="setup"] { --section-tone: var(--tile-ink); }

  h2 { margin-bottom: 8px; color: var(--text-2); font-size: 12.5px; font-weight: 600; }

  .quick { display: grid; flex: 1; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; }
  .columns { display: grid; flex: 3 0 auto; max-height: 340px; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 18px 14px; }
  .rows { display: grid; flex: 1; grid-auto-rows: 1fr; gap: 8px; }

  .roomy h2 { margin-bottom: 10px; font-size: 14px; }
  .roomy section[data-section="quick"] { flex: none; margin-bottom: 24px; }
  .roomy .columns { flex: none; max-height: none; gap: 24px 16px; }
  .roomy .quick { gap: 14px 16px; }
  .roomy .rows { gap: 14px; }

  @media (min-width: 2200px) and (min-height: 1200px) {
    .roomy h2 { margin-bottom: 14px; font-size: 16px; }
    .roomy section[data-section="quick"] { margin-bottom: 32px; }
    .roomy .columns { gap: 32px 22px; }
    .roomy .quick { gap: 22px; }
    .roomy .rows { gap: 20px; }
  }

  .skeleton { height: 58px; border-radius: var(--radius-lg); }
  .skeleton.tall { height: 98px; margin-bottom: 18px; }

  @media (max-height: 1040px) {
    .roomy section[data-section="quick"] { margin-bottom: 18px; }
    .roomy .rows { gap: 10px; }
  }

  /* 1280×720 at 125% scaling, and smaller. */
  @media (max-height: 640px) {
    .maintenance-page :global(.page-header) { margin-bottom: 12px; }
    section[data-section="quick"] { margin-bottom: 12px; }
    h2 { margin-bottom: 6px; }
    .rows { gap: 6px; }
  }

  @container maintenance (max-width: 560px) {
    section[data-section="quick"], .columns { max-height: none; }
    .quick { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .columns { grid-template-columns: minmax(0, 1fr); }
  }

  :global(:root.solid) .shimmer::after { animation: none; opacity: 0.3; }
</style>
