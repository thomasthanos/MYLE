<script lang="ts" generics="Id extends string">
  /* The parts of a page, or a choice of a few, side by side: a sunk track, with the open one raised. Arrows, Home and End move along it. */
  import type { Component } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";

  interface Tab {
    id: Id;
    label: string;
    icon?: Component<{ size?: number }>;
    count?: number | null;
    /** The count asks for something. */
    attention?: boolean;
    busy?: boolean;
    title?: string;
    /** The icon alone; the label is read out. */
    bare?: boolean;
    disabled?: boolean;
  }
  interface Props {
    tabs: readonly Tab[];
    value: Id;
    /** What the tabs are of, for a screen reader. */
    label: string;
    /** The panel of a tab is `{group}-{id}-panel`, the tab `{group}-{id}-tab`. Without a group it is a choice, not tabs. */
    group?: string;
    small?: boolean;
    onchange: (id: Id) => void;
    disabled?: boolean;
    inert?: boolean;
    /** The pointer or the keyboard is on a tab (null: it left): the moment to load its part. */
    onnear?: (id: Id | null) => void;
  }

  let { tabs, value, label, group, onchange, small = false, disabled = false, inert = false, onnear }: Props = $props();
  let track = $state<HTMLElement>();

  function onkeydown(event: KeyboardEvent, index: number) {
    const usable = tabs.map((_, at) => at).filter((at) => !tabs[at].disabled);
    const at = usable.indexOf(index);
    const next = { ArrowRight: usable[(at + 1) % usable.length], ArrowLeft: usable.at(at - 1), Home: usable[0], End: usable.at(-1) }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    onchange(tabs[next].id);
    (track?.children[next] as HTMLElement | undefined)?.focus();
  }
</script>

<div class="tabs" class:small role={group ? "tablist" : "radiogroup"} aria-label={label} {inert} bind:this={track}>
  {#each tabs as tab, index (tab.id)}
    {@const open = tab.id === value}
    <button
      type="button"
      role={group ? "tab" : "radio"}
      id={group && `${group}-${tab.id}-tab`}
      aria-selected={group ? open : undefined}
      aria-checked={group ? undefined : open}
      aria-controls={group && `${group}-${tab.id}-panel`}
      aria-label={tab.bare ? tab.label : undefined}
      tabindex={open ? 0 : -1}
      class:open
      class:bare={tab.bare}
      title={tab.title ?? (tab.bare ? tab.label : undefined)}
      disabled={disabled || tab.disabled}
      onclick={() => onchange(tab.id)}
      onkeydown={(event) => onkeydown(event, index)}
      onpointerenter={(event) => { if (event.pointerType !== "touch") onnear?.(tab.id); }}
      onpointerleave={() => onnear?.(null)}
      onfocus={() => onnear?.(tab.id)}
      onblur={() => onnear?.(null)}
    >
      {#if tab.busy}<LoaderCircle size={15} class="spin" />{:else if tab.icon}<tab.icon size={15} />{/if}
      {#if !tab.bare}{tab.label}{/if}
      {#if tab.count != null}<span class="count" class:attention={tab.attention}>{tab.count.toLocaleString("en-US")}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .tabs { display: flex; flex: none; flex-wrap: wrap; gap: 3px; width: fit-content; max-width: 100%; padding: 3px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  button { display: inline-flex; align-items: center; justify-content: center; gap: 8px; height: 32px; padding: 0 14px; border-radius: var(--radius-sm); color: var(--text-3); font-size: var(--fs-md); font-weight: 600; white-space: nowrap; transition: background var(--dur-fast), color var(--dur-fast), box-shadow var(--dur-fast), scale 140ms var(--ease-out), translate 140ms var(--ease-out); }

  button:hover:not(:disabled, .open) { background: var(--hover); color: var(--text-1); }

  button:focus-visible { outline-offset: -2px; }

  .small { gap: 2px; border-radius: var(--radius-sm); }

  .small button { height: 28px; padding: 0 11px; border-radius: 7px; font-size: var(--fs-sm); }

  .small .bare { padding: 0 8px; }

  .open { background: var(--btn-fill); box-shadow: var(--btn-sheen); color: var(--text-1); }

  button:disabled:not(.open) { opacity: 0.55; }

  button :global(svg) { flex: none; }

  .count { color: var(--text-3); font-size: var(--fs-sm); font-weight: 500; font-variant-numeric: tabular-nums; }

  .attention { color: var(--warn); }
</style>
