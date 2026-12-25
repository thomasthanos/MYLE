<script lang="ts">
  /* What there is to see in Software Health, with how much of it: at the left of the results, or over them in a narrow window. */
  import FolderMinus from "@lucide/svelte/icons/folder-minus";
  import History from "@lucide/svelte/icons/history";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { health } from "./health.svelte";
  import { MODULES, modulesOf, type View } from "./health-model";

  let { view = $bindable(), query = $bindable() }: { view: View; query: string } = $props();

  const parts = [{ id: "cleanup", title: "Cleanup", icon: FolderMinus }, { id: "controls", title: "App controls", icon: SlidersHorizontal }] as const;
  /** How many; null while nobody looked. What only informs is not something to do, so it does not count. */
  const counts = $derived(new Map(MODULES.map(({ id, part }) => {
    const report = health.reports[id];
    return [id, report ? report.findings.filter((f) => part === "controls" || f.actions.length).length : null];
  })));
  function count(of: View): number | null {
    const known = modulesOf(of).flatMap((id) => counts.get(id) ?? []);
    return known.length ? known.reduce((sum, one) => sum + one, 0) : null;
  }
  const options = $derived<{ value: View; label: string }[]>([
    ...parts.flatMap((part) => [{ value: part.id, label: `${part.title}: everything` }, ...MODULES.filter((m) => m.part === part.id).map((m) => ({ value: m.id, label: m.title }))]),
    { value: "history", label: "History" },
  ]);
</script>

{#snippet number(of: View)}
  {@const known = count(of)}
  {@const ids = modulesOf(of)}
  {#if ids.length === 1 && health.running.has(ids[0])}<LoaderCircle size={13} class="spin" />
  {:else if ids.length === 1 && health.reports[ids[0]]?.error}<span class="error" title={health.reports[ids[0]].error}>!</span>
  {:else}<span class="number" class:none={!known}>{known ?? "–"}</span>{/if}
{/snippet}

<nav class="rail surface" aria-label="Software Health">
  <div class="search"><SearchField main label="Search the results" placeholder="Search" bind:value={query} /></div>
  <div class="views">
    {#each parts as part (part.id)}
      <button type="button" class="part" class:active={view === part.id} aria-pressed={view === part.id} onclick={() => (view = part.id)}><part.icon size={16} /><strong>{part.title}</strong>{@render number(part.id)}</button>
      {#each MODULES.filter((m) => m.part === part.id) as m (m.id)}
        <button type="button" class:active={view === m.id} aria-pressed={view === m.id} title={m.hint} onclick={() => (view = m.id)}><span class="name">{m.title}</span>{@render number(m.id)}</button>
      {/each}
    {/each}
  </div>
  {#if health.restore.length}
    <button type="button" class="part history" class:active={view === "history"} aria-pressed={view === "history"} onclick={() => (view = "history")}><History size={16} /><strong>History</strong><span class="number">{health.restore.length}</span></button>
  {/if}
  <div class="narrow"><Select bind:value={view} {options} ariaLabel="What to show" fullWidth /></div>
</nav>

<style>
  .rail { display: flex; flex-direction: column; min-height: 0; padding: 10px; }

  .search { display: flex; flex: none; margin-bottom: 8px; }

  .views { flex: 1; min-height: 0; overflow-y: auto; }

  button { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 32px; padding: 4px 11px 4px 37px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-md); text-align: left; transition: background var(--dur-fast), color var(--dur-fast); }

  button:hover { background: var(--hover); color: var(--text-1); }

  button.active { background: var(--well); box-shadow: var(--sunk); color: var(--text-1); }

  .part { min-height: 34px; padding-left: 11px; color: var(--text-1); }

  .part:not(:first-child, .history) { margin-top: 12px; }

  .part :global(svg:first-child) { flex: none; color: var(--text-2); }

  .history { flex: none; margin-top: 8px; }

  .name,
  strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .number { flex: none; color: var(--text-1); font-size: var(--fs-sm); font-weight: 600; font-variant-numeric: tabular-nums; }

  .none { color: var(--text-3); font-weight: 400; }

  .error { flex: none; color: var(--danger); font-weight: 700; }

  .narrow { display: none; }

  @media (max-width: 1000px) {
    .rail { flex-direction: row; gap: 8px; }
    .search { flex: 1; margin: 0; }
    .views,
    .history { display: none; }
    .narrow { display: block; flex: none; width: 210px; }
  }
</style>
