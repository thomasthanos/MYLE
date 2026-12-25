<script lang="ts">
  /* What a program prints. It follows the newest line until the user scrolls up. */
  import { untrack } from "svelte";

  interface Props {
    lines: string[];
    label: string;
    /** The lines as they are shown and copied. */
    format?: (lines: string[]) => string;
    /** So many lines before these were let go. */
    dropped?: number;
    active?: boolean;
    /** In place of lines: while it runs, and before it ever did. */
    waiting?: string;
    idle?: string;
  }

  let { lines, label, format = (all) => all.join("\n"), dropped = 0, active = false, waiting = "Waiting for output…", idle = "Output appears here." }: Props = $props();

  /** A program can print hundreds of lines a second: they are drawn a few times a second. */
  const EVERY_MS = 60;
  let text = $state("");
  let due: ReturnType<typeof setTimeout> | undefined;
  let box = $state<HTMLElement>();
  let pinned = $state(true);

  $effect(() => {
    void [lines, lines.length, lines.at(-1)];
    if (due === undefined) due = setTimeout(draw, untrack(() => text) ? EVERY_MS : 0);
  });
  $effect(() => () => clearTimeout(due));

  function draw() {
    due = undefined;
    text = format(lines);
  }

  $effect(() => {
    void text;
    if (box && pinned) box.scrollTop = box.scrollHeight;
  });

  function jump() {
    pinned = true;
    if (box) box.scrollTop = box.scrollHeight;
  }

  // A little slack: the scroll position rarely lands exactly at the end.
  const onscroll = () => { if (box) pinned = box.scrollHeight - box.scrollTop - box.clientHeight < 24; };
</script>

<div class="console">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (the keyboard has to be able to scroll it) -->
  <div class="scroll" bind:this={box} {onscroll} role="region" aria-label={label} tabindex="0">
    <div role="log" aria-live="polite" aria-atomic="false" aria-busy={active}>
      {#if dropped}<p>…{dropped.toLocaleString("en-US")} earlier lines are not shown</p>{/if}
      {#if lines.length}<pre class="selectable">{text}</pre>{:else}<p>{active ? waiting : idle}</p>{/if}
    </div>
  </div>
  {#if !pinned && active}<button type="button" class="btn small" onclick={jump}>Jump to latest</button>{/if}
</div>

<style>
  .console { position: relative; min-height: 0; }

  .scroll { max-height: var(--console-h, 210px); padding: 10px 12px; overflow: auto; border-radius: var(--console-radius, var(--radius-sm)); background: var(--well); box-shadow: var(--sunk); }

  .scroll:focus-visible { outline-offset: -2px; }

  pre { margin: 0; color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); line-height: 1.55; white-space: pre-wrap; word-break: break-word; }

  p { color: var(--text-3); font-size: var(--fs-xs); }

  .btn { position: absolute; right: 14px; bottom: 10px; }
</style>
