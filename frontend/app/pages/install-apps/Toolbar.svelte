<script lang="ts">
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import Boxes from "@lucide/svelte/icons/boxes";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import FileDown from "@lucide/svelte/icons/file-down";
  import FileUp from "@lucide/svelte/icons/file-up";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import X from "@lucide/svelte/icons/x";
  import Popover from "../../../lib/components/Popover.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { appsState, type Filter, type Sort } from "./state.svelte";

  let { waitingForApps }: { waitingForApps: boolean } = $props();

  const filters: { id: Filter; label: string; dot?: string }[] = [
    { id: "all", label: "All" },
    { id: "installed", label: "Installed", dot: "installed" },
    { id: "updates", label: "Updates", dot: "update" },
    { id: "missing", label: "Not installed", dot: "missing" },
  ];
  const sorts: { id: Sort; label: string }[] = [
    { id: "category", label: "Category" },
    { id: "az", label: "Name A–Z" },
    { id: "za", label: "Name Z–A" },
    { id: "status", label: "Status" },
  ];

  const c = $derived(appsState.counts);
  const count = (f: Filter) => (f === "all" ? c.all : f === "installed" ? c.installed : f === "updates" ? c.updates : c.missing);
  const sortLabel = $derived(sorts.find((s) => s.id === appsState.sort)?.label);
  const activePack = $derived(appsState.packs.find((p) => p.id === appsState.activePack));
</script>

<div class="toolbar">
  <div class="row">
    <div class="search">
      <SearchField main label="Search apps" placeholder="Search apps or the winget catalog" bind:value={() => appsState.query, (query) => appsState.setQuery(query)} />
    </div>

    <Popover align="end">
      {#snippet trigger({ toggle, open })}
        <button class="btn" class:open aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
          <ArrowDownUp size={15} />
          {sortLabel}
        </button>
      {/snippet}
      {#snippet children({ close })}
        <div class="menu" role="menu">
          <div class="menu-label">Sort by</div>
          {#each sorts as s (s.id)}
            <button
              class="menu-item"
              class:active={appsState.sort === s.id}
              role="menuitemradio"
              aria-checked={appsState.sort === s.id}
              onclick={() => {
                appsState.setSort(s.id);
                close();
              }}
            >
              {s.label}
              {#if appsState.sort === s.id}<span class="hint"><Check size={14} /></span>{/if}
            </button>
          {/each}
        </div>
      {/snippet}
    </Popover>

    <Popover align="end">
      {#snippet trigger({ toggle, open })}
        <button class="btn" class:open aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
          <Boxes size={15} />
          App packs
        </button>
      {/snippet}
      {#snippet children({ close })}
        <div class="menu packs" role="menu">
          <div class="menu-label">Choose a pack</div>
          {#each appsState.packs as pack (pack.id)}
            <button
              class="menu-item pack"
              class:active={appsState.activePack === pack.id}
              role="menuitem"
              onclick={() => {
                appsState.applyPack(pack.id);
                close();
              }}
            >
              <span class="pack-text">
                <span class="pack-name">{pack.name}</span>
                <span class="pack-desc">{pack.description}</span>
              </span>
              <span class="hint">{pack.apps.length}</span>
            </button>
          {/each}
          {#if activePack}
            <button
              class="menu-item"
              role="menuitem"
              onclick={() => {
                appsState.applyPack(null);
                close();
              }}
            >
              Show all apps
            </button>
          {/if}
        </div>
      {/snippet}
    </Popover>

    <Popover align="end">
      {#snippet trigger({ toggle, open })}
        <button class="btn" class:open disabled={appsState.externallyLocked} aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
          More
          <ChevronDown size={14} />
        </button>
      {/snippet}
      {#snippet children({ close })}
        <div class="menu" role="menu">
          <button class="menu-item" role="menuitem" disabled={appsState.externallyLocked} onclick={() => (close(), appsState.importList())}><FileUp size={15} /> Import list…</button>
          <button class="menu-item" role="menuitem" disabled={appsState.externallyLocked} onclick={() => (close(), appsState.exportList())}><FileDown size={15} /> Export list…</button>
          <button class="menu-item" role="menuitem" disabled={appsState.checking || appsState.externallyLocked} onclick={() => (close(), appsState.checkInstalled(true))}>
            <RefreshCw size={15} /> Check installed
          </button>
        </div>
      {/snippet}
    </Popover>
  </div>

  <div class="chips" role="group" aria-label="Filter">
      {#each filters as f (f.id)}
        <button class="chip" class:active={appsState.filter === f.id} aria-pressed={appsState.filter === f.id} onclick={() => appsState.setFilter(f.id)}>
          {#if f.dot}<span class="dot {f.dot}"></span>{/if}
          {f.label}
          <span class="count">{waitingForApps && f.id === appsState.filter && count(f.id) === 0 ? "…" : count(f.id)}</span>
        </button>
      {/each}
      {#if activePack}
        <button class="chip active" title="Show all apps" onclick={() => appsState.applyPack(null)}>
          Pack: {activePack.name}
          <X size={12} />
        </button>
      {/if}
  </div>
</div>

<style>
  .toolbar { display: grid; gap: 12px; margin-bottom: 22px; }

  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .search { display: flex; flex: 1 1 260px; }

  .btn.open { background: rgb(255 255 255 / 0.1); }

  .chips { display: flex; flex-wrap: wrap; gap: 6px; }

  .packs { min-width: 260px; }

  .pack-text { display: grid; }

  .pack-name { font-weight: 600; }

  .pack-desc { color: var(--text-3); font-size: var(--fs-sm); }
</style>
