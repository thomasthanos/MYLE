<script lang="ts">
  import { onMount } from "svelte";
  import Lock from "@lucide/svelte/icons/lock";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Package from "@lucide/svelte/icons/package";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Banner from "../../../../lib/components/Banner.svelte";
  import EmptyState from "../../../../lib/components/EmptyState.svelte";
  import SearchField from "../../../../lib/components/SearchField.svelte";
  import Select from "../../../../lib/components/Select.svelte";
  import { confirm } from "../../../../lib/confirm.svelte";
  import type { InventoryItem, Listing } from "../api";
  import FeaturePanel from "../FeaturePanel.svelte";
  import { euros, filterItems, ITEM_SORTS, kindLabel, parseEuros, plural, requestedPrice, untilText, validMinimum, type ItemFilter } from "../model";
  import { steamAutomationState as page, type BulkKind } from "../state.svelte";
  import Skeleton from "../../../../lib/components/Skeleton.svelte";

  const FILTERS: { value: ItemFilter; label: string }[] = [
    { value: "all", label: "All" },
    { value: "card", label: "Cards" },
    { value: "foil", label: "Foil" },
    { value: "background", label: "Backgrounds" },
    { value: "emoticon", label: "Emoticons" },
    { value: "booster", label: "Boosters" },
    { value: "duplicates", label: "Duplicates" },
    { value: "locked", label: "Locked" },
    { value: "onSale", label: "On sale" },
  ];

  let now = $state(Date.now() / 1000);
  const all = $derived(page.inventory ?? []);
  const onSaleView = $derived(page.itemFilter === "onSale");
  const busy = $derived(!!page.job);
  const ready = $derived(page.listingsKnown && !busy && !page.inventoryLoading);
  const selectedItems = $derived(page.bulkItems("selected"));
  const shownItems = $derived(page.bulkItems("all"));
  const duplicateItems = $derived(page.bulkItems("duplicates"));
  const autoOn = $derived(page.settings?.inventoryOn ?? false);
  const panelDetail = $derived.by(() => {
    const floor = euros(page.settings?.minimumCents ?? 5);
    const next = autoOn && page.status?.inventory.nextAt ? ` Next run ${untilText(page.status.inventory.nextAt, now)}.` : "";
    return `Every 6 hours MYLE lists your spare cards just under the cheapest price, never below ${floor}. One of each is always kept.${next}`;
  });

  function countOf(filter: ItemFilter): number {
    return filter === "onSale" ? page.listings.length : filterItems(all, filter, "", page.marks).length;
  }

  async function bulk(kind: BulkKind, count: number, title: string, label: string) {
    const warning = kind === "duplicates" ? "One of each card is kept." : "This can include your last copy of a card.";
    const message = `${plural(count, "item")} will go on the Steam Market at the price you typed, or just under the cheapest listing where you typed none. ${warning} Each one still needs confirming in Steam Guard.`;
    if (await confirm({ title, message, confirmLabel: "List items", danger: true })) void page.listBulk(kind, label);
  }

  async function removeAll() {
    const count = plural(page.listings.length, "listing");
    if (await confirm({ title: "Remove your listings?", message: `${count} will come off the Steam Market and the items will go back to your inventory.`, confirmLabel: "Remove listings", danger: true })) void page.removeListings([...page.listings]);
  }

  function setMinimum(text: string) {
    const cents = parseEuros(text);
    if (cents !== null && validMinimum(cents)) void page.change({ minimumCents: cents });
  }

  function priceBad(item: InventoryItem): boolean {
    return requestedPrice(page.prices[item.assetId]) === "invalid";
  }

  onMount(() => {
    void page.loadInventory(false);
    const clock = setInterval(() => (now = Date.now() / 1000), 15_000);
    return () => clearInterval(clock);
  });
</script>

