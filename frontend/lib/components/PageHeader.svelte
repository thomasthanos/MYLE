<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    subtitle?: string;
    /** At the right: how things stand (`.page-status`), and what the whole page can do. */
    children?: Snippet;
  }

  let { title, subtitle = "", children }: Props = $props();
</script>

<header class="page-header">
  <div class="words">
    <h1>{title}</h1>
    {#if subtitle}<p>{subtitle}</p>{/if}
  </div>
  {#if children}<div class="side">{@render children()}</div>{/if}
</header>

<style>
  .page-header { display: flex; flex: none; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 20px; margin-bottom: 18px; }

  .words { min-width: 0; }

  p { max-width: 110ch; margin-top: 3px; color: var(--text-2); font-size: var(--fs-md); line-height: 1.45; text-wrap: pretty; }

  .side { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; min-width: 0; margin-left: auto; }

  @media (max-width: 700px) {
    .side { margin-left: 0; }
  }
</style>
