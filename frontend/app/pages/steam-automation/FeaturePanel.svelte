<script lang="ts">
  // The top of a feature: what is happening, what it does in plain words, and its controls.
  import type { Snippet } from "svelte";

  let { title, detail, active = false, children }: { title: string; detail: string; active?: boolean; children?: Snippet } = $props();
</script>

<section class="panel surface" class:active>
  <span class="light" aria-hidden="true"></span>
  <div class="words">
    <h2>{title}</h2>
    <p>{detail}</p>
  </div>
  {#if children}<div class="controls">{@render children()}</div>{/if}
</section>

<style>
  .panel { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 16px; padding: 14px 16px; }

  .light { flex: none; width: 10px; height: 10px; border-radius: 50%; background: var(--idle); }

  .active .light { background: var(--ok); }

  .words { flex: 1 1 300px; min-width: 0; }

  h2 { font-size: var(--fs-lg); font-weight: 700; }

  p { max-width: 124ch; margin-top: 2px; color: var(--text-2); font-size: var(--fs-md); line-height: 1.45; }

  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 16px; }
</style>
