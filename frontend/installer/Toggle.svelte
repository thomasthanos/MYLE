<script lang="ts">
  import type { Component, Snippet } from "svelte";

  let {
    checked = $bindable(false),
    label,
    hint,
    extra,
    disabled = false,
    icon: Icon,
  }: {
    checked?: boolean;
    label: string;
    hint?: string;
    /** In place of the hint: a small control of its own (a click on it does not flip the switch). */
    extra?: Snippet;
    disabled?: boolean;
    icon?: Component;
  } = $props();
</script>

<label class="toggle" class:disabled class:checked>
  {#if Icon}<span class="icon"><Icon size={16} strokeWidth={1.8} /></span>{/if}
  <span class="text">
    <span class="label">{label}</span>
    {#if extra}{@render extra()}{:else if hint}<span class="hint">{hint}</span>{/if}
  </span>
  <!-- The app's own switch (styles/controls.css), as in Settings. -->
  <input class="switch" type="checkbox" role="switch" bind:checked {disabled} />
</label>

<style>
  .toggle { display: flex; align-items: center; gap: 10px; min-width: 0; padding: 9px 11px 9px 12px; border: 1px solid var(--panel-border); border-radius: var(--tile-radius); background: var(--surface-fill); box-shadow: inset 0 1px 0 var(--edge); cursor: pointer; }

  .toggle:hover:not(.disabled) { background: linear-gradient(var(--hover), var(--hover)), var(--surface-fill); }

  .icon { display: grid; flex: none; color: var(--text-3); }

  .checked .icon { color: var(--text-1); }

  .toggle.disabled { opacity: 0.5; cursor: default; }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .label { font-size: var(--fs-md); font-weight: 600; line-height: 1.25; }

  .hint { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.3; }

  .switch:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
