<script lang="ts" module>
  export interface SelectOption<V extends string = string> {
    value: V;
    label: string;
    /** Shown, but cannot be picked. */
    disabled?: boolean;
  }
</script>

<script lang="ts" generics="T extends string = string">
  import { tick, type Snippet } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Popover from "./Popover.svelte";

  interface Props {
    value: T;
    options: readonly SelectOption<T>[];
    disabled?: boolean;
    ariaLabel?: string;
    size?: "sm" | "md";
    fullWidth?: boolean;
    minWidth?: string;
    align?: "start" | "end";
    placement?: "bottom" | "top";
    animate?: boolean;
    icon?: Snippet;
    tip?: string;
    onchange?: (value: T) => void;
  }

  let {
    value = $bindable(),
    options,
    disabled = false,
    ariaLabel,
    size = "md",
    fullWidth = false,
    minWidth,
    align = "start",
    placement = "bottom",
    animate = true,
    icon,
    tip,
    onchange,
  }: Props = $props();

  const selectedLabel = $derived(options.find((item) => item.value === value)?.label ?? value);
  const listboxId = $props.id();
  let open = $state(false);
  let triggerButton = $state<HTMLButtonElement>();
  let listbox = $state<HTMLDivElement>();

  function restoreFocus() {
    triggerButton?.focus({ preventScroll: true });
  }

  async function openWithFocus() {
    open = true;
    await tick();
    if (!open) return;
    const option = listbox?.querySelector<HTMLElement>("[aria-selected='true']") ??
      listbox?.querySelector<HTMLElement>("[role='option']");
    option?.focus();
  }

  async function navigate(event: KeyboardEvent) {
    const { key } = event;
    if (key === "Escape" && open) {
      event.preventDefault();
      event.stopPropagation();
      open = false;
      restoreFocus();
      return;
    }
    if (key !== "ArrowDown" && key !== "ArrowUp" && key !== "Home" && key !== "End") return;
    event.preventDefault();
    if (!open || document.activeElement === triggerButton) {
      await openWithFocus();
      if (key !== "Home" && key !== "End") return;
    }
    if (!open || !listbox) return;
    const items = [...listbox.querySelectorAll<HTMLButtonElement>("[role='option']:not(:disabled)")];
    const current = items.findIndex((item) => item === document.activeElement);
    if (key === "Home") items[0]?.focus();
    else if (key === "End") items.at(-1)?.focus();
    else items[Math.max(0, Math.min(items.length - 1, current + (key === "ArrowDown" ? 1 : -1)))]?.focus();
  }

  function onFocusOut(event: FocusEvent) {
    if (!open) return;
    const next = event.relatedTarget;
    const container = event.currentTarget;
    const leaving = next instanceof Node && container instanceof Node && !container.contains(next);
    const returning = next === triggerButton && event.target instanceof Node && listbox?.contains(event.target);
    if (leaving || returning) open = false;
  }

  function pick(next: T, close: () => void) {
    close();
    restoreFocus();
    if (next === value) return;
    if (onchange) onchange(next);
    else value = next;
  }
</script>

<div class="select" class:full={fullWidth} class:icon-select={!!icon} style:min-width={minWidth} onfocusout={onFocusOut}>
  <Popover {align} {placement} {animate} bind:open>
    {#snippet trigger({ toggle })}
      <button
        type="button"
        bind:this={triggerButton}
        class="btn select-btn"
        class:small={size === "sm"}
        class:icon-trigger={!!icon}
        class:open
        {disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        aria-label={ariaLabel}
        data-tip={tip}
        onkeydown={navigate}
        onclick={(event) => !open && event.detail === 0 ? void openWithFocus() : toggle()}
      >
        {#if icon}
          {@render icon()}
        {:else}
          <span class="label">{selectedLabel}</span>
          <ChevronDown size={14} class="chevron" />
        {/if}
      </button>
    {/snippet}
    {#snippet children({ close })}
      <div class="menu select-menu" id={listboxId} bind:this={listbox} role="listbox" tabindex="-1" aria-label={ariaLabel} onkeydown={navigate}>
        {#each options as option (option.value)}
          {@const active = option.value === value}
          <button
            type="button"
            class="menu-item"
            class:active
            role="option"
            tabindex="-1"
            aria-selected={active}
            aria-disabled={option.disabled ? "true" : undefined}
            disabled={option.disabled}
            onclick={() => pick(option.value, close)}
          >
            <span class="label">{option.label}</span>
            {#if active}<span class="hint"><Check size={14} /></span>{/if}
          </button>
        {/each}
      </div>
    {/snippet}
  </Popover>
</div>

<style>
  .select { display: inline-flex; min-width: 130px; }

  .select.full,
  .select :global(.popover) { width: 100%; }

  .select-btn { justify-content: space-between; width: 100%; height: var(--field-h); padding: 0 11px; font-size: var(--fs-md); background: var(--input-fill); box-shadow: var(--sunk); transition: border-color var(--dur-fast), background var(--dur-fast), box-shadow var(--dur-fast); }

  .select-btn.small { height: var(--btn-h-small); padding: 0 9px; font-size: var(--fs-sm); }

  .select-btn:hover:not(:disabled) { border-color: rgb(var(--accent-rgb) / 0.45); background: var(--hover); }

  .select-btn.open { border-color: rgb(var(--accent-rgb) / 0.65); background: var(--selected); box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.15); }

  .select.icon-select { min-width: 0; }
  .select-btn.icon-trigger { justify-content: center; width: 34px; height: 34px; padding: 0; border-color: transparent; background: transparent; box-shadow: none; color: var(--text-2); }
  .select-btn.icon-trigger.open { border-color: var(--glass-border); background: var(--selected); color: var(--text-1); }
  .icon-select .select-menu { min-width: var(--select-menu-width, 9rem); }

  .label { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }

  .select-btn :global(.chevron) { flex: none; color: var(--text-3); transition: transform var(--dur-fast) var(--ease-out); }

  .select-btn.open :global(.chevron) { transform: rotate(180deg); color: rgb(var(--accent-soft-rgb)); }

  .select-menu { display: grid; grid-template-columns: minmax(0, 1fr); grid-auto-rows: max-content; min-width: 100%; max-height: 240px; overflow-y: auto; gap: 4px; padding: 8px; border: 1px solid var(--glass-border); border-radius: var(--radius-sm); background: var(--float-bg); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08), 0 10px 28px -6px rgb(0 0 0 / 0.75); }

  .select-menu :global(.menu-item) { min-height: 38px; padding: 8px 12px; }
  .select-menu .label { white-space: normal; overflow-wrap: anywhere; }

  /* Shown, but cannot be picked (a track MYLE cannot read, say). */
  .select-menu :global(.menu-item:disabled) { color: var(--text-3); cursor: not-allowed; }

  .select-menu :global(.menu-item:disabled:hover) { background: transparent; }

  .select-menu :global(.menu-item.active:disabled) { color: var(--text-2); }
</style>
