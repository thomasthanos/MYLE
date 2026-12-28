<script lang="ts">
  import { onDestroy } from "svelte";
  import PanelLeftClose from "@lucide/svelte/icons/panel-left-close";
  import PanelLeftOpen from "@lucide/svelte/icons/panel-left-open";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import { badges } from "../../lib/badges.svelte";
  import { nav } from "../../lib/nav.svelte";
  import { GROUP_LABELS, SIDEBAR_SHORTCUT, canOpen, nextFocus, sections, shortcutOf } from "../../lib/sidebar";
  import { account } from "../account/account.svelte";
  import { featureReadiness } from "../feature-readiness.svelte";
  import { pages, type PageDef } from "../pages/registry";
  import type { PageModules } from "./page-modules.svelte";

  let { modules }: { modules: PageModules } = $props();

  const shown = $derived(pages.filter((p) => canOpen(p, account.accessKnown && account.owner)));
  const topSections = $derived(sections(shown));
  const bottomPages = $derived(shown.filter((p) => p.group === "bottom"));

  const PRELOAD_DELAY_MS = 120;
  const OWNER_NOTE = "Only visible to the owner account.";
  const COLLAPSE = "collapse";

  let preloadTimer: ReturnType<typeof setTimeout> | undefined;
  let sidebar = $state<HTMLElement>();
  let list = $state<HTMLElement>();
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

  // The open page is never left out of sight in a list that scrolls (opened with its keys, or from another page).
  $effect(() => {
    void nav.current;
    if (list && topSections.length) list.querySelector(".item.active")?.scrollIntoView({ block: "nearest" });
  });

  /** What a row of the sidebar shows; the last one opens no page. */
  type Entry = Omit<PageDef, "outline">;
  function shortcutFor(page: Entry): string | null {
    return page.id === COLLAPSE ? SIDEBAR_SHORTCUT : shortcutOf(shown, page.id);
  }

  /** Its name, its keys and what it does, for the tooltip. */
  function tipOf(page: Entry): string {
    const shortcut = shortcutFor(page);
    return `${page.label}${shortcut ? ` (${shortcut})` : ""}\n${page.description}`;
  }

  /** The pointer rests on it: its code is read before the click. */
  function preload(page: Entry) {
    clearTimeout(preloadTimer);
    const { id, load } = page;
    if (!load || id === nav.current || modules.loaded[id]) return;
    preloadTimer = setTimeout(() => {
      if (canOpen(page, account.accessKnown && account.owner)
          && featureReadiness.status(id) === true) void modules.load(id, load);
    }, PRELOAD_DELAY_MS);
  }

  const stopPreload = () => clearTimeout(preloadTimer);
  onDestroy(stopPreload);

  /** Up and Down (and Home, End) move between the sidebar's buttons. */
  function onKeydown(event: KeyboardEvent) {
    if (!sidebar || event.altKey || event.ctrlKey || event.metaKey) return;
    const items = [...sidebar.querySelectorAll<HTMLButtonElement>("button.item")];
    const next = nextFocus(items.indexOf(document.activeElement as HTMLButtonElement), items.length, event.key);
    if (next === null) return;
    event.preventDefault();
    items[next].focus();
  }

</script>

{#snippet item(page: Entry, active: boolean, onclick: () => void, badge = 0)}
  {@const shortcut = shortcutFor(page)}
  {@const setup = featureReadiness.setupLabel(page.id)}
  {@const badgeMax = nav.collapsed ? 9 : 99}
  <button
    class="item"
    class:active
    class:owner={page.ownerOnly}
    data-tip={tipOf(page)}
    data-tip-note={page.ownerOnly ? OWNER_NOTE : undefined}
    data-tip-side="right"
    data-tip-now={nav.collapsed ? "" : undefined}
    aria-current={active ? "page" : undefined}
    aria-label={setup ? `${page.label} · ${setup}` : badge ? `${page.label} (${badge})` : page.label}
    aria-describedby="nav-about-{page.id}"
    aria-keyshortcuts={shortcut ? shortcut.replace("Ctrl", "Control") : undefined}
    {onclick}
    onpointerenter={(event) => event.pointerType !== "touch" && preload(page)}
    onpointerleave={stopPreload}
    onfocus={(event) => event.currentTarget.matches(":focus-visible") && preload(page)}
    onblur={stopPreload}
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
    onscroll={measure}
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

<style>
  .setup {
    flex: none;
    display: inline-flex;
    align-items: center;
    height: 20px;
    margin-left: auto;
    margin-right: 11px;
    padding: 0 7px;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: 7px;
    background: rgb(255 255 255 / 0.06);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.08);
    color: var(--text-2);
    font: 600 10.5px/1 "Segoe UI Variable Text", "Segoe UI", sans-serif;
    letter-spacing: 0.01em;
    white-space: nowrap;
    transition: background var(--dur-fast), border-color var(--dur-fast), color var(--dur-fast);
  }
  .item:hover .setup {
    background: rgb(var(--accent-rgb) / 0.16);
    border-color: rgb(var(--accent-rgb) / 0.35);
    color: var(--text-1);
  }
  .item.active .setup {
    background: rgb(var(--accent-rgb) / 0.2);
    border-color: rgb(var(--accent-rgb) / 0.4);
    color: var(--text-1);
  }
  .sidebar { container: navigation / size; grid-area: side; display: flex; flex-direction: column; justify-content: space-between; gap: 10px; min-width: 0; min-height: 0; padding: 12px 9px; border-radius: var(--radius-lg); background: var(--sidebar-fill); }
  /* On a short window the page list scrolls; Settings and the toggle stay. */
  .top { min-height: 0; padding-top: clamp(0px, calc(3cqh - 15px), 12px); overflow-x: hidden; overflow-y: auto; --fade-top: 0px; --fade-bottom: 0px; mask-image: linear-gradient(to bottom, transparent 0, #000 var(--fade-top), #000 calc(100% - var(--fade-bottom)), transparent 100%); }
  .top .item { scroll-margin-block: 26px; }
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
  .item:hover { background: var(--hover); color: var(--text-1); }
  .item:active { scale: 0.96; background: var(--control-face-press), var(--press); box-shadow: var(--btn-sheen-press); transition-duration: var(--dur-fast), var(--dur-fast), 50ms, 50ms; }
  /* Inside the rounded item, so the ring is never cut by the panel's edge. */
  .item:focus-visible { outline: 2px solid rgb(var(--accent-rgb) / 0.75); outline-offset: -2px; }
  .item.active { background: var(--nav-on); color: var(--text-1); font-weight: 600; box-shadow: var(--nav-on-shadow); }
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
  @container navigation (max-height: 480px) {
    .section + .section { margin-top: 4px; }
    .section-heading { min-height: 18px; margin-bottom: 2px; }
    .bottom .divider { margin-block: 2px; }
  }
  @media (prefers-reduced-motion: reduce) { .badge { transition: none; } }
</style>
