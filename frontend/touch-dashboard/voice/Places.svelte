<script lang="ts">
  /* Where you can go: your favourites, and the servers with all their channels. A star makes a channel a favourite. */
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Star from "@lucide/svelte/icons/star";
  import X from "@lucide/svelte/icons/x";
  import type { Channels } from "./channels.svelte";
  import type { Voice } from "./model";
  import Place from "./Place.svelte";

  let { channels, voice }: { channels: Channels; voice: Voice | null } = $props();
</script>

<!-- Every list begins at its top. -->
{#key channels.server?.id}
<section class="glass" aria-label="Channels" data-scrolls>
  {#if channels.server}
    <button class="btn back" aria-label="Back to all servers" onclick={() => channels.open(null)}><ChevronLeft size={24} /> <span>{channels.server.name}</span></button>
    {#each channels.places ?? [] as place (place.id)}
      <div class="line">
        <Place {place} {voice} onjoin={(moves) => channels.join(place, moves)} />
        <button class="btn square" class:primary={place.favourite} aria-pressed={place.favourite} aria-label={`${place.name}, a favourite`} onclick={() => channels.star(place, !place.favourite)}><Star size={22} fill={place.favourite ? "currentColor" : "none"} /></button>
      </div>
    {:else}
      <p>{channels.places ? "There are no voice channels for you on this server." : "One moment…"}</p>
    {/each}
  {:else}
    <h2>Favourites</h2>
    {#each channels.favourites as place (place.id)}
      <div class="line">
        <Place {place} {voice} onjoin={(moves) => channels.join(place, moves)} />
        {#if place.gone}<button class="btn square" aria-label={`Take ${place.name} away`} onclick={() => channels.star(place, false)}><X size={22} /></button>{/if}
      </div>
    {:else}
      <p>Open a server and tap the star beside a channel. Then it is one tap away, here and at home.</p>
    {/each}
    <h2>Servers</h2>
    {#each channels.servers as server (server.id)}
      <button class="btn server" onclick={() => channels.open(server)}><span>{server.name}</span> <ChevronRight size={22} /></button>
    {/each}
  {/if}
</section>
{/key}

<style>
  section { display: grid; grid-template-columns: minmax(0, 1fr); align-content: start; gap: 8px; min-width: 0; min-height: 0; padding: 12px; overflow-y: auto; overscroll-behavior: contain; }

  h2 { padding: 4px 6px 0; color: var(--text-2); font-size: var(--fs-md); }

  p { padding: 4px 6px 8px; color: var(--text-2); font-size: var(--fs-md); line-height: 1.35; }

  .line { display: flex; gap: 8px; min-width: 0; }

  .square { flex: none; width: var(--touch); height: auto; min-height: 64px; padding: 0; }

  .back { justify-content: flex-start; gap: 8px; padding: 0 12px; font-size: var(--fs-lg); }

  .server { justify-content: space-between; padding: 0 12px 0 16px; font-size: var(--fs-md); }

  .server :global(svg), .back :global(svg) { flex: none; }

  .btn span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
