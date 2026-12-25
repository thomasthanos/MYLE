<script module lang="ts">
  /** The outline of what is coming: cards, a list beside its details, rows of settings, the board of the Settings page, a plain list, or lines of text. */
  export type SkeletonShape = "cards" | "panes" | "settings" | "board" | "list" | "text";
</script>

<script lang="ts">
  let { shape = "list", count = shape === "cards" ? 6 : 5, label = "Loading" }: { shape?: SkeletonShape; count?: number; label?: string } = $props();
  const rows = $derived(Array.from({ length: count }, (_, index) => index));
</script>

{#snippet row(index: number)}
  <div class="row">
    <i class="tile"></i>
    <span><i class="line" style:width="{46 - (index % 3) * 8}%"></i><i class="line thin" style:width="{70 - (index % 4) * 11}%"></i></span>
  </div>
{/snippet}

<!-- It waits a moment before it shows: most pages are there sooner, and nothing flashes. -->
<div class="skeleton {shape}" role="status" aria-label={label}>
  {#if shape === "cards"}
    {#each rows as index (index)}
      <div class="card">{@render row(index)}<i class="line thin" style:width="86%"></i></div>
    {/each}
  {:else if shape === "panes"}
    <div class="card list">{#each rows as index (index)}{@render row(index)}{/each}</div>
    <div class="card details"><i class="line title"></i><i class="line thin" style:width="72%"></i><i class="block"></i></div>
  {:else if shape === "settings"}
    {#each [0, 1] as column (column)}
      <div class="column">
        {#each [3, 2] as size, index (index)}
          <i class="line heading"></i>
          <div class="card list">{#each rows.slice(0, size + column) as line (line)}{@render row(line)}{/each}</div>
        {/each}
      </div>
    {/each}
  {:else if shape === "board"}
    <div class="column">
      <div class="card"><i class="block"></i>{@render row(0)}</div>
      <div class="card list">{#each rows as index (index)}{@render row(index)}{/each}</div>
    </div>
    <div class="column">
      <div class="card">{@render row(1)}<i class="block tall"></i></div>
      <div class="pair">{#each [3, 2] as size (size)}<div class="card list">{#each rows.slice(0, size) as index (index)}{@render row(index)}{/each}</div>{/each}</div>
    </div>
  {:else if shape === "text"}
    {#each rows as index (index)}<i class="line" style:width="{[38, 92, 84, 88, 60][index % 5]}%"></i>{/each}
  {:else}
    {#each rows as index (index)}{@render row(index)}{/each}
  {/if}
</div>

<style>
  .skeleton { --bone: color-mix(in srgb, var(--text-1) 9%, transparent); display: grid; gap: 12px; min-width: 0; animation: appear 180ms var(--ease-out) 120ms both; }

  /* A page with a fixed number of columns says so in --cols, and its cards come where these were. */
  .cards { grid-template-columns: repeat(var(--cols, auto-fill), minmax(min(100%, 250px), 1fr)); }

  .panes { flex: 1; grid-template-columns: minmax(180px, 1fr) minmax(0, 1.7fr); min-height: 260px; }

  .settings { grid-template-columns: repeat(auto-fit, minmax(min(100%, 380px), 1fr)); gap: 20px; }

  .board { grid-template-columns: minmax(0, 0.92fr) minmax(0, 2.2fr); }

  @media (max-width: 1100px) { .board { grid-template-columns: minmax(0, 1fr); } }

  .column { display: grid; align-content: start; gap: 12px; }

  .pair { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }

  .card { display: grid; align-content: start; gap: 12px; padding: 14px; border: 1px solid var(--glass-border); border-radius: var(--radius-md); background: var(--surface-fill); }

  .row { display: flex; align-items: center; gap: 12px; min-height: 40px; }

  .row span { display: grid; flex: 1; gap: 8px; min-width: 0; }

  i { display: block; border-radius: var(--radius-xs); background: var(--bone); }

  .tile { flex: none; width: 34px; height: 34px; border-radius: var(--radius-sm); }

  .line { max-width: 100%; height: 11px; }

  .thin { height: 8px; }

  .title { width: 44%; height: 18px; }

  .heading { width: 120px; margin-top: 6px; }

  .block { height: 150px; border-radius: var(--radius-sm); }

  .tall { height: max(150px, 33vh); }

  @media (prefers-reduced-motion: no-preference) {
    i { animation: breathe 1.1s var(--ease-in-out) 300ms infinite alternate; }
  }

  @keyframes appear { from { opacity: 0; } }

  @keyframes breathe { to { opacity: 0.45; } }
</style>
