<script lang="ts">
  /* A profile's name, and the games that bring it up by themselves. */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Plus from "@lucide/svelte/icons/plus";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { MOST, type Game, type Profile } from "../../../touch-dashboard/widgets";

  let { profile, fresh, onsave, ondelete, onclose }: {
    profile: Profile;
    /** It is not there yet. */
    fresh: boolean;
    onsave: (profile: Profile) => void;
    /** Not for the last one. */
    ondelete?: () => void;
    onclose: () => void;
  } = $props();

  const SHOWN = 6, MOST_GAMES = 10;
  // svelte-ignore state_referenced_locally
  let name = $state(profile.name), when = $state.raw(profile.when);
  let games = $state.raw<{ running: Game[]; steam: Game[] }>();
  let search = $state("");
  let error = $state("");
  const same = (one: Game, other: Game) => (one.steam ? one.steam === other.steam : !!one.program && one.program.toLowerCase() === other.program?.toLowerCase());
  /** What runs now stands first. */
  const found = $derived([...(games?.running ?? []).map((game) => ({ game, runs: true })), ...(games?.steam ?? []).filter((game) => !games?.running.some((one) => same(one, game))).map((game) => ({ game, runs: false }))]
    .filter(({ game }) => game.name.toLowerCase().includes(search.trim().toLowerCase()) && !when.some((one) => same(one, game))));

  onMount(async () => {
    try {
      games = await invoke("touch_dashboard_games");
    } catch (failure) {
      error = errorMessage(failure);
    }
  });
</script>

<Dialog title={fresh ? "New profile" : "Change the profile"} icon={SlidersHorizontal} width={520} {onclose} onsubmit={() => { if (name.trim()) onsave({ ...profile, name: name.trim(), when }); }}>
  <label><span>Name</span><input class="input" bind:value={name} maxlength={MOST.name} autocomplete="off" spellcheck="false" data-autofocus /></label>
  <h3>It comes up by itself with</h3>
  {#if when.length}
    <ul class="chosen">
      {#each when as game (game.steam ?? game.program)}<li class="chip">{game.name}<button type="button" aria-label={`Without ${game.name}`} onclick={() => { when = when.filter((one) => one !== game); }}><X size={14} /></button></li>{/each}
    </ul>
  {:else}
    <p>No game yet: it is there when you choose it.</p>
  {/if}
  <SearchField bind:value={search} label="Find a game or an open program" />
  <ul class="found">
    {#each found.slice(0, SHOWN) as { game, runs } (game.steam ?? game.program)}
      <li><button type="button" class="btn small" disabled={when.length >= MOST_GAMES} onclick={() => { when = [...when, game]; }}><Plus size={15} /> <span>{game.name}</span> {#if runs}<small>open now</small>{/if}</button></li>
    {:else}
      <li><p>{games ? "Nothing like that. A game from another shop is here while it runs." : "Looking for your games…"}</p></li>
    {/each}
  </ul>
  {#if found.length > SHOWN}<p>{found.length - SHOWN} more. Type a part of the name.</p>{/if}
  {#if fresh}<p>It begins with the layout that is shown now.</p>{/if}
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}
    {#if ondelete}<button type="button" class="btn danger delete" onclick={ondelete}>Delete…</button>{/if}
    <button type="button" class="btn" onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={!name.trim()}>Save</button>
  {/snippet}
</Dialog>

<style>
  label { display: grid; gap: 5px; font-size: var(--fs-sm); }

  h3 { font-size: var(--fs-md); }

  p { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.5; }

  ul { margin: 0; padding: 0; list-style: none; }

  .chosen { display: flex; flex-wrap: wrap; gap: 6px; }

  .chip button { display: grid; place-items: center; width: 20px; height: 20px; margin-right: -6px; padding: 0; border: 0; border-radius: 50%; background: none; color: inherit; cursor: pointer; }

  .chip button:hover { background: var(--hover); }

  .found { display: grid; gap: 5px; min-height: 212px; align-content: start; }

  .found .btn { justify-content: flex-start; width: 100%; }

  .found span { overflow: hidden; text-overflow: ellipsis; }

  small { margin-left: auto; color: var(--text-3); font-weight: 400; }

  .delete { margin-right: auto; }
</style>
