<script lang="ts">
  // Repositories found in a folder: pick the ones to add.
  import { untrack } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Badge from "../../../lib/components/Badge.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { messageOf, type FoundRepo } from "./api";
  import { githubReleases as gr } from "./state.svelte";

  let { found, onclose }: { found: FoundRepo[]; onclose: () => void } = $props();

  let picked = $state<string[]>(untrack(() => found.filter((r) => !r.known).map((r) => r.path)));
  let working = $state(false);
  const fresh = $derived(found.filter((r) => !r.known));

  async function add() {
    if (!picked.length) return;
    working = true;
    try {
      await gr.addRepos(picked);
      onclose();
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      working = false;
    }
  }

  function toggle(path: string) {
    picked = picked.includes(path) ? picked.filter((p) => p !== path) : [...picked, path];
  }
</script>

<Dialog title="{found.length} {found.length === 1 ? 'repository' : 'repositories'} found" width={560} busy={working} {onclose} onsubmit={() => void add()}>
  <div class="pick">
    <span>{picked.length} picked</span>
    <button type="button" class="btn small" onclick={() => (picked = fresh.map((r) => r.path))}>All new</button>
    <button type="button" class="btn small" disabled={!picked.length} onclick={() => (picked = [])}>None</button>
  </div>
  <ul>
    {#each found as repo (repo.path)}
      <li>
        <label class:known={repo.known}>
          <input type="checkbox" class="check" disabled={repo.known} checked={repo.known || picked.includes(repo.path)} onchange={() => toggle(repo.path)} />
          <span class="text">
            <strong>{repo.name}</strong>
            <small title={repo.path}>{repo.path}</small>
            {#if repo.apps.length}<span class="apps">{repo.apps.length} apps: {repo.apps.join(", ")}</span>{/if}
          </span>
          {#if repo.known}<Badge>Already added</Badge>{/if}
        </label>
      </li>
    {/each}
  </ul>
  {#snippet actions()}
    <button type="button" class="btn" onclick={onclose} disabled={working}>Cancel</button>
    <button type="submit" class="btn primary" disabled={working || !picked.length}>{#if working}<LoaderCircle size={14} class="spin" />{/if} Add {picked.length || ""}</button>
  {/snippet}
</Dialog>

<style>
  .pick { display: flex; align-items: center; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); }

  .pick span { flex: 1; }

  ul { display: grid; gap: 2px; margin: 0; padding: 6px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  label { display: flex; align-items: center; gap: 12px; padding: 8px 10px; border-radius: var(--radius-sm); }

  label:not(.known):hover { background: var(--hover); }

  .known .text { opacity: 0.55; }

  .text { display: grid; flex: 1; min-width: 0; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  small { overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .apps { color: var(--text-2); font-size: var(--fs-sm); }
</style>
