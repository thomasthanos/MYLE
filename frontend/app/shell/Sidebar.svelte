<script lang="ts">
  import { onDestroy } from "svelte";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import { badges } from "../../lib/badges.svelte";
  import { nav } from "../../lib/nav.svelte";
  import { GROUP_LABELS, SIDEBAR_SHORTCUT, canOpen, nextFocus, sections, shortcutOf, tooltipPosition } from "../../lib/sidebar";
  import { account } from "../account/account.svelte";
  import { featureReadiness } from "../feature-readiness.svelte";
  import { pages, type PageDef } from "../pages/registry";
  import type { PageModules } from "./page-modules.svelte";

  let { modules }: { modules: PageModules } = $props();

  const shown = $derived(pages.filter((p) => canOpen(p, account.accessKnown && account.owner)));
  const topSections = $derived(sections(shown));
  const bottomPages = $derived(shown.filter((p) => p.group === "bottom"));

  /* Shown after a pause while the labels are visible; at once when collapsed (the tooltip is then the only place the name is) or on keyboard focus. */
  const TIP_DELAY_MS = 550;
  const PRELOAD_DELAY_MS = 120;
  const OWNER_NOTE = "Only visible to the owner account.";
  const COLLAPSE = "collapse";

  interface Tip { title: string; description?: string; shortcut?: string | null; owner?: boolean; x: number; y: number }

  // Rendered outside the sidebar panel, so nothing in it can clip the tooltip.
  let tip = $state<Tip | null>(null);
  let tipTimer: ReturnType<typeof setTimeout> | undefined;
  let preloadTimer: ReturnType<typeof setTimeout> | undefined;
  let tipTarget: HTMLElement | undefined;
  let sidebar = $state<HTMLElement>();
  let list = $state<HTMLElement>();
  let tooltip = $state<HTMLDivElement>();
  let tooltipHeight = $state(0);
  let viewportHeight = $state(0);
  const tipPlacement = $derived(tooltipPosition(tip?.y ?? 0, tooltipHeight, viewportHeight));
  /** Which ends of the page list have more pages scrolled out of view. */
  let more = $state({ above: false, below: false });

  function measure() {
    if (!list) return;
    const { scrollTop, scrollHeight, clientHeight } = list;
    more = { above: scrollTop > 1, below: scrollTop + clientHeight < scrollHeight - 1 };
  }

  $effect(() => {
    if (!list || !topSections.length) return;
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    for (const child of list.children) observer.observe(child);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (!tooltip) return;
    const element = tooltip;
    const measureTooltip = () => { tooltipHeight = element.offsetHeight; };
    measureTooltip();
    const observer = new ResizeObserver(measureTooltip);
    observer.observe(element);
    return () => observer.disconnect();
  });

  function place(target: HTMLElement): { x: number; y: number } {
    const item = target.getBoundingClientRect();
    // The 8px arrow reaches the button's edge in either sidebar mode.
    return { x: item.right + 8, y: item.top + item.height / 2 };
  }

  function showTip(target: HTMLElement, content: Omit<Tip, "x" | "y">, immediate: boolean) {
    clearTimeout(tipTimer);
    const open = () => {
      tipTarget = target;
      tip = { ...content, ...place(target) };
    };
    if (immediate) open();
    else {
      tip = null;
      tipTimer = setTimeout(open, TIP_DELAY_MS);
    }
  }

  function hideTip() {
    clearTimeout(tipTimer);
    clearTimeout(preloadTimer);
    tipTarget = undefined;
    tip = null;
  }

  function repositionTip() {
    if (tip && tipTarget?.isConnected) tip = { ...tip, ...place(tipTarget) };
  }

  /** The page's shortcut; the toggle's is App.svelte's Ctrl+B. */
  function shortcutFor(page: PageDef): string | null {
    return page.id === COLLAPSE ? SIDEBAR_SHORTCUT : shortcutOf(shown, page.id);
  }

  function pageTip(page: PageDef) {
    return { title: page.label, description: page.description, shortcut: shortcutFor(page), owner: page.ownerOnly ?? false };
  }

  function previewPage(target: HTMLElement, page: PageDef, immediate: boolean) {
    showTip(target, pageTip(page), immediate);
    clearTimeout(preloadTimer);
    const { id, load } = page;
    if (!load || id === nav.current || modules.loaded[id]) return;
    preloadTimer = setTimeout(() => {
      if (canOpen(page, account.accessKnown && account.owner)
          && featureReadiness.status(id) === true) void modules.load(id, load);
    }, PRELOAD_DELAY_MS);
  }

  onDestroy(hideTip);

  /** Up and Down (and Home, End) move between the sidebar's buttons. */
  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      hideTip();
      return;
    }
    if (!sidebar || event.altKey || event.ctrlKey || event.metaKey) return;
    const items = [...sidebar.querySelectorAll<HTMLButtonElement>("button.item")];
    const next = nextFocus(items.indexOf(document.activeElement as HTMLButtonElement), items.length, event.key);
    if (next === null) return;
    event.preventDefault();
    items[next].focus();
  }

  /** Keyboard focus shows the tooltip at once; a click's focus does not. */
  function focusedByKeyboard(event: FocusEvent): boolean {
    return (event.currentTarget as HTMLElement).matches(":focus-visible");
  }
