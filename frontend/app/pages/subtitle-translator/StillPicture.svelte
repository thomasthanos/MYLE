<script lang="ts">
  /* A picture out of the video, with a Greek line in the chosen look. */
  import type { Snippet } from "svelte";
  import Film from "@lucide/svelte/icons/film";

  let { picture, loading, children }: { picture: string | null; loading: boolean; children?: Snippet } = $props();
</script>

<div class="still" class:loading aria-busy={loading}>
  {#if picture}<img src={picture} alt="The video with a Greek subtitle in the chosen style" draggable="false" />{:else}<span class="none" class:shimmer={loading}><Film size={30} strokeWidth={1.5} /></span>{/if}
  {@render children?.()}
</div>

<style>
  .still { position: relative; display: grid; aspect-ratio: 16 / 9; overflow: hidden; border-radius: var(--radius-md); background: #000; box-shadow: 0 0 0 1px var(--line); }

  .still > :global(*) { grid-area: 1 / 1; }

  img { width: 100%; height: 100%; min-height: 0; object-fit: contain; transition: opacity var(--dur-med); }

  .loading img { opacity: 0.72; }

  .none { display: grid; place-items: center; background: var(--well); color: var(--text-3); }
</style>
