<script lang="ts">
  /* Somebody's picture, or the first letter of their name. */
  import { initial } from "./model";

  let { name, picture, speaking = false }: { name: string; picture: string | null; speaking?: boolean } = $props();

  /** An address that did not work is not tried again. */
  let broken = $state<string | null>(null);
</script>

<span class="face" class:speaking aria-hidden="true">
  {#if picture && picture !== broken}<img src={picture} alt="" draggable="false" onerror={() => { broken = picture; }} />{:else}{initial(name)}{/if}
</span>

<style>
  .face { display: grid; flex: none; place-items: center; width: var(--face, 64px); aspect-ratio: 1; border-radius: 50%; background: var(--btn-fill); box-shadow: var(--btn-sheen); color: var(--text-1); font-size: max(16px, calc(var(--face, 64px) * 0.42)); font-weight: 700; line-height: 1; }

  img { width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }

  .speaking { box-shadow: 0 0 0 var(--ring, 4px) var(--ok); }
</style>
