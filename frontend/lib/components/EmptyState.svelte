<script lang="ts">
  /* What a list says when there is nothing in it, and what to do about it. */
  import type { Component, Snippet } from "svelte";

  interface Props {
    icon: Component<{ size?: number | string; strokeWidth?: number | string }>;
    title: string;
    children?: Snippet;
    actions?: Snippet;
  }

  let { icon: Icon, title, children, actions }: Props = $props();
</script>

<div class="empty">
  <span class="icon" aria-hidden="true"><Icon size={22} strokeWidth={1.8} /></span>
  <strong>{title}</strong>
  {#if children}<p>{@render children()}</p>{/if}
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
</div>

<style>
  .empty { display: grid; justify-items: center; align-content: center; gap: 8px; min-height: 220px; padding: 32px 20px; text-align: center; }

  .icon { display: grid; place-items: center; width: 52px; height: 52px; margin-bottom: 4px; border-radius: var(--radius-md); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-3); }

  strong { font-size: var(--fs-lg); }

  p { max-width: 44ch; color: var(--text-3); font-size: var(--fs-md); line-height: 1.5; text-wrap: balance; }

  .actions { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; margin-top: 8px; }
</style>
