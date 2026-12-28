<script lang="ts">
  /* The tags of an entry: any number of them, from those there are or new ones. */
  import Tag from "@lucide/svelte/icons/tag";
  import X from "@lucide/svelte/icons/x";
  import Popover from "../../../lib/components/Popover.svelte";
  import { passwords as p } from "./state.svelte";

  let { value = $bindable([]) }: { value: string[] } = $props();

  let open = $state(false);
  let typed = $state("");
  let at = $state(-1);
  let input = $state<HTMLInputElement>();
  const uid = $props.id();

  const has = (tag: string) => value.some((had) => had.toLowerCase() === tag.toLowerCase());
  const known = $derived(p.tags.filter((tag) => !has(tag) && tag.toLowerCase().includes(typed.trim().toLowerCase())).slice(0, 8));

  /** Pasted or typed with commas between them, they are several. */
  function take(text: string) {
    for (const tag of text.split(",").map((part) => part.trim()).filter(Boolean)) {
      // One the vault has already keeps the letters it has there.
      if (!has(tag)) value = [...value, p.tags.find((known) => known.toLowerCase() === tag.toLowerCase()) ?? tag];
    }
    typed = "";
    at = -1;
  }

  function add(text: string) {
    take(text);
    input?.focus();
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      open = true;
      at = Math.max(-1, Math.min(known.length - 1, at + (event.key === "ArrowDown" ? 1 : -1)));
    } else if ((event.key === "Enter" || event.key === ",") && (typed.trim() || (open && at >= 0))) {
      event.preventDefault();
      add(open && at >= 0 ? known[at] : typed);
    } else if (event.key === "Backspace" && !typed && value.length) {
      event.preventDefault();
      value = value.slice(0, -1);
    } else if (event.key === "Escape" && open && known.length) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
    }
  }

  /** What is still in the field when it is left is a tag too. */
  function onblur(event: FocusEvent) {
    if ((event.relatedTarget as Element | null)?.closest?.(".tag-field")) return;
    open = false;
    take(typed);
  }
</script>

<div class="tag-field">
  <Popover bind:open>
    {#snippet trigger()}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="input box" onclick={(event) => event.target === event.currentTarget && input?.focus()}>
        {#each value as tag (tag)}
          <span class="tag">{tag}<button type="button" aria-label="Remove the tag {tag}" onclick={() => (value = value.filter((had) => had !== tag))}><X size={11} /></button></span>
        {/each}
        <input
          role="combobox"
          aria-label="Tags"
          aria-expanded={open && known.length > 0}
          aria-controls="{uid}-list"
          aria-activedescendant={open && at >= 0 ? `${uid}-${at}` : undefined}
          autocomplete="off"
          spellcheck="false"
          placeholder={value.length ? "" : "None"}
          bind:value={typed}
          bind:this={input}
          onfocus={() => (open = known.length > 0)}
          oninput={() => ((open = true), (at = -1))}
          onkeydown={onKeydown}
          {onblur}
        />
      </div>
    {/snippet}
    {#snippet children()}
      {#if known.length}
        <div class="menu" role="listbox" id="{uid}-list" aria-label="Tags">
          {#each known as tag, i (tag)}
            <button type="button" class="menu-item" class:active={i === at} role="option" id="{uid}-{i}" aria-selected={i === at} tabindex="-1" onclick={() => add(tag)}><Tag size={14} /> {tag}</button>
          {/each}
        </div>
      {/if}
    {/snippet}
  </Popover>
</div>

<style>
  .tag-field { min-width: 0; }

  .tag-field :global(.popover) { width: 100%; }

  .box { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; width: 100%; height: auto; min-height: var(--field-h); padding: 4px 6px 4px 10px; cursor: text; }

  .box:has(.tag) { padding-left: 6px; }

  .box input { flex: 1; min-width: 70px; height: 24px; padding: 0; border: 0; outline: 0; background: none; box-shadow: none; color: inherit; font: inherit; }

  .tag { display: inline-flex; align-items: center; gap: 3px; max-width: 100%; height: 24px; padding: 0 3px 0 9px; border-radius: 999px; background: rgb(var(--accent-rgb) / 0.14); font-size: var(--fs-sm); }

  .tag button { display: grid; place-items: center; width: 18px; height: 18px; flex: none; border-radius: 50%; color: var(--text-3); }

  .tag button:hover { background: var(--hover); color: var(--text-1); }

  .menu { max-height: 260px; overflow-y: auto; }
</style>
