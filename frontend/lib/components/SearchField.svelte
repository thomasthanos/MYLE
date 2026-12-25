<script lang="ts">
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";

  interface Props {
    value: string;
    label: string;
    placeholder?: string;
    /** The search of the whole page: Ctrl+F and "/" come here from anywhere on it. */
    main?: boolean;
    /** The keys that come here, shown while it is empty. */
    keys?: string[];
    disabled?: boolean;
    /** The field itself, to give it the keyboard from outside. */
    input?: HTMLInputElement;
    onkeydown?: (event: KeyboardEvent) => void;
  }

  let { value = $bindable(""), label, placeholder = label, main = false, keys = main ? ["Ctrl", "F"] : undefined, disabled = false, input = $bindable(), onkeydown }: Props = $props();

  function fromAnywhere(event: KeyboardEvent) {
    if (!main || event.defaultPrevented || event.altKey || event.shiftKey || !input?.checkVisibility() || document.querySelector('[aria-modal="true"]')) return;
    const ctrl = event.ctrlKey || event.metaKey;
    const typing = event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable]");
    if (ctrl ? event.key.toLowerCase() !== "f" : event.key !== "/" || typing) return;
    event.preventDefault();
    input.focus();
    input.select();
  }

  function onkey(event: KeyboardEvent) {
    onkeydown?.(event);
    if (event.key !== "Escape" || event.defaultPrevented) return;
    // First the words go, then the field is left: a dialog around it closes with the next press.
    if (value) {
      event.preventDefault();
      event.stopPropagation();
      value = "";
    } else if (main) input?.blur();
  }

  function clear() {
    value = "";
    input?.focus();
  }
</script>

<svelte:window onkeydown={fromAnywhere} />

<label class="search" class:disabled>
  <Search size={15} aria-hidden="true" />
  <input type="text" role="searchbox" aria-label={label} {placeholder} {disabled} spellcheck="false" autocomplete="off" bind:value bind:this={input} onkeydown={onkey} />
  {#if value}
    <button type="button" class="clear" title="Clear" aria-label="Clear the search" {disabled} onclick={clear}><X size={14} /></button>
  {:else if keys}
    <span class="keys" aria-hidden="true">{#each keys as key (key)}<kbd>{key}</kbd>{/each}</span>
  {/if}
</label>

<style>
  .search { display: flex; flex: 1; align-items: center; gap: 10px; min-width: 0; height: var(--field-h); padding: 0 8px 0 13px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); background: var(--input-fill); box-shadow: var(--sunk); color: var(--text-3); cursor: text; transition: border-color var(--dur-fast), box-shadow var(--dur-fast); }

  .search:focus-within { border-color: rgb(var(--accent-rgb) / 0.8); box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.12); }

  .search > :global(svg) { flex: none; }

  .disabled { opacity: 0.55; cursor: not-allowed; }

  input { flex: 1; min-width: 0; padding: 0; border: 0; outline: none; background: none; color: var(--text-1); font: inherit; font-size: var(--fs-md); }

  input::placeholder { color: var(--text-3); }

  .clear { display: grid; place-items: center; flex: none; width: 24px; height: 24px; border-radius: var(--radius-xs); color: var(--text-3); }

  .clear:hover { background: var(--hover); color: var(--text-1); }

  .keys { display: flex; flex: none; gap: 3px; }
</style>
