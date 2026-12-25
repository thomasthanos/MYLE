<script lang="ts">
  /* A dialog over the window. The keyboard stays in it, Esc and the cross close it, and the focus goes back to what opened it. */
  import type { Component, Snippet } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, scale } from "svelte/transition";
  import X from "@lucide/svelte/icons/x";
  import { dialogFocus } from "../dialog-focus";
  import { portal } from "../portal";

  interface Props {
    title: string;
    onclose: () => void;
    icon?: Component<{ size?: number | string; strokeWidth?: number | string }>;
    /** Something runs: it cannot be closed meanwhile. */
    busy?: boolean;
    width?: number;
    /** For a body whose parts scroll by themselves: how tall it is (or the window), and no padding of its own. */
    height?: number;
    /** Makes it a form: Enter in a field does the main button's work. */
    onsubmit?: () => void;
    children: Snippet;
    /** The buttons, at the bottom right. */
    actions?: Snippet;
  }

  let { title, onclose, icon: Icon, busy = false, width = 440, height, onsubmit, children, actions }: Props = $props();
  const uid = $props.id();

  const close = () => !busy && onclose();

  /** The field marked for it has the keyboard first, else the dialog itself. */
  function focus(element: HTMLElement) {
    const release = dialogFocus(element);
    element.querySelector<HTMLElement>("[data-autofocus]")?.focus({ preventScroll: true });
    return release;
  }

  /** Over other dialogs: only the last one opened hears Esc. */
  function onKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    const open = document.querySelectorAll("[data-dialog]");
    if (open[open.length - 1]?.id !== uid) return;
    event.preventDefault();
    close();
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#snippet content()}
  <header>
    {#if Icon}<span class="icon" aria-hidden="true"><Icon size={17} strokeWidth={1.9} /></span>{/if}
    <h2 id="{uid}-title">{title}</h2>
    <button type="button" class="icon-btn" title="Close" aria-label="Close" disabled={busy} onclick={close}><X size={16} /></button>
  </header>
  <div class="body" class:fills={height}>{@render children()}</div>
  {#if actions}<footer>{@render actions()}</footer>{/if}
{/snippet}

<div class="backdrop" role="presentation" transition:fade={{ duration: 140 }} {@attach portal}>
  <div
    class="dialog glass glass--3"
    id={uid}
    data-dialog
    role="dialog"
    aria-modal="true"
    aria-labelledby="{uid}-title"
    aria-busy={busy}
    tabindex="-1"
    style:width="min({width}px, 100%)"
    style:height={height && `min(${height}px, calc(var(--modal-viewport-height) - 48px))`}
    transition:scale={{ start: 0.97, duration: 180, easing: cubicOut }}
    {@attach focus}
  >
    {#if onsubmit}
      <form onsubmit={(event) => { event.preventDefault(); if (!busy) onsubmit(); }}>{@render content()}</form>
    {:else}
      {@render content()}
    {/if}
  </div>
</div>

<style>
  /* Nothing to press at the moment. */
  footer:not(:has(button)) { display: none; }

  .backdrop { position: fixed; inset: 0; z-index: 91; display: grid; place-items: center; padding: 24px; background: var(--scrim); }

  .dialog { max-height: calc(var(--modal-viewport-height) - 48px); border-radius: var(--radius-lg); outline: none; }

  .dialog,
  form { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; min-height: 0; }

  .dialog:has(> form) { grid-template-rows: minmax(0, 1fr); }

  header { display: flex; align-items: center; gap: 10px; padding: 16px 14px 0 20px; }

  .icon { display: grid; place-items: center; flex: none; width: 32px; height: 32px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  h2 { flex: 1; min-width: 0; font-size: var(--fs-xl); overflow-wrap: anywhere; }

  .body { display: grid; align-content: start; gap: 12px; min-height: 0; padding: 12px 20px 20px; overflow-y: auto; }

  .fills { padding: 14px 0 0; overflow: hidden; grid-template-rows: minmax(0, 1fr); align-content: stretch; }

  .body > :global(p) { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  footer { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; padding: 12px 20px 16px; border-top: 1px solid var(--line); }
</style>
