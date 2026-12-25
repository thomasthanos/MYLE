<script lang="ts">
  /* Something the page keeps folded away: its name, and what is under it once it is pressed. */
  import type { Snippet } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { slide } from "svelte/transition";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  interface Props {
    title: string;
    /** Beside the name: how many there are, or how it stands. */
    note?: string;
    open?: boolean;
    children: Snippet;
  }

  let { title, note, open = $bindable(false), children }: Props = $props();
  const uid = $props.id();
  const still = matchMedia("(prefers-reduced-motion: reduce)");
</script>

<section class="disclosure">
  <button type="button" aria-expanded={open} aria-controls="{uid}-content" onclick={() => (open = !open)}>
    <span class="chevron" class:open aria-hidden="true"><ChevronRight size={15} /></span>
    <strong>{title}</strong>
    {#if note}<span class="note">{note}</span>{/if}
  </button>
  {#if open}
    <div id="{uid}-content" class="content" transition:slide={{ duration: still.matches ? 0 : 200, easing: cubicOut }}>{@render children()}</div>
  {/if}
</section>

<style>
  button { display: flex; align-items: center; gap: 8px; width: 100%; min-height: 34px; padding: 5px 8px 5px 6px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-md); text-align: left; transition: background var(--dur-fast), color var(--dur-fast); }

  button:hover { background: var(--hover); color: var(--text-1); }

  .chevron { display: grid; flex: none; transition: rotate var(--dur-med) var(--ease-out); }

  .chevron.open { rotate: 90deg; }

  .note { margin-left: auto; color: var(--text-3); font-size: var(--fs-sm); }

  .content { padding: 6px 0 4px; }
</style>
