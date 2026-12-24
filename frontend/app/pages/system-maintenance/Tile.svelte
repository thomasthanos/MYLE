<!-- One tool of the page: a tile in the row of quick fixes, or a row in a column. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { huge, roomy, spacious } from "./layout.svelte";
  import { maintenanceState } from "./state.svelte";

  let { title, summary, description, tone = "idle", row = false, icon, actions }: {
    title: string;
    /** A few words, or how its last run went. */
    summary: string;
    /** In the tile where there is room for it, else its tooltip. */
    description: string;
    tone?: "idle" | "working" | "ok" | "warn" | "error";
    row?: boolean;
    icon: Snippet;
    actions: Snippet;
  } = $props();

  /** The open output panel needs the descriptions' place. */
  const described = $derived(huge.current || (spacious.current && !maintenanceState.shown));
</script>

<article class="tile {tone}" class:row class:roomy={roomy.current}>
  <div class="identity" title={described ? undefined : description}>
    <span class="icon">{@render icon()}</span>
    <div class="text">
      <h3>{title}</h3>
      <p class="summary" role="status" aria-live="polite">{summary}</p>
    </div>
  </div>
  {#if described}<p class="description">{description}</p>{/if}
  <div class="actions">{@render actions()}</div>
</article>

<style>
  .tile { --icon: 34px; display: flex; flex-direction: column; justify-content: center; gap: 10px; min-width: 0; padding: 11px 12px; border: 1px solid rgb(255 255 255 / 0.075); border-radius: var(--radius-lg); background: linear-gradient(180deg, rgb(255 255 255 / 0.052), rgb(255 255 255 / 0.018)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.085); transition: border-color var(--dur-fast); }
  .tile:hover { border-color: rgb(255 255 255 / 0.13); }
  .tile.working { border-color: color-mix(in srgb, var(--section-tone) 45%, transparent); }

  .identity { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .icon { display: grid; place-items: center; flex: none; width: var(--icon); height: var(--icon); border: 1px solid color-mix(in srgb, var(--section-tone) 20%, transparent); border-radius: 10px; background: color-mix(in srgb, var(--section-tone) 11%, transparent); color: var(--section-tone); }
  .text { min-width: 0; }
  h3, .summary { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  h3 { font-size: 13.5px; line-height: 1.35; }
  .summary { color: var(--text-3); font-size: 11.5px; line-height: 1.4; }
  .working .summary { color: var(--section-tone); }
  .ok .summary { color: #6fe0ac; }
  .warn .summary { color: #eec27d; }
  .error .summary { color: #ffaaa6; }
  .description { color: var(--text-2); font-size: 13px; line-height: 1.5; text-wrap: pretty; }

  .actions { display: flex; gap: 6px; }
  .actions :global(.btn) { height: 30px; padding: 0 11px; font-size: 12.5px; }
  .tile:not(.row, .roomy) .actions > :global(*) { flex: 1; }

  .row { flex-direction: row; align-items: center; }
  .row .identity { flex: 1; }
  .row .actions { flex: none; }

  .roomy { --icon: 44px; gap: 14px; padding: 18px 20px; }
  .roomy .identity { gap: 14px; }
  .roomy .icon { border-radius: 12px; }
  .roomy .icon :global(svg) { width: 22px; height: 22px; }
  .roomy h3 { font-size: 15.5px; }
  .roomy .summary { font-size: 12.5px; }
  .roomy .actions { gap: 8px; }
  .roomy .actions :global(.btn) { min-width: 96px; height: 34px; padding: 0 15px; font-size: 13px; }
  .roomy:not(.row) { justify-content: flex-start; }
  .roomy:not(.row) .actions { margin-top: auto; }

  /* Its description goes under the title, clear of the icon, with the buttons beside both. */
  .roomy.row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-content: center; gap: 8px 24px; }
  .roomy.row:has(.description) { grid-template-rows: auto auto; }
  .roomy.row .description { grid-column: 1; max-width: 74ch; padding-left: calc(var(--icon) + 14px); }
  .roomy.row .actions { grid-row: 1 / -1; grid-column: 2; align-self: center; }

  @media (max-height: 1040px) {
    .roomy { gap: 12px; padding: 13px 18px; }
    .roomy.row { row-gap: 5px; }
    .description { line-height: 1.45; }
  }

  @media (min-width: 2200px) and (min-height: 1200px) {
    .roomy { --icon: 54px; gap: 18px; padding: 24px 26px; }
    .roomy .icon { border-radius: 14px; }
    .roomy .icon :global(svg) { width: 27px; height: 27px; }
    .roomy h3 { font-size: 18px; }
    .roomy .summary { font-size: 14px; }
    .description { font-size: 15px; }
    .roomy .actions :global(.btn) { min-width: 116px; height: 40px; padding: 0 19px; font-size: 14.5px; }
  }

  :global(:root.solid) .tile { box-shadow: none; }
</style>
