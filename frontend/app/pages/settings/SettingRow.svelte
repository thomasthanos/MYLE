<script lang="ts">
  /* One line of the settings: what it is, a word about it, and its switch or its buttons. With a switch, the whole line presses it. */
  import type { Component, Snippet } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";

  interface Props {
    icon: Component<{ size?: number }>;
    title: string;
    detail?: string;
    /** The detail says what is wrong. */
    problem?: boolean;
    busy?: boolean;
    checked?: boolean;
    disabled?: boolean;
    /** With it, the line is a switch. */
    onchange?: (checked: boolean) => void;
    /** Buttons, at the right. */
    children?: Snippet;
    below?: Snippet;
  }

  let { icon: Icon, title, detail, problem = false, busy = false, checked = false, disabled = false, onchange, children, below }: Props = $props();
</script>

<svelte:element this={onchange ? "label" : "div"} class="setting-row">
  <span class="tile" aria-hidden="true">{#if busy}<LoaderCircle size={15} class="spin" />{:else}<Icon size={15} />{/if}</span>
  <span class="text" class:disabled>
    <strong>{title}</strong>
    {#if detail}<small class:problem>{detail}</small>{/if}
  </span>
  {#if onchange}
    <input type="checkbox" class="switch" {checked} {disabled} onchange={(event) => onchange(event.currentTarget.checked)} />
  {:else if children}
    <span class="actions">{@render children()}</span>
  {/if}
  {#if below}<div class="below">{@render below()}</div>{/if}
</svelte:element>

<style>
  .setting-row { position: relative; display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding: 10px 12px; border-radius: var(--radius-sm); }

  label.setting-row { cursor: pointer; }

  label.setting-row:hover:not(:has(:disabled)) { background: var(--hover); }

  /* A line between two of them. */
  :global(.setting-row) + .setting-row::before { content: ""; position: absolute; inset: 0 12px auto 56px; height: 1px; background: var(--line); }

  .tile { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .text { display: grid; flex: 1 1 150px; min-width: 0; overflow-wrap: anywhere; }

  .text.disabled { opacity: 0.6; }

  strong { font-size: var(--fs-md); }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .problem { color: var(--warn); }

  .actions { display: flex; flex-wrap: wrap; gap: 6px; }

  .below { flex-basis: 100%; padding: 2px 0 4px 44px; }
</style>
