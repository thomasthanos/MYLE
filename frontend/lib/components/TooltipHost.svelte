<script lang="ts">
  /* Every `title` in the app, drawn by the app instead of by Windows. On the first hover an element's title moves to `data-tip` (so Windows shows nothing) and stays readable to screen readers. A button that is only an icon shows its label.
     More can be said with it: `data-tip-note` (a small line at the end), `data-tip-side="right"` (beside it, for a column of buttons), `data-tip-now` (without the wait). */
  import { onMount, untrack } from "svelte";
  import { parseTip, pathPieces, placeTip, type PlacedTip, type Tip, type TipLine } from "../tip";
  import { pointerTip } from "../tooltip.svelte";

  const SHOW_AFTER_MS = 450;
  /** Moving from one tooltip to the next shows the next at once. */
  const WARM_MS = 400;
  const TIPS = "[title], [data-tip], button[aria-label], a[aria-label], [role='button'][aria-label]";
  const OVERRIDE = "[data-tip-override]:not([data-tip-override=''])";

  let tip = $state.raw<Tip | null>(null);
  /** Measured and put in place: until then it is drawn but not seen. */
  let at = $state.raw<PlacedTip | null>(null);
  let box = $state<HTMLDivElement>();

  /** What the pointer or the keyboard is on: its tooltip shows, waits, or was put away by a press. */
  let target: HTMLElement | null = null;
  let pointerX: number | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let hiddenAt = 0;
  let changes: MutationObserver | undefined;
  let size: ResizeObserver | undefined;

  /** The element's `title` becomes ours, and what it told a screen reader it keeps telling. */
  function takeTitle(element: HTMLElement) {
    const title = element.getAttribute("title");
    if (title === null) return;
    element.removeAttribute("title");
    element.dataset.tip = title;
    if (!title) return;
    if (!element.hasAttribute("aria-label") && !element.textContent?.trim()) element.setAttribute("aria-label", title);
    else if (!element.hasAttribute("aria-description") || element.dataset.tipDescribes) {
      element.setAttribute("aria-description", title);
      element.dataset.tipDescribes = "1";
    }
  }

  function wordsOf(element: HTMLElement): string {
    if (element.dataset.tipOverride) return element.dataset.tipOverride;
    takeTitle(element);
    const own = element.dataset.tip?.trim();
    if (own) return own;
    return element.matches("button, a, [role='button']") && !element.textContent?.trim() ? element.getAttribute("aria-label") ?? "" : "";
  }

  const clipped = (part: HTMLElement) => (part.scrollWidth > part.clientWidth + 1 || part.scrollHeight > part.clientHeight + 4) && getComputedStyle(part).overflow !== "visible";

  /** The same words stand there already, and in full. */
  function repeats(element: HTMLElement, text: string): boolean {
    const plain = (value: string) => value.replace(/\s+/g, " ").trim().toLowerCase();
    if (plain(element.textContent ?? "") !== plain(text)) return false;
    return ![element.parentElement, element, ...element.querySelectorAll<HTMLElement>("*")].some((part) => part && clipped(part));
  }

  function tipTarget(node: EventTarget | null): HTMLElement | null {
    if (!(node instanceof Element) || node.closest("[data-no-tooltip]")) return null;
    const override = node.closest<HTMLElement>(OVERRIDE);
    if (override) return override;
    for (let element = node.closest<HTMLElement>(TIPS); element; element = element.parentElement?.closest<HTMLElement>(TIPS) ?? null) {
      const text = wordsOf(element);
      if (text && !repeats(element, text)) return element;
    }
    return null;
  }

  function show() {
    if (!target) return;
    at = null;
    tip = parseTip(wordsOf(target), target.dataset.tipNote);
  }

  // Drawn: now it can be measured. Also when its words change under a pointer that stays.
  $effect(() => {
    if (!tip || !box) return;
    untrack(() => {
      if (!target || !box) return;
      const anchor = target.getBoundingClientRect();
      at = placeTip(anchor, { width: box.offsetWidth, height: box.offsetHeight }, { width: innerWidth, height: innerHeight }, { beside: target.dataset.tipSide === "right", pointerX });
    });
  });

  /** Over menus and windows, which stand in the browser's top layer. */
  const onTop = (element: HTMLElement) => { element.showPopover?.(); };

  function enter(element: HTMLElement, x: number | null, now = false) {
    target = element;
    pointerX = x;
    const attributeFilter = ["title", "data-tip", "data-tip-override", "aria-label"];
    changes?.observe(element, { attributeFilter });
    const override = element.closest("[data-tip-override]");
    if (override && override !== element) changes?.observe(override, { attributeFilter });
    size?.observe(element);
    const wait = now || "tipNow" in element.dataset || Date.now() - hiddenAt < WARM_MS ? 0 : SHOW_AFTER_MS;
    if (wait) timer = setTimeout(show, wait);
    else show();
  }

  /** A press or a scroll: it goes, and what it belongs to is still watched for a new title. */
  function putAway() {
    clearTimeout(timer);
    if (tip) hiddenAt = Date.now();
    tip = null;
    at = null;
  }

  function leave() {
    putAway();
    changes?.disconnect();
    size?.disconnect();
    target = null;
  }

  function onOver(event: PointerEvent) {
    if (event.pointerType === "touch") return;
    const element = tipTarget(event.target);
    if (element === target) return;
    leave();
    if (element) enter(element, event.clientX);
  }

  function onMove(event: PointerEvent) {
    if (!tip) pointerX = event.clientX;
  }

  function onOut(event: PointerEvent) {
    if (target && !(event.relatedTarget instanceof Node && target.contains(event.relatedTarget))) leave();
  }

  function onFocus(event: FocusEvent) {
    const element = tipTarget(event.target);
    if (!element || element !== event.target || !element.matches(":focus-visible")) return;
    leave();
    enter(element, null, true);
  }

  function onKey(event: KeyboardEvent) {
    // The first half of a shortcut that is being read off it.
    if (!["Control", "Alt", "Shift", "Meta"].includes(event.key)) putAway();
  }

  function onScroll(event: Event) {
    if (target && event.target instanceof Node && event.target.contains(target)) putAway();
  }

  // The pointer's own tooltip (lib/tooltip.svelte.ts): beside the pointer, flipped to the other side near the window's edges.
  const EDGE = 8;
  let pointerBox = $state<HTMLDivElement>();
  let pointerSize = $state({ width: 0, height: 0 });
  const pointed = $derived(parseTip(pointerTip.text));
  const pointerLeft = $derived(
    pointerTip.x + 14 + pointerSize.width > window.innerWidth - EDGE ? Math.max(EDGE, pointerTip.x - 14 - pointerSize.width) : pointerTip.x + 14,
  );
  const pointerTop = $derived(
    pointerTip.y + 18 + pointerSize.height > window.innerHeight - EDGE ? Math.max(EDGE, pointerTip.y - 10 - pointerSize.height) : pointerTip.y + 18,
  );
  $effect(() => {
    void pointerTip.text;
    if (!pointerBox) return;
    pointerSize = { width: pointerBox.offsetWidth, height: pointerBox.offsetHeight };
  });

  onMount(() => {
    changes = new MutationObserver(() => {
      if (!target) return;
      const text = wordsOf(target);
      if (!tip) return;
      if (text) tip = parseTip(text, target.dataset.tipNote);
      else leave();
    });
    // What it belongs to left the page.
    size = new ResizeObserver(() => { if (target && !target.isConnected) leave(); });
    const options = { capture: true, passive: true };
    const listeners: [EventTarget, string, EventListener][] = [
      [document, "pointerover", onOver as EventListener],
      [document, "pointermove", onMove as EventListener],
      [document, "pointerout", onOut as EventListener],
      [document, "pointerdown", putAway],
      [document, "scroll", onScroll],
      [document, "keydown", onKey as EventListener],
      [document, "focusin", onFocus as EventListener],
      [document, "focusout", putAway],
      [window, "blur", leave],
      [window, "resize", leave],
    ];
    // Removing a focused element can dispatch focusout during a Svelte render. Native event handlers must run outside that render's tracking.
    const removeListeners = listeners.map(([on, name, listener]) => {
      const handle: EventListener = (event) => untrack(() => listener(event));
      on.addEventListener(name, handle, options);
      return () => on.removeEventListener(name, handle, options);
    });
    return () => {
      leave();
      for (const remove of removeListeners) remove();
    };
  });
