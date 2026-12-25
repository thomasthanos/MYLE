<script lang="ts">
  /* What was changed, the last first, and the way back. */
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import { formatDate, formatRelative } from "../../../lib/format";
  import { health } from "./health.svelte";
  import { MODULES } from "./health-model";

  let { disabled, query }: { disabled: boolean; query: string } = $props();

  const FIRST = 60;
  let all = $state(false);
  const found = $derived(health.restore.filter((entry) => entry.title.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())));
  const rows = $derived(all ? found : found.slice(0, FIRST));
  const place = (module: string) => MODULES.find((m) => m.id === module)?.title ?? module;
</script>

<section class="surface" aria-labelledby="health-history">
  <header><h3 id="health-history">History</h3><p>Files wait in the Recycle Bin. Everything else can be put back from here</p></header>
  <ul>
    {#each rows as entry (entry.id)}
      <li>
        <span class="text"><strong>{entry.title}</strong><small title={formatDate(entry.at)}>{place(entry.module)} · {formatRelative(entry.at)}</small></span>
        {#if entry.undo.kind === "recycled"}<span class="bin">In the Recycle Bin</span>
        {:else}<button type="button" class="btn small" {disabled} onclick={() => health.undo(entry)}><RotateCcw size={13} /> Put back</button>{/if}
      </li>
    {:else}<li class="bin">Nothing here goes by that name.</li>{/each}
  </ul>
  {#if rows.length < found.length}<button type="button" class="btn ghost rest" onclick={() => (all = true)}>Show the other {found.length - rows.length}</button>{/if}
</section>

<style>
  section { flex: none; }

  header { display: flex; flex-wrap: wrap; align-items: center; gap: 0 12px; min-height: 44px; padding: 6px 14px; border-bottom: 1px solid var(--line); }

  h3 { font-size: var(--fs-md); font-weight: 700; }

  p,
  small,
  .bin { color: var(--text-3); font-size: var(--fs-sm); }

  ul { margin: 0; padding: 0; list-style: none; }

  li { display: flex; align-items: center; gap: 14px; min-height: 52px; padding: 7px 14px; }

  li + li { border-top: 1px solid var(--line); }

  .text { display: grid; flex: 1; min-width: 0; overflow-wrap: anywhere; }

  strong { font-size: var(--fs-md); line-height: 1.4; }

  .bin { flex: none; }

  .rest { width: calc(100% - 16px); margin: 4px 8px 8px; }
</style>
