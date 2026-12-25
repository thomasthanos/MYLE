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

<article class="tile surface {tone}" class:row class:roomy={roomy.current}>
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
  .tile { --icon: 34px; display: flex; flex-direction: column; justify-content: center; gap: 10px; min-width: 0; padding: 10px 12px; transition: border-color var(--dur-fast); }

  .tile:hover { border-color: rgb(255 255 255 / 0.12); }

  .tile.working { border-color: rgb(var(--accent-rgb) / 0.4); }

  .identity { display: flex; align-items: center; gap: 11px; min-width: 0; }

  .icon { display: grid; flex: none; place-items: center; width: var(--icon); height: var(--icon); border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); }

  .text { min-width: 0; }

  h3,
  .summary { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  h3 { font-size: var(--fs-md); line-height: 1.35; }

  .summary { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .working .summary { color: var(--text-1); }

  .ok .summary { color: var(--ok); }

  .warn .summary { color: var(--warn); }

  .error .summary { color: var(--danger); }

  .description { color: var(--text-2); font-size: var(--fs-md); line-height: 1.45; text-wrap: pretty; }

  .actions { display: flex; gap: 8px; }

  .tile:not(.row, .roomy) .actions > :global(*) { flex: 1; }

  .row { flex-direction: row; align-items: center; }

  .row .identity { flex: 1; }

  .row .actions { flex: none; }

  .tile:not(.roomy) .actions :global(.btn) { height: var(--btn-h-small); padding: 0 11px; font-size: var(--fs-sm); }

  .roomy { --icon: 42px; gap: 12px; padding: 14px 18px; }

  .roomy .icon { border-radius: var(--tile-radius); }

  .roomy .identity { gap: 14px; }

  .roomy h3 { font-size: var(--fs-lg); }

  .roomy .actions :global(.btn) { min-width: 92px; }

  .roomy:not(.row) { justify-content: flex-start; }

  .roomy:not(.row) .actions { margin-top: auto; }

  /* Its description goes under the title, clear of the icon, with the buttons beside both. */
  .roomy.row { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-content: center; gap: 5px 24px; }

  .roomy.row:has(.description) { grid-template-rows: auto auto; }

  .roomy.row .description { grid-column: 1; max-width: 74ch; padding-left: calc(var(--icon) + 14px); }

  .roomy.row .actions { grid-row: 1 / -1; grid-column: 2; align-self: center; }
</style>