</script>

{#snippet words(line: TipLine)}{#if line.path}{#each pathPieces(line.text) as piece}{piece}<wbr />{/each}{:else}{line.text}{/if}{/snippet}

{#snippet body(shown: Tip)}
  <span class="head" class:name={shown.more.length > 0}>
    <span class:path={shown.head.path}>{@render words(shown.head)}</span>
    {#if shown.keys.length}<span class="keys">{#each shown.keys as key (key)}<kbd>{key}</kbd>{/each}</span>{/if}
  </span>
  {#each shown.more as line}<span class="line" class:path={line.path}>{@render words(line)}</span>{/each}
  {#if shown.note}<span class="note">{shown.note}</span>{/if}
{/snippet}

{#if tip}
  <div class="tooltip {at?.side}" class:placed={at} role="tooltip" popover="manual" bind:this={box} {@attach onTop}
    style:left="{at?.left ?? 0}px" style:top="{at?.top ?? 0}px" style:--arrow="{at?.arrow ?? 0}px">{@render body(tip)}</div>
{/if}

{#if pointerTip.visible && pointed && !tip}
  <div class="tooltip placed" role="tooltip" bind:this={pointerBox} style:left="{pointerLeft}px" style:top="{pointerTop}px">{@render body(pointed)}</div>
{/if}

<style>
  .tooltip { position: fixed; z-index: 300; inset: auto; display: grid; gap: 3px; width: max-content; max-width: min(340px, calc(100vw - 16px)); margin: 0; padding: 8px 12px; overflow: visible; border: 1px solid rgb(255 255 255 / 0.1); border-radius: var(--radius-sm); background: var(--tooltip-bg); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.05), 0 2px 4px rgb(0 0 0 / 0.35), 0 12px 26px -8px rgb(0 0 0 / 0.7); color: var(--text-1); font-size: var(--fs-md); line-height: 1.45; overflow-wrap: anywhere; text-wrap: pretty; pointer-events: none; visibility: hidden; }

  .tooltip:has(.path) { max-width: min(480px, calc(100vw - 16px)); }

  .placed { visibility: visible; animation: tip-in var(--dur-fast) var(--ease-out); }

  /* The arrow: a small square turned on its corner, half out of the edge. */
  .tooltip:is(.below, .above, .right, .left)::before { position: absolute; width: 10px; height: 10px; border: 1px solid rgb(255 255 255 / 0.1); border-radius: 2px; background: var(--tooltip-bg); content: ""; rotate: 45deg; }

  .below::before,
  .above::before { left: calc(var(--arrow) - 5px); }

  .right::before,
  .left::before { top: calc(var(--arrow) - 5px); }

  .below::before { top: -6px; clip-path: polygon(0 0, 100% 0, 0 100%); }
  .above::before { bottom: -6px; clip-path: polygon(100% 0, 100% 100%, 0 100%); }
  .right::before { left: -6px; clip-path: polygon(0 0, 0 100%, 100% 100%); }
  .left::before { right: -6px; clip-path: polygon(0 0, 100% 0, 100% 100%); }

  .head { display: flex; align-items: center; justify-content: space-between; gap: 14px; }

  .name { font-weight: 700; }

  .line { color: var(--text-2); }

  .path { font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 400; }

  .keys { display: flex; flex: none; gap: 3px; }

  .note { margin-top: 5px; padding-top: 7px; border-top: 1px solid rgb(255 255 255 / 0.08); color: var(--text-3); font-size: var(--fs-sm); }

  @keyframes tip-in {
    from { opacity: 0; }
  }
</style>
