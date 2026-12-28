<script lang="ts">
  /* What was deleted here or on another device in the last 30 days. */
  import { onMount } from "svelte";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import { ago } from "../../../lib/format";
  import type { DeletedEntry } from "./api";
  import EntryIcon from "./EntryIcon.svelte";
  import { isLogin, kindOf } from "./kinds";
  import { passwords as p } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";

  onMount(() => void p.loadDeleted());

  const list = $derived(p.deleted ?? []);
  function left(entry: DeletedEntry) {
    const days = Math.max(1, Math.ceil((entry.goneAt - Date.now() / 1000) / 86_400));
    return `${days} ${days === 1 ? "day" : "days"} left`;
  }
</script>

<SubScreen title="Recently deleted" subtitle="What you deleted, here or on another device. Each goes for good after 30 days.">
  {#snippet actions()}
    {#if list.length > 1}<button class="btn" onclick={() => p.restore(list.map((entry) => entry.id))}><RotateCcw size={14} /> Bring all back</button>{/if}
    {#if list.length}<button class="btn" onclick={() => p.forgetDeleted(null)}><Trash2 size={14} /> Empty now…</button>{/if}
  {/snippet}

  {#if list.length}
    <ul class="glass">
      {#each list as entry (entry.id)}
        <li>
          <EntryIcon {entry} size={34} />
          <span class="text"><strong>{entry.title}</strong><small class:kind={!isLogin(entry)}>{isLogin(entry) ? entry.username || "No user name" : kindOf(entry.kind).one}</small></span>
          <span class="when">Deleted {ago(entry.deletedAt)} · {left(entry)}</span>
          <button class="btn small" onclick={() => p.restore([entry.id])}><RotateCcw size={13} /> Bring back</button>
          <button class="icon-btn" title="Delete for good" aria-label="Delete {entry.title} for good" onclick={() => p.forgetDeleted([entry.id])}><Trash2 size={15} /></button>
        </li>
      {/each}
    </ul>
  {:else if p.deleted}
    <EmptyState icon={Trash2} title="Nothing was deleted lately">What you delete stays here for 30 days, encrypted, in case you want it back.</EmptyState>
  {/if}
</SubScreen>

<style>
  ul { display: grid; margin: 0; padding: 6px; list-style: none; }

  li { display: flex; align-items: center; gap: 12px; min-width: 0; padding: 8px 8px 8px 10px; border-radius: var(--radius-sm); }

  li:hover { background: var(--hover); }

  .text { display: grid; flex: 1; min-width: 0; }

  .text > * { overflow: hidden; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }

  .text strong { font-size: var(--fs-md); }

  .text small,
  .when { color: var(--text-3); font-size: var(--fs-sm); }

  .kind::first-letter { text-transform: uppercase; }

  .when { flex: none; }

  @media (max-width: 640px) {
    li { flex-wrap: wrap; }
    .text { flex-basis: calc(100% - 60px); }
    .when { flex: 1; padding-left: 46px; }
  }
</style>
