<script lang="ts">
  /* The names and terms of a series, so that everybody is called the same in every episode. */
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import BookUser from "@lucide/svelte/icons/book-user";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { errorMessage } from "../../../lib/errors";

  type Name = { source: string; greek: string; own: boolean };
  const MOST = 60;
  let { onclose }: { onclose: () => void } = $props();
  let names = $state<Name[]>();
  let failed = $state("");
  let saving = $state(false);

  onMount(() => {
    void invoke<Name[]>("subtitle_translator_names").then((list) => (names = list), (failure) => (failed = errorMessage(failure)));
  });

  async function save() {
    if (!names || saving) return;
    saving = true;
    failed = "";
    try {
      await invoke("subtitle_translator_set_names", { names: $state.snapshot(names) });
      onclose();
    } catch (failure) { failed = errorMessage(failure); }
    saving = false;
  }
</script>

<Dialog title="Names" icon={BookUser} width={560} {onclose} busy={saving} onsubmit={save}>
  <p>So that everybody is called the same in every episode of this series. MYLE adds to the list as it translates. What you write here is never changed.</p>
  {#if names}
    <ul>
      {#each names as name, at (name)}
        <li>
          <input class="input" bind:value={name.source} placeholder="In the subtitles" aria-label="In the subtitles" spellcheck="false" />
          <input class="input" lang="el" bind:value={name.greek} placeholder="Στα ελληνικά" aria-label="In Greek" spellcheck="false" />
          <span class="own">{#if name.own}<Badge tone="info">Yours</Badge>{/if}</span>
          <button type="button" class="icon-btn" title="Remove" aria-label={"Remove " + (name.source || "this name")} onclick={() => names?.splice(at, 1)}><Trash2 size={14} /></button>
        </li>
      {:else}
        <li class="none">No names yet. They come with the first translation, or add your own.</li>
      {/each}
    </ul>
    <div><button type="button" class="btn small" disabled={names.length >= MOST} onclick={() => names?.push({ source: "", greek: "", own: true })}><Plus size={14} /> Add a name</button></div>
  {:else if !failed}
    <Skeleton shape="text" label="Reading the names" />
  {/if}
  {#if failed}<Banner tone="bad">{failed}</Banner>{/if}
  {#snippet actions()}
    <button type="button" class="btn" disabled={saving} onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={!names || saving}>Save</button>
  {/snippet}
</Dialog>

<style>
  ul { display: grid; gap: 6px; max-height: 46vh; margin: 0; padding: 0 2px; overflow-y: auto; list-style: none; }

  li { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 46px auto; align-items: center; gap: 8px; }

  .none { display: block; padding: 10px 0; color: var(--text-3); font-size: var(--fs-md); }

  .own { display: grid; justify-items: center; }
</style>
