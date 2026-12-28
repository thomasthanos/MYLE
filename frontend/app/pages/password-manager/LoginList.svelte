<script lang="ts">
  /* What the vault holds, as the search and the filters leave them. Only those in sight are drawn, so thousands of them scroll like ten. */
  import AppWindow from "@lucide/svelte/icons/app-window";
  import ArrowDownAZ from "@lucide/svelte/icons/arrow-down-a-z";
  import Check from "@lucide/svelte/icons/check";
  import Clock from "@lucide/svelte/icons/clock";
  import Copy from "@lucide/svelte/icons/copy";
  import Download from "@lucide/svelte/icons/download";
  import FolderInput from "@lucide/svelte/icons/folder-input";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import KeySquare from "@lucide/svelte/icons/key-square";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import UserKey from "@lucide/svelte/icons/user-key";
  import Users from "@lucide/svelte/icons/users";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import { ANDROID, MOBILE } from "../../../lib/platform";
  import EntryIcon from "./EntryIcon.svelte";
  import FolderField from "./FolderField.svelte";
  import MoveVault from "./MoveVault.svelte";
  import { expiryNote, isLogin, kindOf, labelOf, subtitleOf } from "./kinds";
  import { iconHost, passwords as p, spanOf } from "./state.svelte";
  import type { Summary } from "./api";

  /** `onabove`: the keyboard leaves the list at its top. */
  let { onabove }: { onabove: () => void } = $props();

  /** Fewer than this are simply all drawn. */
  const LONG = 80;
  const GAP = 2;
  const SPARE = 8;
  let scroller = $state<HTMLElement>();
  let rowHeight = $state(58);
  let height = $state(700);
  let top = $state(0);
  let moveTo = $state("");
  let moveOpen = $state(false);
  let vaultOpen = $state(false);
  /** Where a Shift+click starts from. */
  let anchor: string | null = null;

  const total = $derived(p.visible.length);
  const step = $derived(rowHeight + GAP);
  const first = $derived(total > LONG ? Math.max(0, Math.floor(top / step) - SPARE) : 0);
  const last = $derived(total > LONG ? Math.min(total, Math.ceil((top + height) / step) + SPARE) : total);
  const shown = $derived(p.visible.slice(first, last));
  const selectedId = $derived(p.panel.kind === "none" ? null : p.panel.id);
  const allSelected = $derived(total > 0 && p.selected.length === total);

  /** Rows are of one height, which the window's own height decides. */
  function measure(list: HTMLElement) {
    const read = () => {
      const row = list.querySelector<HTMLElement>(".item");
      if (row) rowHeight = row.offsetHeight;
    };
    const sizes = new ResizeObserver(read);
    sizes.observe(list);
    read();
    return () => sizes.disconnect();
  }

  // Another search, filter or order starts at the top.
  $effect(() => {
    void [p.query, p.filter, p.folder, p.kind, p.tag, p.vault, p.sort];
    scroller?.scrollTo({ top: 0 });
  });

  /** Gives a login's row the keyboard, bringing it into sight first. */
  export function focusRow(id: string) {
    const index = p.visible.findIndex((entry) => entry.id === id);
    if (index < 0 || !scroller) return;
    if (index < first || index >= last) {
      scroller.scrollTop = Math.max(0, index * step - height / 2);
      top = scroller.scrollTop;
    }
    requestAnimationFrame(() => scroller?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] .item-main`)?.focus());
  }

  function onKeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    if (!target.classList.contains("item-main") || !total) return;
    const id = target.closest<HTMLElement>("[data-id]")?.dataset.id ?? "";
    if (event.key === "Delete") {
      event.preventDefault();
      void p.remove(p.selecting && p.selected.length ? p.selected : [id]);
      return;
    }
    if (event.key === " " && p.selecting) {
      event.preventDefault();
      p.toggleSelected(id);
      return;
    }
    if (event.key === "Escape" && p.selecting) {
      event.preventDefault();
      p.stopSelecting();
      return;
    }
    const at = p.visible.findIndex((entry) => entry.id === id);
    const next = { ArrowDown: Math.min(total - 1, at + 1), ArrowUp: at - 1, Home: 0, End: total - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    if (next < 0) return onabove();
    const entry = p.visible[next];
    if (p.selecting) focusRow(entry.id);
    else void p.show({ kind: "view", id: entry.id }).then((went) => went && focusRow(entry.id));
  }

  function onRowClick(event: MouseEvent, entry: Summary) {
    if (event.shiftKey && !MOBILE) {
      const from = p.visible.findIndex((e) => e.id === (anchor ?? selectedId));
      const to = p.visible.indexOf(entry);
      const range = p.visible.slice(Math.min(from < 0 ? to : from, to), Math.max(from, to) + 1).map((e) => e.id);
      p.selecting = true;
      p.selected = [...new Set([...p.selected, ...range])];
    } else if (p.selecting || event.ctrlKey || event.metaKey) {
      p.toggleSelected(entry.id);
      anchor = entry.id;
    } else {
      anchor = entry.id;
      void p.show({ kind: "view", id: entry.id });
    }
  }

  const under = (entry: Summary) => !isLogin(entry) ? subtitleOf(entry) : entry.username || iconHost(entry.urls[0] ?? "") || entry.urls[0] || "No user name";
  const isCopied = (id: string, field: string) => p.copied === `${id}:${field}`;
  const needsChange = (entry: Summary) =>
    p.leakOf(entry) ? "This password is in a known leak" : entry.strength === "weak" ? "This password is easy to guess" : entry.reused ? "Another login has the same password" : (expiryNote(entry)?.text ?? null);
  /** The buttons that copy without opening it: a login's user name and password, a card's number. */
  function quick(entry: Summary): { field: string; what: string; secret: boolean }[] {
    const main = kindOf(entry.kind).main;
    const own = entry.fields.find((field) => field.id === main);
    return [
      ...(entry.username ? [{ field: "username", what: "user name", secret: false }] : []),
      ...(entry.hasPassword ? [{ field: "password", what: "password", secret: true }] : []),
      ...(own ? [{ field: own.id, what: labelOf(own), secret: own.hidden }] : []),
    ];
  }
</script>

<div class="head">
  {#if p.selecting}
    <label class="all">
      <input type="checkbox" class="check" checked={allSelected} indeterminate={p.selected.length > 0 && !allSelected} onchange={() => (p.selected = allSelected ? [] : p.visible.map((e) => e.id))} />
      {p.selected.length ? `${p.selected.length} selected` : "Select all"}
    </label>
    <button class="quiet" onclick={() => p.stopSelecting()}>Done</button>
  {:else}
    <button
      class="quiet"
      title={p.sort === "name" ? "By name, favorites first. Click for the latest changes first." : "The latest changes first. Click to sort by name."}
      onclick={() => p.setSort(p.sort === "name" ? "recent" : "name")}
    >
      {#if p.sort === "name"}<ArrowDownAZ size={14} /> By name{:else}<Clock size={14} /> Latest first{/if}
    </button>
    {#if total !== p.entries.length}<span class="count">{total} of {p.entries.length}</span>{/if}
    <button class="quiet" disabled={!total} title="Choose several, to move or delete them together (Ctrl+click works too)" onclick={() => (p.selecting = true)}><ListChecks size={14} /> Select</button>
  {/if}
</div>

{#if total}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <ul
    class="scroll"
    class:selecting={p.selecting}
    aria-label="Saved {p.things}"
    bind:this={scroller}
    bind:clientHeight={height}
    onscroll={() => (top = scroller?.scrollTop ?? 0)}
    onkeydown={onKeydown}
    style:--before="{first * step}px"
    style:--after="{(total - last) * step}px"
    {@attach measure}
  >
    {#each shown as entry, i (entry.id)}
      {@const chosen = p.selected.includes(entry.id)}
      {@const warning = needsChange(entry)}
      {@const copies = MOBILE || p.selecting ? [] : quick(entry)}
      <li class="item" class:open={!p.selecting && selectedId === entry.id} class:chosen data-id={entry.id} aria-setsize={total} aria-posinset={first + i + 1}>
        <button
          class="item-main"
          aria-current={selectedId === entry.id ? "true" : undefined}
          aria-pressed={p.selecting ? chosen : undefined}
          onclick={(event) => onRowClick(event, entry)}
        >
          {#if p.selecting}<span class="tick" class:on={chosen} aria-hidden="true">{#if chosen}<Check size={13} strokeWidth={2.6} />{/if}</span>{/if}
          <EntryIcon {entry} size={36} />
          <span class="text"><strong>{entry.title}</strong><small>{under(entry)}</small></span>
          <span class="marks">
            {#if entry.vault}<span class="shared" title="Shared: {p.spaceOf(entry)?.name ?? ''}"><Users size={13} /></span>{/if}
            {#if entry.apps.length && !MOBILE}<span title="Linked to a Windows program"><AppWindow size={13} /></span>{/if}
            {#if entry.hasTotp}<span title="Has 2FA codes"><ShieldCheck size={13} /></span>{/if}
            {#if !ANDROID && entry.passkeys.length}<span title="Has a passkey"><UserKey size={13} /></span>{/if}
            {#if entry.favorite}<span class="favorite" title="Favorite"><Star size={13} /></span>{/if}
            {#if warning}<span class="warning" class:leaked={p.leakOf(entry) > 0} title={warning}><ShieldAlert size={13} /></span>{/if}
          </span>
        </button>
        {#if copies.length}
          <span class="quick">
            {#each copies as { field, what, secret } (field)}
              <button class="quick-btn" class:done={isCopied(entry.id, field)} title="Copy the {what}{secret ? ` (the clipboard clears in ${spanOf(p.clipboardSeconds)})` : ''}" aria-label="Copy the {what} of {entry.title}" onclick={() => p.copy(entry.id, field)}>
                {#if isCopied(entry.id, field)}<Check size={14} />{:else if secret}<KeySquare size={14} />{:else}<Copy size={14} />{/if}
              </button>
            {/each}
          </span>
        {/if}
      </li>
    {/each}
  </ul>
{:else if p.entries.length}
  <EmptyState icon={Search} title="No matching {p.things}">
    Try other words, or another filter.
    {#snippet actions()}<button class="btn small" onclick={() => p.clearSearch()}>Show all {p.things}</button>{/snippet}
  </EmptyState>
{:else}
  <EmptyState icon={KeyRound} title="Your vault is empty">
    {MOBILE ? "Add a login here, or import your passwords in MYLE on your PC: they come here by themselves." : "Add a login, or bring them all from your browser or another password manager."}
    {#snippet actions()}
      <button class="btn small" onclick={() => p.show({ kind: "edit", id: null })}><Plus size={13} /> New login</button>
      {#if !MOBILE}<button class="btn small" onclick={() => p.show({ kind: "none" }, "import")}><Download size={13} /> Import…</button>{/if}
    {/snippet}
  </EmptyState>
{/if}

{#if p.selecting}
  <div class="bar">
    <Popover align="start" placement="top" bind:open={moveOpen}>
      {#snippet trigger({ toggle })}
        <button class="btn" disabled={!p.selected.length} onclick={toggle}><FolderInput size={14} /> {p.spaces.length ? "Folder…" : "Move to…"}</button>
      {/snippet}
      {#snippet children()}
        <form class="menu move" onsubmit={(event) => { event.preventDefault(); moveOpen = false; void p.move(p.selected, moveTo.trim()); }}>
          <span class="menu-label">Folder</span>
          <FolderField label="Move to folder" bind:value={moveTo} />
          <button class="btn primary" type="submit">{moveTo.trim() ? "Move" : "Take out of folders"}</button>
        </form>
      {/snippet}
    </Popover>
    {#if p.spaces.length}<button class="btn" disabled={!p.selected.length} onclick={() => (vaultOpen = true)}><Users size={14} /> Vault…</button>{/if}
    <button class="btn danger" disabled={!p.selected.length} onclick={() => p.remove(p.selected)}><Trash2 size={14} /> Delete</button>
  </div>
{/if}
{#if vaultOpen}<MoveVault ids={p.selected} onclose={() => (vaultOpen = false)} />{/if}

<style>
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 44px; padding: 6px 10px 6px 12px; border-bottom: 1px solid var(--line); }

  .quiet { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 9px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-sm); transition: background var(--dur-fast), color var(--dur-fast); }

  .quiet:hover:not(:disabled) { background: var(--hover); color: var(--text-1); }

  .quiet:disabled { opacity: 0.45; }

  .count { margin-right: auto; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .all { display: flex; align-items: center; gap: 11px; padding-left: 9px; font-size: var(--fs-sm); }

  .scroll { flex: 1; display: grid; align-content: start; gap: 2px; min-height: 0; margin: 0; padding: 8px; overflow: auto; list-style: none; }

  /* Room above and below for the rows that are not drawn. Not as the list's own padding: that would make the list itself that tall. */
  .item:first-child { margin-top: var(--before); }

  .item:last-child { margin-bottom: var(--after); }

  .item { position: relative; display: flex; align-items: center; min-width: 0; border: 1px solid transparent; border-radius: var(--radius-sm); transition: background var(--dur-fast), border-color var(--dur-fast); }

  .item:hover { background: var(--hover); }

  .item.open { border-color: rgb(var(--accent-rgb) / 0.3); background: var(--selected); }

  .item.chosen { background: var(--selected); }

  .item-main { display: flex; flex: 1; align-items: center; gap: 11px; min-width: 0; min-height: 56px; padding: 8px 12px; border-radius: var(--radius-sm); text-align: left; }

  .item-main:focus-visible { outline-offset: -2px; }

  .tick { display: grid; place-items: center; flex: none; width: 18px; height: 18px; border: 1px solid var(--btn-border); border-radius: 5px; background: var(--check-fill); box-shadow: var(--btn-sheen); color: var(--btn-primary-text); }

  .tick.on { background: var(--btn-primary); }

  .text { display: grid; flex: 1; gap: 2px; min-width: 0; }

  .text > * { overflow: hidden; line-height: 1.25; text-overflow: ellipsis; white-space: nowrap; }

  .text strong { font-size: var(--fs-md); }

  .text small { color: var(--text-3); font-size: var(--fs-sm); }

  .marks { display: flex; flex: none; align-items: center; gap: 8px; color: var(--text-3); }

  .marks > span { display: grid; }

  .favorite { color: var(--warn); }

  .warning { color: var(--warn); }

  .warning.leaked { color: var(--danger); }

  /* The copy buttons take the marks' place while the row is pointed at or has the keyboard. */
  .quick { position: absolute; right: 8px; display: none; gap: 2px; }

  .item:hover .quick,
  .item:focus-within .quick { display: flex; }

  .item:has(.quick):hover .marks,
  .item:has(.quick):focus-within .marks { visibility: hidden; }

  .item:has(.quick):hover .text,
  .item:has(.quick):focus-within .text { margin-right: 24px; }

  .quick-btn { display: grid; place-items: center; width: 30px; height: 30px; border-radius: var(--radius-sm); color: var(--text-2); transition: background var(--dur-fast), color var(--dur-fast); }

  .quick-btn:hover { background: var(--press); color: var(--text-1); }

  .quick-btn.done { color: var(--ok); }

  .bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 12px; border-top: 1px solid var(--line); }

  .move { display: grid; gap: 8px; width: 240px; padding: 6px 10px 10px; }

  .move .menu-label { padding: 4px 0 0; }

  :global(html.mobile) .head { min-height: 48px; }

  :global(html.mobile) .item-main { min-height: 62px; }

  :global(html.mobile) .text strong { font-size: var(--fs-lg); }

  :global(html.mobile) .text small { font-size: var(--fs-md); }

  @media (max-height: 1000px) {
    .item-main { min-height: 48px; padding-block: 5px; }
  }

  @media (max-height: 820px) {
    .head { min-height: 40px; padding-block: 4px; }
    .item-main { min-height: 44px; padding-block: 4px; }
  }
</style>