{#if page.settings}
  <FeaturePanel title="Sell duplicates automatically" detail={panelDetail} active={autoOn}>
    <label class="floor">Never below<input class="input" type="text" inputmode="decimal" aria-label="Lowest price for automatic selling, in euros" value={euros(page.settings.minimumCents)} onchange={(event) => setMinimum(event.currentTarget.value)} /></label>
    <input class="switch" type="checkbox" aria-label="Sell duplicates automatically" checked={autoOn} onchange={(event) => void page.change({ inventoryOn: event.currentTarget.checked })} />
  </FeaturePanel>
{/if}

<div class="chips" role="group" aria-label="Show">
    {#each FILTERS as filter (filter.value)}
      <button class="chip" class:active={page.itemFilter === filter.value} type="button" aria-pressed={page.itemFilter === filter.value} onclick={() => (page.itemFilter = filter.value)}>{filter.label}<span class="count">{countOf(filter.value)}</span></button>
    {/each}
</div>

<div class="row">
  {#if onSaleView}
    <span class="grow"></span>
    <button class="btn" type="button" disabled={busy || page.listings.length === 0} onclick={() => void removeAll()}>Remove all listings</button>
  {:else}
    <span class="search"><SearchField main label="Search your inventory" bind:value={page.itemQuery} /></span>
    <Select bind:value={page.itemSort} options={ITEM_SORTS} ariaLabel="Sort by" />
    <span class="grow"></span>
    {#if selectedItems.length > 0}
      <button class="btn primary" type="button" disabled={!ready} onclick={() => void bulk("selected", selectedItems.length, "List the selected items?", "Listing selected items")}>List selected ({selectedItems.length})</button>
    {/if}
    <button class="btn" type="button" disabled={!ready || duplicateItems.length === 0} onclick={() => void bulk("duplicates", duplicateItems.length, "List your duplicates?", "Listing duplicates")}>List duplicates ({duplicateItems.length})</button>
    <button class="btn" type="button" disabled={!ready || shownItems.length === 0} onclick={() => void bulk("all", shownItems.length, "List everything shown?", "Listing items")}>List all ({shownItems.length})</button>
  {/if}
  <button class="icon-btn" type="button" aria-label="Read the inventory again" title="Read the inventory again" disabled={page.inventoryLoading || busy} onclick={() => void page.loadInventory(true)}><RefreshCw size={15} /></button>
</div>

{#if page.inventoryError}
  <Banner tone="bad">{page.inventoryError}{#snippet actions()}<button class="btn small" type="button" onclick={() => void page.loadInventory(true)}>Try again</button>{/snippet}</Banner>
{:else if page.inventoryLoading && all.length === 0}
  <Skeleton shape="cards" count={9} label="Reading your inventory from Steam" />
{:else if onSaleView && page.listings.length === 0}
  <EmptyState icon={Package} title="Nothing on sale">What MYLE lists on the Steam Market shows here until it is sold.</EmptyState>
{:else if onSaleView}
  <div class="items">
    {#each page.listings as listing (listing.listingId)}{@render forSale(listing)}{/each}
  </div>
{:else if page.shownItems.length === 0}
  <EmptyState icon={Package} title={all.length ? "No item matches" : "Your inventory is empty"} />
{:else}
  <div class="items">
    {#each page.shownItems as item (item.assetId)}{@render entry(item)}{/each}
  </div>
{/if}

{#snippet art(url: string | null)}
  {#if url}<img src={url} alt="" loading="lazy" decoding="async" />{:else}<span class="blank"><Package size={20} /></span>{/if}
{/snippet}

{#snippet entry(item: InventoryItem)}
  {@const locked = page.locked.has(item.assetId)}
  {@const sale = page.onSale.has(item.assetId)}
  {@const lowest = page.lowestOf(item.hashName, now)}
  {@const canPick = !locked && !sale}
  <article class="item surface" class:picked={page.selected.has(item.assetId)}>
    <div class="top">
      <input class="check" type="checkbox" aria-label={`Select ${item.name}`} checked={page.selected.has(item.assetId)} disabled={!canPick} onchange={() => page.toggleSelected(item.assetId)} />
      {@render art(item.iconUrl)}
      <div class="meta"><b title={item.name}>{item.name}</b><span title={item.game}>{item.game}</span><small>{kindLabel(item.kind)}</small></div>
      <button class="icon-btn" class:active={locked} type="button" aria-pressed={locked} aria-label={locked ? `Unlock ${item.name}` : `Lock ${item.name}`} title={locked ? "Locked: it will never be sold" : "Lock it so it is never sold"} onclick={() => page.toggleLocked(item.assetId)}>{#if locked}<Lock size={14} />{:else}<LockOpen size={14} />{/if}</button>
    </div>
    {#if sale}
      <p class="sale">On sale</p>
    {:else}
      <div class="price">
        <input class="input" class:bad={priceBad(item)} type="text" inputmode="decimal" placeholder={lowest && lowest.cents !== null ? euros(lowest.cents) : "Market price"} title="Leave empty to sell just under the cheapest listing" aria-label={`Price for ${item.name}, in euros`} aria-invalid={priceBad(item)} disabled={locked} bind:value={page.prices[item.assetId]} />
        <button class="btn small" type="button" disabled={busy || locked || priceBad(item)} onclick={() => void page.listItems([item], "Listing")}>List</button>
      </div>
      <button class="link" type="button" disabled={page.pricing.has(item.assetId)} onclick={() => void page.lookupPrice(item)}>{page.pricing.has(item.assetId) ? "Checking…" : lowest ? (lowest.cents === null ? "No market price" : `Cheapest now ${euros(lowest.cents)}`) : "Check the Market price"}</button>
    {/if}
  </article>
{/snippet}

{#snippet forSale(listing: Listing)}
  <article class="item surface">
    <div class="top">
      {@render art(listing.iconUrl)}
      <div class="meta"><b title={listing.name}>{listing.name || "Unknown item"}</b><span>{euros(listing.buyerCents)}</span><small class:waiting={listing.waitingConfirmation}>{listing.waitingConfirmation ? "Waiting for Steam Guard" : "On sale"}</small></div>
    </div>
    <div class="price end"><button class="btn small" type="button" disabled={busy} onclick={() => void page.removeListings([listing])}>Remove</button></div>
  </article>
{/snippet}

<style>
  .floor { display: inline-flex; align-items: center; gap: 9px; color: var(--text-2); font-size: var(--fs-md); }

  .floor .input { width: 76px; text-align: right; }

  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .grow { flex: 1 1 0; }

  .search { display: flex; flex: 0 1 280px; min-width: 180px; }

  .items { display: grid; grid-template-columns: repeat(auto-fill, minmax(236px, 1fr)); gap: 10px; }

  .item { min-width: 0; padding: 12px; content-visibility: auto; contain-intrinsic-size: auto 236px auto 140px; }

  .item.picked { border-color: rgb(var(--accent-rgb) / 0.6); }

  .top { display: flex; gap: 11px; align-items: center; }

  img,
  .blank { flex: none; width: 54px; height: 62px; border-radius: var(--radius-xs); background: var(--well); object-fit: contain; }

  .blank { display: grid; place-items: center; color: var(--text-3); }

  .meta { display: grid; flex: 1; min-width: 0; }

  .meta > * { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }

  .meta b { font-size: var(--fs-md); }

  .meta span { color: var(--text-2); font-size: var(--fs-sm); }

  .meta small { color: var(--text-3); font-size: var(--fs-sm); }

  .meta .waiting { color: var(--warn); }

  .sale { margin-top: 12px; color: var(--ok); font-size: var(--fs-sm); font-weight: 700; text-align: center; }

  .price { display: flex; gap: 6px; align-items: center; margin-top: 11px; }

  .price.end { justify-content: flex-end; }

  .price .input { flex: 1; min-width: 0; height: var(--btn-h-small); text-align: right; }

  .price .input.bad { border-color: var(--danger); }

  .item > .link { display: block; width: 100%; margin-top: 8px; font-size: var(--fs-sm); text-align: center; }

  .item > .link:disabled { color: var(--text-3); cursor: progress; }
</style>
