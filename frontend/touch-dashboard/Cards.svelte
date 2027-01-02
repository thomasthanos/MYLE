<script lang="ts">
  /* The cards of a page, each in its place. What Discord is there, and what plays, is for whoever shows them: the page itself, or the editor. */
  import type { Snippet } from "svelte";
  import type { Level } from "./alarm";
  import type { Device } from "./api";
  import Card from "./Card.svelte";
  import { card, type Choice } from "./cards";
  import Clock from "./Clock.svelte";
  import { size, type Grid } from "./grid";
  import type { History } from "./history.svelte";
  import { SAMPLE, type Player } from "./player.svelte";
  import Playing from "./Playing.svelte";
  import Reading from "./Reading.svelte";
  import type { Widget } from "./widgets";

  let { widgets, grid, devices, history, units, levels = {}, player, edited = false, onopen, voice, children }: {
    widgets: Widget[];
    grid: Grid;
    devices: Device[];
    history: History;
    units: Choice;
    /** Of those that have limits, by their numbers. */
    levels?: Record<number, Level>;
    /** Without it a card for what plays shows how it would look. */
    player?: Player;
    /** Under the editor: they glide to another place, and answer nobody. */
    edited?: boolean;
    onopen: (widget: Widget) => void;
    voice: Snippet<[Widget]>;
    /** Over them. */
    children?: Snippet;
  } = $props();

  const { columns, rows } = $derived(size(grid));
</script>

<div class="cards" class:edited style:--columns={columns} style:--rows={rows}>
  {#each widgets as widget (widget.id)}
    <div class="place" inert={edited} data-colour={widget.colour} data-level={levels[widget.id] || undefined} style:--x={widget.x} style:--y={widget.y} style:--w={widget.w} style:--h={widget.h}>
      {#if widget.kind === "voice"}{@render voice(widget)}
      {:else if widget.kind === "clock"}<Clock />
      {:else if widget.kind === "media"}<Playing playing={player ? player.playing : SAMPLE} picture={player?.picture ?? null} onpress={(what) => void player?.press(what)} />
      {:else if widget.kind === "reading"}<Reading {widget} card={card(widget, devices, units, levels[widget.id])} {history} {units} onopen={() => onopen(widget)} />
      {:else}<Card card={card(widget, devices, units, levels[widget.id])} {history} {units} onopen={() => onopen(widget)} />{/if}
    </div>
  {/each}
  {@render children?.()}
</div>

<style>
  .cards { position: relative; height: 100%; }

  .place {
    position: absolute;
    left: calc((100% + var(--gap)) * var(--x) / var(--columns));
    top: calc((100% + var(--gap)) * var(--y) / var(--rows));
    width: calc((100% + var(--gap)) * var(--w) / var(--columns) - var(--gap));
    height: calc((100% + var(--gap)) * var(--h) / var(--rows) - var(--gap));
    container-type: size;
  }

  .edited .place { transition: left 160ms var(--ease-out), top 160ms var(--ease-out), width 160ms var(--ease-out), height 160ms var(--ease-out); }

  /* Checked against each other, and against warm, hot and speaking, also for whoever sees colours another way. */
  [data-colour="blue"] { --accent-rgb: 63 125 240; }

  [data-colour="cyan"] { --accent-rgb: 22 170 191; }

  [data-colour="pink"] { --accent-rgb: 226 77 139; }

  [data-level="1"] { --accent-rgb: 231 183 97; --edge-now: var(--warn); }

  [data-level="2"] { --accent-rgb: 255 143 134; --edge-now: var(--danger); }

  [data-colour], [data-level] { --accent: rgb(var(--accent-rgb)); }

  /* A line in its colour, so that it is found also where nothing else of it is coloured. */
  [data-colour]:not([data-level])::after { content: ""; position: absolute; inset: 0 24px auto; height: 3px; border-radius: 0 0 3px 3px; background: var(--accent); pointer-events: none; }

  [data-level]::after { content: ""; position: absolute; inset: 0; border: 3px solid var(--edge-now); border-radius: var(--radius-md); pointer-events: none; }

  [data-level] :global(:is(.figure, .beside)) { color: var(--edge-now); }
</style>
