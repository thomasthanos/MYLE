<script lang="ts">
  /* Layouts to choose from, each with a picture of its first page: those from a file before they are added, or those from before. */
  import type { Component } from "svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import type { Grid } from "../../../touch-dashboard/grid";
  import { widgetsOn } from "../../../touch-dashboard/layouts.svelte";
  import Thumb from "../../../touch-dashboard/Thumb.svelte";
  import type { Page } from "../../../touch-dashboard/widgets";

  let { title, icon, about, rows, grid, main, onclose }: {
    title: string;
    icon: Component<{ size?: number | string; strokeWidth?: number | string }>;
    about: string;
    /** `onpick`: each can be taken by itself. */
    rows: { key: number; name: string; detail: string; page?: Page; onpick?: () => void }[];
    grid: Grid;
    /** All of them. */
    main?: { label: string; onpick: () => void };
    onclose: () => void;
  } = $props();
</script>

<Dialog {title} {icon} width={520} {onclose} onsubmit={main?.onpick}>
  <p>{about}</p>
  <ul>
    {#each rows as { key, name, detail, page, onpick } (key)}
      <li>
        <span class="thumb">{#if page}<Thumb widgets={widgetsOn(page, grid)} {grid} />{/if}</span>
        <span class="words"><b>{name}</b><small>{detail}</small></span>
        {#if onpick}<button type="button" class="btn small" onclick={onpick}>Bring back</button>{/if}
      </li>
    {/each}
  </ul>
  {#snippet actions()}
    <button type="button" class="btn" onclick={onclose}>{main ? "Cancel" : "Close"}</button>
    {#if main}<button type="submit" class="btn primary">{main.label}</button>{/if}
  {/snippet}
</Dialog>

<style>
  ul { display: grid; gap: 8px; margin: 0; padding: 0; list-style: none; }

  li { display: flex; align-items: center; gap: 14px; min-width: 0; }

  .thumb { display: flex; flex: 0 0 104px; align-items: center; height: 54px; }

  .words { display: grid; flex: 1; min-width: 0; }

  b { overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  small { color: var(--text-3); font-size: var(--fs-sm); }
</style>
