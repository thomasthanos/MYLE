<script lang="ts">
  import type { Snippet } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";

  interface Props {
    /** The button that opens the panel. */
    trigger: Snippet<[{ toggle: () => void; open: boolean }]>;
    children: Snippet<[{ close: () => void }]>;
    align?: "start" | "end";
    placement?: "bottom" | "top";
    animate?: boolean;
    open?: boolean;
  }

  let { trigger, children, align = "start", placement = "bottom", animate = true, open = $bindable(false) }: Props = $props();
  let root = $state<HTMLElement>();

  const close = () => (open = false);
  const toggle = () => (open = !open);

  function positionPanel(panel: HTMLElement) {
    const anchor = root;
    if (!anchor || typeof panel.showPopover !== "function" || document.documentElement.classList.contains("mobile")) return;

    // Keep the panel next to its trigger in the DOM, but paint it above scroll containers.
    panel.popover = "manual";
    panel.showPopover();
    const edge = 12;
    const gap = 6;
    const position = () => {
      const bounds = anchor.getBoundingClientRect();
      const width = window.innerWidth;
      const height = window.innerHeight;
      panel.style.minWidth = `${Math.min(bounds.width, width - 2 * edge)}px`;

      const above = Math.max(0, bounds.top - gap - edge);
      const below = Math.max(0, height - bounds.bottom - gap - edge);
      const needed = panel.scrollHeight;
      const preferTop = placement === "top";
      const preferredSpace = preferTop ? above : below;
      const alternateSpace = preferTop ? below : above;
      const top = preferredSpace >= needed || preferredSpace >= alternateSpace ? preferTop : !preferTop;
      const space = top ? above : below;
      panel.style.maxHeight = `${space}px`;
      panel.style.setProperty("--popover-space", `${space}px`);
      panel.classList.toggle("scrollable", needed > space || panel.scrollWidth > panel.offsetWidth);

      const left = align === "end" ? bounds.right - panel.offsetWidth : bounds.left;
      panel.style.left = `${Math.max(edge, Math.min(left, width - panel.offsetWidth - edge))}px`;
      panel.style.top = `${top ? Math.max(edge, bounds.top - gap - panel.offsetHeight) : bounds.bottom + gap}px`;
    };
    const onScroll = (event: Event) => {
      if (event.target instanceof Node && panel.contains(event.target)) return;
      position();
    };
    const resize = new ResizeObserver(position);
    resize.observe(anchor);
    resize.observe(panel);
    if (panel.firstElementChild) resize.observe(panel.firstElementChild);
    const visibility = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) close();
    });
    visibility.observe(anchor);
    window.addEventListener("resize", position);
    window.addEventListener("scroll", onScroll, true);
    position();

    return () => {
      resize.disconnect();
      visibility.disconnect();
      window.removeEventListener("resize", position);
      window.removeEventListener("scroll", onScroll, true);
    };
  }

  function onPointerDown(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) close();
  }

  function onKeydown(e: KeyboardEvent) {
    if (open && e.key === "Escape") close();
  }
</script>

<svelte:window onpointerdown={onPointerDown} onkeydown={onKeydown} />

<div class="popover" bind:this={root}>
  {@render trigger({ toggle, open })}
  {#if open}
    <div
      class="panel {placement}"
      class:end={align === "end"}
      {@attach positionPanel}
      transition:fly={{ y: placement === "top" ? 6 : -6, duration: animate ? 150 : 0, easing: cubicOut }}
    >
      {@render children({ close })}
    </div>
  {/if}
</div>

<style>
  .popover {
    position: relative;
    display: inline-flex;
  }

  .panel {
    position: absolute;
    z-index: 40;
    left: 0;
    min-width: 100%;
  }

  .panel.end {
    left: auto;
    right: 0;
  }

  .panel.bottom {
    top: calc(100% + 6px);
  }

  .panel.top {
    bottom: calc(100% + 6px);
  }

  .panel:popover-open {
    position: fixed;
    inset: auto;
    width: max-content;
    max-width: calc(100vw - 24px);
    margin: 0;
    padding: 0;
    border: none;
    background: transparent;
    color: inherit;
    overflow: visible;
  }

  .panel:popover-open.scrollable {
    overflow: auto;
    overscroll-behavior: contain;
  }
</style>
