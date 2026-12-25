<script lang="ts">
  /* Which folder a login is in: one of those there are, a new one, or none. */
  import Check from "@lucide/svelte/icons/check";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Popover from "../../../lib/components/Popover.svelte";
  import { passwords as p } from "./state.svelte";

  let { value = $bindable(""), label = "Folder", onpick }: { value: string; label?: string; onpick?: (folder: string) => void } = $props();

  let open = $state(false);
  let at = $state(-1);
  let input = $state<HTMLInputElement>();
  const uid = $props.id();

  const typed = $derived(value.trim());
  /** Those with what was typed in them; all of them for one that is there already. */
  const known = $derived(
    p.folders.includes(typed) ? p.folders : p.folders.filter((folder) => folder.toLowerCase().includes(typed.toLowerCase())),
  );
  const isNew = $derived(!!typed && !p.folders.some((folder) => folder.toLowerCase() === typed.toLowerCase()));

  function pick(folder: string) {
    value = folder;
    open = false;
    at = -1;
    input?.focus();
    onpick?.(folder);
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!open) open = true;
      else at = Math.max(-1, Math.min(known.length - 1, at + (event.key === "ArrowDown" ? 1 : -1)));
    } else if (event.key === "Enter" && open && at >= 0) {
      event.preventDefault();
      pick(known[at]);
    } else if (event.key === "Escape" && open) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
    } else if (event.key === "Tab") {
      open = false;
    }
  }
</script>

<div class="folder-field">
  <Popover bind:open>
    {#snippet trigger()}
      <input
        class="input"
        role="combobox"
        aria-label={label}
        aria-expanded={open && (known.length > 0 || isNew)}
        aria-controls="{uid}-list"
        aria-activedescendant={open && at >= 0 ? `${uid}-${at}` : undefined}
        autocomplete="off"
        spellcheck="false"
        placeholder="None"
        bind:value
        bind:this={input}
        onfocus={() => (open = p.folders.length > 0)}
        oninput={() => ((open = true), (at = -1))}
        onkeydown={onKeydown}
      />
    {/snippet}
    {#snippet children()}
      {#if known.length || isNew}
        <div class="menu" role="listbox" id="{uid}-list" aria-label="Folders">
          {#each known as folder, i (folder)}
            <button type="button" class="menu-item" class:active={i === at} role="option" id="{uid}-{i}" aria-selected={folder === typed} tabindex="-1" onclick={() => pick(folder)}>
              <Folder size={14} /> {folder} {#if folder === typed}<span class="hint"><Check size={14} /></span>{/if}
            </button>
          {/each}
          {#if isNew}
            <button type="button" class="menu-item" role="option" aria-selected="false" tabindex="-1" onclick={() => pick(typed)}><FolderPlus size={14} /> New folder “{typed}”</button>
          {/if}
        </div>
      {/if}
    {/snippet}
  </Popover>
</div>

<style>
  .folder-field :global(.popover) { width: 100%; }

  .input { width: 100%; height: var(--field-h); }

  .menu { max-height: 260px; overflow-y: auto; }

  .hint { display: grid; }
</style>
