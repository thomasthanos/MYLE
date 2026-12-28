<script lang="ts">
  /* Moves entries to another vault: a shared one, or back to the user's own. */
  import { untrack } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Lock from "@lucide/svelte/icons/lock";
  import Users from "@lucide/svelte/icons/users";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { moveWarning, whoIsIn } from "./shared";
  import { passwords as p, sayError } from "./state.svelte";

  let { ids, onclose }: { ids: string[]; onclose: () => void } = $props();

  const moving = untrack(() => p.entries.filter((entry) => ids.includes(entry.id)));
  /** Where they can go: not where all of them are already. */
  const places = $derived([
    ...(moving.some((entry) => entry.vault) ? [{ id: "", name: "Only mine", about: "Your own vault" }] : []),
    ...p.open.filter((space) => moving.some((entry) => entry.vault !== space.id)).map((space) => ({ id: space.id, name: space.name, about: whoIsIn(space) })),
  ]);
  /** From a vault the user may only look at, nothing is taken away. */
  const onlyCopy = moving.some((entry) => !p.mayChange(entry));
  let to = $state<string | null>(untrack(() => (places.length === 1 ? places[0].id : null)));
  let copy = $state(onlyCopy);
  let working = $state(false);
  const warning = $derived(to ? moveWarning(moving) : null);
  const what = moving.length === 1 ? `“${moving[0].title}”` : p.countOf(moving);

  async function submit() {
    if (working || to === null) return;
    working = true;
    try {
      const count = await p.moveVault(ids, to || null, copy);
      if (count) {
        const name = to ? `“${places.find((place) => place.id === to)?.name ?? p.spaces.find((space) => space.id === to)?.name}”` : "your own vault";
        toast.success(`${what} ${moving.length === 1 ? "is" : "are"} in ${name}${copy ? " too" : ""} now.`);
      }
      onclose();
    } catch (error) {
      sayError(error);
    } finally {
      working = false;
    }
  }
</script>

<Dialog title="{onlyCopy ? 'Copy' : 'Move'} {what}" icon={Users} busy={working} onsubmit={submit} {onclose}>
  {#if places.length}
    <div class="places" role="radiogroup" aria-label="Where to">
      {#each places as place (place.id)}
        <label class:active={to === place.id}>
          <input type="radio" name="vault" value={place.id} bind:group={to} />
          {#if place.id}<Users size={16} />{:else}<Lock size={16} />{/if}
          <span><strong>{place.name}</strong><small>{place.about}</small></span>
        </label>
      {/each}
    </div>
    {#if !onlyCopy}<label class="keep"><input type="checkbox" class="check" bind:checked={copy} /> Keep it where it is as well</label>{/if}
    {#if warning}<Banner tone="warn" title="More than what is seen">{warning}</Banner>{/if}
  {:else}
    <p>There is no other vault it could go to. Make a shared one first.</p>
  {/if}
  {#snippet actions()}
    <button type="button" class="btn" disabled={working} onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={working || to === null}>{#if working}<LoaderCircle size={14} class="spin" />{/if} {copy ? "Copy" : "Move"}</button>
  {/snippet}
</Dialog>

<style>
  p { color: var(--text-2); }

  .places { display: grid; gap: 8px; }

  .places label { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border: 1px solid var(--line); border-radius: var(--radius-sm); cursor: pointer; }

  .places label.active { border-color: rgb(var(--accent-rgb) / 0.5); background: rgb(var(--accent-rgb) / 0.08); }

  .places span { display: grid; min-width: 0; }

  .places strong { overflow-wrap: anywhere; }

  small { color: var(--text-3); font-size: var(--fs-sm); }

  .keep { display: flex; align-items: center; gap: 10px; color: var(--text-2); font-size: var(--fs-md); cursor: pointer; }
</style>