</script>

<svelte:window bind:innerHeight={viewportHeight} onresize={repositionTip} />

{#snippet item(page: PageDef, active: boolean, onclick: () => void, badge = 0)}
  {@const shortcut = shortcutFor(page)}
  {@const setup = featureReadiness.setupLabel(page.id)}
  {@const badgeMax = nav.collapsed ? 9 : 99}
  <button
    class="item"
    class:active
    class:owner={page.ownerOnly}
    data-no-tooltip
    aria-current={active ? "page" : undefined}
    aria-label={setup ? `${page.label} · ${setup}` : badge ? `${page.label} (${badge})` : page.label}
    aria-describedby="nav-about-{page.id}"
    aria-keyshortcuts={shortcut ? shortcut.replace("Ctrl", "Control") : undefined}
    onclick={() => {
      hideTip();
      onclick();
    }}
    onpointerenter={(e) => e.pointerType !== "touch" && previewPage(e.currentTarget, page, nav.collapsed)}
    onpointerleave={hideTip}
    onpointerdown={hideTip}
    onfocus={(e) => focusedByKeyboard(e) && previewPage(e.currentTarget, page, true)}
    onblur={hideTip}
  >
    <span class="icon">
      <span class="glyph"><page.icon size={24} strokeWidth={1.65} /></span>
    </span>
    <span class="label">{page.label}</span>
    {#if setup && !nav.collapsed}<span class="setup">{setup}</span>{/if}
    <span id="nav-about-{page.id}" hidden>{page.description}{page.ownerOnly ? ` ${OWNER_NOTE}` : ""}</span>
    {#if badge}<span class="badge" aria-hidden="true"><b>{badge > badgeMax ? `${badgeMax}+` : badge}</b></span>{/if}
  </button>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<nav class="sidebar glass" class:collapsed={nav.collapsed} aria-label="Main" bind:this={sidebar} onkeydown={onKeydown}>
  <div
    class="top"
    class:more-above={more.above}
    class:more-below={more.below}
    bind:this={list}
    onscroll={() => {
      hideTip();
      measure();
    }}
  >
    {#each topSections as section (section.group)}
      <div class="section" class:owner-section={section.group === "owner"}>
        <h2 class="section-heading" id="sidebar-section-{section.group}">
          {#if section.group === "owner"}<ShieldCheck size={14} strokeWidth={2} />{/if}
          {GROUP_LABELS[section.group]}
        </h2>
        <div class="group" role="group" aria-labelledby="sidebar-section-{section.group}">
          {#each section.pages as page (page.id)}
            {@render item(page, nav.current === page.id, () => nav.go(page.id), badges.of(page.id))}
          {/each}
        </div>
      </div>
    {/each}
  </div>

  <div class="group bottom">
    {#each bottomPages as page (page.id)}
      {@render item(page, nav.current === page.id, () => nav.go(page.id))}
    {/each}
    <div class="divider" aria-hidden="true"></div>
    {@render item(
      { id: COLLAPSE, label: nav.collapsed ? "Expand sidebar" : "Collapse sidebar", description: nav.collapsed ? "Show the page names." : "Show only the icons.", icon: nav.collapsed ? PanelLeftOpen : PanelLeftClose, group: "bottom" },
      false,
      nav.toggleSidebar,
    )}
  </div>
</nav>

{#if tip}
  <div class="tooltip" role="tooltip" bind:this={tooltip} style:left="{tip.x}px" style:top="{tipPlacement.top}px" style:--tip-arrow-y="{tipPlacement.arrow}px">
    <div class="tip-head">
      <strong>{tip.title}</strong>
      {#if tip.shortcut}
        <span class="tip-shortcut" aria-label={tip.shortcut}>
          {#each tip.shortcut.split("+") as key}<kbd>{key}</kbd>{/each}
        </span>
      {/if}
    </div>
    {#if tip.description}<p>{tip.description}</p>{/if}
    {#if tip.owner}<p class="tip-owner"><ShieldCheck size={12} strokeWidth={2.25} /> {OWNER_NOTE}</p>{/if}
  </div>
{/if}

<style>
  .setup { color: var(--text-3); font-size: 10px; white-space: nowrap; margin-left: auto; }
  .sidebar { container: navigation / size; grid-area: side; display: flex; flex-direction: column; justify-content: space-between; gap: 10px; min-width: 0; min-height: 0; padding: 12px 9px; border-radius: var(--shell-panel-radius); background: var(--sidebar-fill); }
  /* On a short window the page list scrolls; Settings and the toggle stay. */
  .top { min-height: 0; padding-top: clamp(0px, calc(3cqh - 15px), 12px); overflow-x: hidden; overflow-y: auto; --fade-top: 0px; --fade-bottom: 0px; mask-image: linear-gradient(to bottom, transparent 0, #000 var(--fade-top), #000 calc(100% - var(--fade-bottom)), transparent 100%); }
  .top.more-above { --fade-top: 22px; }
  .top.more-below { --fade-bottom: 22px; }
  /* The actual sidebar height sets the rhythm, including window scaling. */
  .section + .section { margin-top: clamp(6px, calc(3cqh - 10px), 14px); }
  .sidebar:not(.collapsed) .section + .section { margin-top: clamp(4px, calc(2.6cqh - 9px), 12px); }
  .section-heading { display: flex; align-items: center; gap: 8px; min-height: 22px; margin: 0 0 clamp(3px, calc(1.5cqh - 6px), 6px); padding: 0 12px; color: var(--text-1); font-size: clamp(13px, 1.6cqh, 15px); font-weight: 700; line-height: 1.35; white-space: nowrap; }
  .section-heading::after { content: ""; flex: 1; min-width: 16px; height: 1px; background: linear-gradient(90deg, var(--line), transparent); }
  .section-heading :global(svg) { flex: none; }
  .collapsed .section-heading { display: none; }
  .collapsed .section + .section { margin-top: 6px; padding-top: 6px; border-top: 1px solid rgb(255 255 255 / 0.08); }
  .group { display: grid; gap: 2px; }
  .section .group { gap: clamp(0px, calc(1cqh - 5px), 5px); }
  .sidebar:not(.collapsed) .section .group { gap: clamp(0px, calc(0.8cqh - 4px), 4px); }
  .collapsed .section .group { gap: clamp(0px, calc(1cqh - 5px), 2px); }
  .item { position: relative; display: flex; align-items: center; width: 100%; height: clamp(26px, 5cqh, 40px); border-radius: var(--radius-md); color: var(--nav-ink); overflow: hidden; transition: background var(--dur-fast), color var(--dur-fast), box-shadow var(--dur-fast), scale 140ms var(--ease-out); }
  .sidebar:not(.collapsed) .item { height: clamp(32px, calc(4.8cqh + 4px), 38px); }
  .item:hover { background: var(--control-face), var(--hover); color: var(--text-1); box-shadow: var(--nav-hover-shadow); }
  .item:active { scale: 0.96; background: var(--control-face-press), var(--press); box-shadow: var(--btn-sheen-press); transition-duration: var(--dur-fast), var(--dur-fast), 50ms, 50ms; }
  /* Inside the rounded item, so the ring is never cut by the panel's edge. */
  .item:focus-visible { outline: 2px solid rgb(var(--accent-rgb) / 0.75); outline-offset: -2px; }
  .item.active { background: var(--control-face), var(--nav-on); color: var(--text-1); font-weight: 600; box-shadow: var(--nav-on-shadow); }
  .item.active:hover { box-shadow: var(--nav-on-shadow); }
  .item.active:active { background: var(--control-face-press), var(--nav-on); box-shadow: var(--btn-sheen-press); }
  /* The icon column is exactly as wide as the collapsed item, so icons never move. */
  .icon { position: relative; flex: none; display: grid; place-items: center; width: 48px; }
  .glyph { display: grid; place-items: center; width: 32px; height: clamp(26px, 5cqh, 32px); color: var(--icon-neutral); }
  /* What waits on a page: a small raised key with a light on its corner. Collapsed, only the key stays, cut into the icon's corner. */
  .badge { --badge-gap: var(--solid-fill-bottom); position: absolute; top: calc(50% - 10px); right: 11px; display: grid; place-items: center; min-width: 22px; height: 20px; padding: 0 6px; border-radius: 7px; background: var(--btn-fill-hover); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.12), 0 1px 3px rgb(0 0 0 / 0.55); color: var(--text-1); pointer-events: none; transition-property: top, right, min-width, height, padding, border-radius; transition-duration: var(--dur-med); transition-timing-function: var(--ease-out); }
  .item.active .badge { --badge-gap: var(--well); }
  .badge::after { content: ""; position: absolute; top: -2px; right: -2px; width: 7px; height: 7px; border-radius: 50%; background: var(--warn); box-shadow: 0 0 0 2px var(--badge-gap); }
  /* The handwriting font's digits sit off centre; these are trimmed to the digit itself, so the middle is the real middle. */
  .badge b { display: block; font: 700 12px/1 "Segoe UI Variable Text", "Segoe UI", sans-serif; font-variant-numeric: proportional-nums; text-box: trim-both cap alphabetic; }
  .collapsed .badge { top: 2px; right: 3px; min-width: 17px; height: 16px; padding: 0 4px; border-radius: 6px; box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.12), 0 0 0 2px var(--badge-gap); }
  .collapsed .badge::after { display: none; }
  .collapsed .badge b { font-size: 10px; }
  .label { white-space: nowrap; font-weight: 500; transition: opacity var(--dur-med) var(--ease-out), transform var(--dur-med) var(--ease-out); }
  .item.active .label { font-weight: 600; }
  .collapsed .label { opacity: 0; transform: translateX(-6px); }
  .divider { height: 1px; margin: 6px 8px; background: linear-gradient(90deg, transparent, rgb(255 255 255 / 0.08), transparent); }
  .tooltip { position: fixed; z-index: 50; width: 312px; max-width: calc(100vw - 24px); padding: 12px 14px 14px; border: 1px solid rgb(255 255 255 / 0.1); border-radius: 14px; background: linear-gradient(180deg, rgb(255 255 255 / 0.035), transparent), var(--tooltip-bg); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.045), 0 4px 10px rgb(0 0 0 / 0.24), 0 10px 24px -10px rgb(0 0 0 / 0.6); font-size: 13px; pointer-events: none; animation: tip-in var(--dur-fast) var(--ease-out); }
  .tooltip::before { content: ""; position: absolute; left: -6px; top: var(--tip-arrow-y); width: 10px; height: 10px; transform: translateY(-50%) rotate(45deg); border-left: 1px solid rgb(255 255 255 / 0.1); border-bottom: 1px solid rgb(255 255 255 / 0.1); border-radius: 1px; background: linear-gradient(rgb(255 255 255 / 0.018), rgb(255 255 255 / 0.018)), var(--tooltip-bg); }
  .tip-head { display: flex; align-items: center; gap: 9px; }
  .tip-head strong { min-width: 0; color: var(--text-1); font-size: 14px; font-weight: 700; line-height: 1.25; }
  .tip-shortcut { flex: none; display: flex; gap: 3px; margin-left: auto; padding-left: 3px; }
  .tooltip kbd { display: grid; place-items: center; min-width: 19px; height: 22px; padding: 0 5px; border: 1px solid rgb(255 255 255 / 0.08); border-radius: 5px; background: rgb(255 255 255 / 0.035); box-shadow: 0 1px 0 rgb(0 0 0 / 0.3); color: var(--text-3); font-family: var(--font-sans); font-size: 10px; font-weight: 700; line-height: 1; }
  .tooltip p { margin: 7px 0 0; color: var(--text-2); line-height: 1.5; text-wrap: pretty; }
  .tooltip .tip-owner { display: flex; align-items: center; gap: 6px; margin-top: 10px; padding: 9px 0 0; border-top: 1px solid rgb(255 255 255 / 0.06); color: var(--text-3); font-size: 11px; }
  .tip-owner :global(svg) { flex: none; }
  @container navigation (max-height: 480px) {
    .section + .section { margin-top: 4px; }
    .section-heading { min-height: 18px; margin-bottom: 2px; }
    .bottom .divider { margin-block: 2px; }
  }
  @keyframes tip-in { from { opacity: 0; transform: translateX(-4px); } }
  @media (prefers-reduced-motion: reduce) { .tooltip { animation: none; } .badge { transition: none; } }
</style>
