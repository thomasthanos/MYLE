<script lang="ts">
  /* Findings that ask for the same thing. Its name stays in sight while its rows pass under it. */
  import type { Snippet } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import { formatSize } from "./api";
  import { health } from "./health.svelte";
  import { cleanable, type Group } from "./health-model";
  import HealthRow from "./HealthRow.svelte";

  let { group, disabled, action }: {
    group: Group;
    disabled: boolean;
    /** What the whole group needs, in the place of its size. */
    action?: Snippet;
  } = $props();

  /** More than this at once is a wall: the rest comes when it is asked for. */
  const FIRST = 60;
  const id = $props.id();
  let all = $state(false);
  // svelte-ignore state_referenced_locally
  let open = $state(!group.folded);

  const rows = $derived(all || group.rows.length <= FIRST + 10 ? group.rows : group.rows.slice(0, FIRST));
  const choices = $derived(group.rows.filter(cleanable));
  const chosen = $derived(choices.filter((f) => health.selected.has(f.id)).length);
  const bytes = $derived(choices.reduce((sum, f) => sum + (f.size ?? 0), 0));
</script>

<section class="group surface" class:closed={!open} aria-labelledby={id}>
  <header>
    {#if choices.length}
      <input type="checkbox" aria-label="Choose all: {group.title}" {disabled} checked={chosen === choices.length} indeterminate={chosen > 0 && chosen < choices.length} onchange={() => health.choose(choices.map((f) => f.id), chosen < choices.length)} />
    {/if}
    <h3 {id}>{group.title} <span class="count">{group.rows.length}</span></h3>
    {#if group.note}<p>{group.note}</p>{/if}
    <span class="end">
      {#if action}{@render action()}
      {:else if group.all}{@const wanted = group.all}<button type="button" class="btn small" {disabled} onclick={() => health.useAll(group.rows, wanted.action, wanted.label)}>{wanted.label}</button>
      {:else if bytes}<strong class="bytes">{formatSize(bytes)}</strong>{/if}
      {#if group.folded}<button type="button" class="icon-btn fold" aria-expanded={open} aria-controls="{id}-rows" aria-label={open ? "Hide them" : "Show them"} title={open ? "Hide them" : "Show them"} onclick={() => (open = !open)}><ChevronDown size={16} /></button>{/if}
    </span>
  </header>
  {#if open}
    <ul id="{id}-rows">
      {#each rows as finding (finding.id)}<HealthRow {finding} {disabled} />{/each}
    </ul>
    {#if rows.length < group.rows.length}<button type="button" class="btn ghost rest" onclick={() => (all = true)}>Show the other {group.rows.length - rows.length}</button>{/if}
  {/if}
</section>

<style>
  .group { flex: none; }

  header { position: sticky; top: 0; z-index: 2; display: flex; align-items: center; gap: 12px; min-height: 44px; padding: 6px 14px; border-bottom: 1px solid var(--line); border-radius: calc(var(--radius-md) - 1px) calc(var(--radius-md) - 1px) 0 0; background: var(--surface-top); }

  .closed header { border-bottom-color: transparent; border-radius: calc(var(--radius-md) - 1px); }

  h3 { flex: none; font-size: var(--fs-md); font-weight: 700; }

  .count { margin-left: 3px; color: var(--text-3); font-weight: 500; font-variant-numeric: tabular-nums; }

  p { min-width: 0; overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .end { display: flex; flex: none; align-items: center; gap: 6px; margin-left: auto; }

  /* Over the sizes of its rows, which have an arrow after them. */
  .bytes { margin-right: 36px; font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .fold { margin-right: -6px; color: var(--text-3); }

  .fold :global(svg) { transition: rotate var(--dur-med) var(--ease-out); }

  .fold[aria-expanded="true"] :global(svg) { rotate: 180deg; }

  ul { margin: 0; padding: 0; list-style: none; }

  .rest { width: calc(100% - 16px); margin: 4px 8px 8px; }
</style>
