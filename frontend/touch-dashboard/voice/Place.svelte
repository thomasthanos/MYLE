<script lang="ts">
  /* A voice channel: one tap, and you are in it. */
  import Users from "@lucide/svelte/icons/users";
  import { hint, type Place, type Voice } from "./model";

  let { place, voice, onjoin }: { place: Place; voice: Voice | null; onjoin: (moves: boolean) => void } = $props();

  const here = $derived(voice?.channelId === place.id);
  const says = $derived(hint(place, voice));
  /** Something else is worth more just now than how many are there. */
  const busy = $derived(here || voice?.going === place.id || voice?.stuck?.channel === place.id);
</script>

<button class="btn" class:primary={here} class:gone={place.gone} aria-current={here || undefined} disabled={place.gone} onclick={() => { if (!here && voice?.going !== place.id) onjoin(!!voice?.channel); }}>
  <b>{place.name}</b>
  <small>{#if place.count && !busy}<span><Users size={16} /> {place.count}{place.limit ? `/${place.limit}` : ""}</span>{/if}{says}</small>
</button>

<style>
  .btn { display: grid; grid-template-columns: minmax(0, 1fr); align-content: center; justify-items: start; gap: 0; width: 100%; height: auto; min-height: 64px; padding: 6px 14px; text-align: start; }

  .gone { opacity: 0.6; }

  b, small { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  b { font-size: var(--fs-lg); line-height: 1.25; }

  small { min-height: 1.25em; font-size: var(--fs-sm); font-weight: 400; line-height: 1.25; opacity: 0.8; }

  small span { margin-right: 8px; font-weight: 700; font-variant-numeric: tabular-nums; }

  small :global(svg) { vertical-align: -2px; }
</style>
