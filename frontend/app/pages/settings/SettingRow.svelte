<script lang="ts">
  /* One line of the settings: what it is, a word about it, and its switch or its buttons. With a switch, the whole line presses it. */
  import type { Component, Snippet } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";

  interface Props {
    icon: Component<{ size?: number }>;
    title: string;
    detail?: string;
    busy?: boolean;
    checked?: boolean;
    disabled?: boolean;
    /** The search is after something else. */
    away?: boolean;
    /** With it, the line is a switch. */
    onchange?: (checked: boolean) => void;
    /** Buttons, at the right. */
    children?: Snippet;
  }

  let { icon: Icon, title, detail, busy = false, checked = false, disabled = false, away = false, onchange, children }: Props = $props();
</script>

<svelte:element this={onchange ? "label" : "div"} class="setting-row" class:away>
  <span class="mark" class:disabled aria-hidden="true">{#if busy}<LoaderCircle size={16} class="spin" />{:else}<Icon size={16} />{/if}</span>
  <span class="text" class:disabled>
    <strong>{title}</strong>
    {#if detail}<small>{detail}</small>{/if}
  </span>
  {#if onchange}
    <input type="checkbox" class="switch" {checked} {disabled} onchange={(event) => onchange(event.currentTarget.checked)} />
  {:else if children}
    <span class="actions">{@render children()}</span>
  {/if}
</svelte:element>

<style>
  .setting-row { position: relative; display: flex; align-items: center; gap: 12px; margin-inline: -6px; padding: 7px 6px; border-radius: var(--radius-sm); transition: opacity var(--dur-med); }

  label.setting-row { cursor: pointer; }

  label.setting-row:hover:not(:has(:disabled)) { background: var(--hover); }

  .away { opacity: 0.35; }

  /* A line between two of them. */
  :global(.setting-row) + .setting-row::before { content: ""; position: absolute; inset: 0 6px auto 40px; height: 1px; background: var(--line); }

  .mark { display: grid; flex: none; place-items: center; width: 22px; color: var(--text-3); }

  .text { display: grid; flex: 1; min-width: 0; overflow-wrap: anywhere; }

  .disabled { opacity: 0.55; }

  strong { font-size: var(--fs-md); line-height: 1.35; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.35; }

  .actions { display: flex; flex: none; gap: 6px; }
</style>
