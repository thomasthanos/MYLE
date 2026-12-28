<script lang="ts">
  import { onMount } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import History from "@lucide/svelte/icons/history";
  import Image from "@lucide/svelte/icons/image";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import Lock from "@lucide/svelte/icons/lock";
  import AtSign from "@lucide/svelte/icons/at-sign";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import Send from "@lucide/svelte/icons/send";
  import Plus from "@lucide/svelte/icons/plus";
  import Shapes from "@lucide/svelte/icons/shapes";
  import Tag from "@lucide/svelte/icons/tag";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Users from "@lucide/svelte/icons/users";
  import Upload from "@lucide/svelte/icons/upload";
  import Banner from "../../../lib/components/Banner.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { DEVICE, IOS, MOBILE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { shell } from "../../../mobile/shell.svelte";
  import { passwordsApi as api } from "./api";
  import Activity from "./Activity.svelte";
  import Aliases from "./Aliases.svelte";
  import BrowserFilling from "./BrowserFilling.svelte";
  import Devices from "./Devices.svelte";
  import EntryEditor from "./EntryEditor.svelte";
  import Emergency from "./Emergency.svelte";
  import EmergencyNotice from "./EmergencyNotice.svelte";
  import EntryIcon from "./EntryIcon.svelte";
  import EntryView from "./EntryView.svelte";
  import Generator from "./Generator.svelte";
  import ImportGuide from "./ImportGuide.svelte";
  import { KINDS, kindOf } from "./kinds";
  import NewSshKey from "./NewSshKey.svelte";
  import LoginList from "./LoginList.svelte";
  import Overview from "./Overview.svelte";
  import RecentlyDeleted from "./RecentlyDeleted.svelte";
  import SecurityCheck from "./SecurityCheck.svelte";
  import SentLinks from "./SentLinks.svelte";
  import Shared from "./Shared.svelte";
  import SshAgent from "./SshAgent.svelte";
  import { passwords as p, type Filter } from "./state.svelte";
  import SyncStatus from "./SyncStatus.svelte";
  import VaultDialog, { type DialogKind } from "./VaultDialog.svelte";
  import VaultSettings from "./VaultSettings.svelte";
  import WindowsFill from "./WindowsFill.svelte";

  let dialog = $state<DialogKind | null>(null);
  let searchInput = $state<HTMLInputElement>();
  let list = $state<LoginList>();
  let browserOpen = $state(false);
  let choosing = $state(false);
  /** A key is made or read whole, not written in the editor. */
  let sshOpen = $state(false);
  let foldersOpen = $state(false);
  let kindsOpen = $state(false);
  let tagsOpen = $state(false);
  let vaultsOpen = $state(false);
  /** The keys that fill Windows programs; null when others hold them, undefined until known. */
  let hotkey = $state<string | null | undefined>(undefined);

  onMount(() => {
    if (MOBILE) return;
    void api.windowsHotkey().then((label) => (hotkey = label)).catch(() => (hotkey = null));
  });

  const filters: { id: Filter; label: string; title?: string }[] = [
    { id: "all", label: "All" },
    { id: "favorites", label: "Favorites" },
    { id: "totp", label: "2FA", title: "Logins with 2FA codes" },
  ];
  /** A filter with nothing in it is left out, unless it is the one chosen. */
  const shownFilters = $derived(filters.filter((f) => f.id === "all" || p.counts[f.id] > 0 || p.filter === f.id));
  const inFolder = $derived((folder: string) => p.entries.filter((entry) => entry.folder === folder).length);
  const withTag = $derived((tag: string) => p.entries.filter((entry) => entry.tags.some((had) => had.toLowerCase() === tag.toLowerCase())).length);
  /** The kinds there are, in the order they are always in; an unknown one last. */
  const kindsHere = $derived([...KINDS.map((spec) => spec.id as string).filter((id) => p.kinds.has(id)), ...[...p.kinds.keys()].filter((id) => !KINDS.some((spec) => spec.id === id))]);
  const capital = (text: string) => text[0].toUpperCase() + text.slice(1);
  const inVault = $derived((vault: string) => p.entries.filter((entry) => (entry.vault ?? "") === vault).length);
  const vaultLabel = $derived(p.vault === null ? "All vaults" : p.spaces.find((space) => space.id === p.vault)?.name ?? "Only mine");
  const folderLabel = $derived(p.folder === null ? "All folders" : p.folder || "No folder");

  /** Something else has the keyboard: a dialog, or a field being typed in. */
  function busyElsewhere(target: EventTarget | null) {
    if (document.querySelector('[aria-modal="true"], dialog[open], [role="alertdialog"]')) return true;
    return !!(target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable='true']");
  }

  async function search() {
    if (p.screen !== "logins" && !(await p.show({ kind: "none" }))) return;
    requestAnimationFrame(() => {
      searchInput?.focus();
      searchInput?.select();
    });
  }

  /** Ctrl+F or / searches, Ctrl+N adds one more. */
  function onWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.altKey || event.shiftKey) return;
    const ctrl = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (ctrl && key === "f") {
      if (document.querySelector('[aria-modal="true"], dialog[open]')) return;
      event.preventDefault();
      void search();
    } else if (!ctrl && key === "/" && !busyElsewhere(event.target)) {
      event.preventDefault();
      void search();
    } else if (ctrl && key === "n" && !busyElsewhere(event.target)) {
      event.preventDefault();
      add();
    }
  }

  function onSearchKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && p.query) {
      event.preventDefault();
      event.stopPropagation();
      p.query = "";
    } else if (event.key === "ArrowDown" || event.key === "Enter") {
      // Into the list: the first login, opened.
      const first = p.visible[0];
      if (!first) return;
      event.preventDefault();
      void p.show({ kind: "view", id: first.id }).then((went) => went && list?.focusRow(first.id));
    }
  }

  async function pickImport() {
    choosing = true;
    try {
      const preview = await api.importPick();
      if (preview) dialog = { kind: "import", preview };
    } catch (error) {
      toast.error({ title: "That file could not be read", detail: errorMessage(error) });
    } finally {
      choosing = false;
    }
  }

  /** A new one of what the list shows, unless it shows everything. */
  function add(of?: string) {
    const kind = of ?? (p.kind && KINDS.some((spec) => spec.id === p.kind) ? p.kind : "login");
    if (kind === "sshKey") void p.mayLeave().then((may) => (sshOpen = may));
    else void p.show({ kind: "edit", id: null, of: kind });
  }

  function pickFolder(folder: string | null) {
    p.folder = folder;
    foldersOpen = false;
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

<div class="vault">
  {#if p.screen === "settings" && !MOBILE}
    <VaultSettings {hotkey} ondialog={(kind) => (dialog = kind)} onbrowser={() => (browserOpen = true)} />
  {:else if p.screen === "check"}
    <SecurityCheck />
  {:else if p.screen === "activity"}
    <Activity />
  {:else if p.screen === "devices"}
    <Devices />
  {:else if p.screen === "sent"}
    <SentLinks />
  {:else if p.screen === "aliases"}
    <Aliases />
  {:else if p.screen === "emergency"}
    <Emergency />
  {:else if p.screen === "shared"}
    <Shared />
  {:else if p.screen === "ssh" && !MOBILE}
    <SshAgent />
  {:else if p.screen === "deleted"}
    <RecentlyDeleted />
  {:else if p.screen === "import" && !MOBILE}
    <ImportGuide onpick={pickImport} {choosing} />
  {:else}
    <div class="toolbar">
      <SearchField label="Search {p.things}" placeholder={MOBILE ? `Search ${p.things}` : "Search names, user names, websites, notes, tags"} keys={MOBILE ? undefined : ["Ctrl", "F"]} bind:value={p.query} bind:input={searchInput} onkeydown={onSearchKeydown} />
      <Popover align="end">
        {#snippet trigger({ toggle, open })}
          <button class="btn new" class:primary={!p.windowsTarget} title="Add a login, a card, a note…" aria-label="New" aria-haspopup="menu" aria-expanded={open} onclick={toggle}><Plus size={15} /> <span class="label">New</span> <ChevronDown class="label" size={13} /></button>
        {/snippet}
        {#snippet children({ close })}
          <div class="menu kinds" role="menu" aria-label="What to add">
            {#each KINDS as spec (spec.id)}
              <button class="menu-item" role="menuitem" onclick={() => (close(), add(spec.id))}>
                <EntryIcon entry={{ title: spec.one, urls: [], kind: spec.id === "login" ? "new-login" : spec.id }} size={30} />
                <span class="kind-text"><strong>{capital(spec.one)}</strong><small>{spec.about}</small></span>
                {#if !MOBILE && (p.kind ?? "login") === spec.id}<span class="hint">Ctrl N</span>{/if}
              </button>
            {/each}
          </div>
        {/snippet}
      </Popover>
      <Popover align="end">
        {#snippet trigger({ toggle })}<button class="btn square" title="Password generator" aria-label="Password generator" onclick={toggle}><Sparkles size={16} /></button>{/snippet}
        {#snippet children()}<div class="menu"><Generator /></div>{/snippet}
      </Popover>
      {#if MOBILE}
        <Popover align="end">
          {#snippet trigger({ toggle })}<button class="btn square" aria-label="More" onclick={toggle}><Ellipsis size={17} /></button>{/snippet}
          {#snippet children({ close })}
            <div class="menu">
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "check"))}><ShieldCheck size={15} /> Security check</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "activity"))}><History size={15} /> Activity</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "devices"))}><MonitorSmartphone size={15} /> Devices</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "shared"))}><Users size={15} /> Shared vaults</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "emergency"))}><LifeBuoy size={15} /> Emergency access</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "sent"))}><Send size={15} /> Sent by link</button>
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "aliases"))}><AtSign size={15} /> Email aliases</button>
              <button class="menu-item" onclick={() => (close(), (p.selecting = true))}><ListChecks size={15} /> Select {p.things}</button>
              <button class="menu-item" onclick={() => (close(), p.setWebsiteIcons(!p.websiteIcons))}><Image size={15} /> {p.websiteIcons ? "Hide website icons" : "Show website icons"}</button>
              <!-- A phone's master password, quick unlock and lock time are in Settings. -->
              <button class="menu-item" onclick={() => (close(), (shell.settingsOpen = true))}><SettingsIcon size={15} /> Settings…</button>
              {#if IOS}<button class="menu-item" onclick={() => (close(), (dialog = { kind: "apple" }))}><Upload size={15} /> Export for Apple Passwords…</button>{/if}
              <button class="menu-item" onclick={() => (close(), p.show({ kind: "none" }, "deleted"))}><Trash2 size={15} /> Recently deleted</button>
              <button class="menu-item danger" onclick={() => (close(), (dialog = { kind: "deleteAll" }))}><Trash2 size={15} /> Delete everything…</button>
            </div>
          {/snippet}
        </Popover>
      {:else}
        <button class="btn square" class:attention={p.findings.urgent > 0} title={p.findings.urgent ? `Security check: ${p.findings.urgent} worth changing` : "Security check"} aria-label="Security check" onclick={() => p.show({ kind: "none" }, "check")}>
          {#if p.findings.urgent}<ShieldAlert size={16} />{:else}<ShieldCheck size={16} />{/if}
        </button>
        <button class="btn square" title="Sent by link" aria-label="Sent by link" onclick={() => p.show({ kind: "none" }, "sent")}><Send size={16} /></button>
        <button class="btn square" title="Vault settings" aria-label="Vault settings" onclick={() => p.show({ kind: "none" }, "settings")}><SettingsIcon size={16} /></button>
        <button class="btn square" title="Lock now" aria-label="Lock the vault" onclick={() => p.lock()}><Lock size={16} /></button>
      {/if}
    </div>

    <EmergencyNotice />
    {#if p.mishap?.kind === "restored"}
      <Banner tone="warn" title="The vault file was damaged, and MYLE put back an earlier copy" ondismiss={() => (p.mishap = null)}>
        It is from {new Date(p.mishap.at * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}. What you changed after that and had not synced is missing.
      </Banner>
    {/if}
    {#if p.sync.kind === "otherVault"}
      <Banner tone="warn" title="Your account holds a different password vault">
        This {DEVICE}'s vault is not synced. Use the account's vault here, or keep this one only on this {DEVICE}.
        {#snippet actions()}<button class="btn small" onclick={() => p.useAccountVault()}>Use the account's vault…</button>{/snippet}
      </Banner>
    {/if}
    {#if p.damaged > 0}
      <Banner tone="warn" title="{p.damaged} {p.damaged === 1 ? 'item does' : 'items do'} not open with this vault's key">
        {p.damaged === 1 ? "It was" : "They were"} damaged or changed outside MYLE, so {p.damaged === 1 ? "it is" : "they are"} left out and never filled. Import a backup to get {p.damaged === 1 ? "it" : "them"} back.
      </Banner>
    {/if}
    {#if !MOBILE}<WindowsFill {hotkey} />{/if}

    <div class="filters">
      {#each shownFilters as f (f.id)}
        <button class="chip" class:active={p.filter === f.id} aria-pressed={p.filter === f.id} title={f.title} onclick={() => (p.filter = f.id)}>{f.label} <span class="count">{p.counts[f.id]}</span></button>
      {/each}
      {#if p.spaces.length}
        <Popover bind:open={vaultsOpen}>
          {#snippet trigger({ toggle, open })}
            <button class="chip" class:active={p.vault !== null} aria-haspopup="listbox" aria-expanded={open} onclick={toggle}><Users size={13} /> {vaultLabel} <ChevronDown size={13} /></button>
          {/snippet}
          {#snippet children()}
            <div class="menu folders" role="listbox" aria-label="Vault">
              <button class="menu-item" class:active={p.vault === null} role="option" aria-selected={p.vault === null} onclick={() => ((p.vault = null), (vaultsOpen = false))}>All vaults <span class="hint">{p.entries.length}</span></button>
              <button class="menu-item" class:active={p.vault === ""} role="option" aria-selected={p.vault === ""} onclick={() => ((p.vault = ""), (vaultsOpen = false))}><Lock size={14} /> Only mine <span class="hint">{inVault("")}</span></button>
              {#each p.spaces as space (space.id)}
                <button class="menu-item" class:active={p.vault === space.id} role="option" aria-selected={p.vault === space.id} onclick={() => ((p.vault = space.id), (vaultsOpen = false))}><Users size={14} /> <span class="name">{space.name}</span> <span class="hint">{inVault(space.id)}</span></button>
              {/each}
              <button class="menu-item" onclick={() => ((vaultsOpen = false), void p.show({ kind: "none" }, "shared"))}><SettingsIcon size={14} /> People and invitations…</button>
            </div>
          {/snippet}
        </Popover>
      {/if}
      {#if kindsHere.length > 1 || p.kind}
        <Popover bind:open={kindsOpen}>
          {#snippet trigger({ toggle, open })}
            <button class="chip" class:active={p.kind !== null} aria-haspopup="listbox" aria-expanded={open} onclick={toggle}><Shapes size={13} /> {p.kind === null ? "All types" : capital(kindOf(p.kind).many)} <ChevronDown size={13} /></button>
          {/snippet}
          {#snippet children()}
            <div class="menu folders" role="listbox" aria-label="Type">
              <button class="menu-item" class:active={p.kind === null} role="option" aria-selected={p.kind === null} onclick={() => ((p.kind = null), (kindsOpen = false))}>All types <span class="hint">{p.entries.length}</span></button>
              {#each kindsHere as kind (kind)}
                <button class="menu-item" class:active={p.kind === kind} role="option" aria-selected={p.kind === kind} onclick={() => ((p.kind = kind), (kindsOpen = false))}><span class="name">{capital(kindOf(kind).many)}</span> <span class="hint">{p.kinds.get(kind)}</span></button>
              {/each}
            </div>
          {/snippet}
        </Popover>
      {/if}
      {#if p.tags.length}
        <Popover bind:open={tagsOpen}>
          {#snippet trigger({ toggle, open })}
            <button class="chip" class:active={p.tag !== null} aria-haspopup="listbox" aria-expanded={open} onclick={toggle}><Tag size={13} /> {p.tag ?? "All tags"} <ChevronDown size={13} /></button>
          {/snippet}
          {#snippet children()}
            <div class="menu folders" role="listbox" aria-label="Tag">
              <button class="menu-item" class:active={p.tag === null} role="option" aria-selected={p.tag === null} onclick={() => ((p.tag = null), (tagsOpen = false))}>All tags</button>
              {#each p.tags as tag (tag)}
                <button class="menu-item" class:active={p.tag === tag} role="option" aria-selected={p.tag === tag} onclick={() => ((p.tag = tag), (tagsOpen = false))}><Tag size={14} /> <span class="name">{tag}</span> <span class="hint">{withTag(tag)}</span></button>
              {/each}
            </div>
          {/snippet}
        </Popover>
      {/if}
      {#if p.folders.length}
        <Popover bind:open={foldersOpen}>
          {#snippet trigger({ toggle, open })}
            <button class="chip" class:active={p.folder !== null} aria-haspopup="listbox" aria-expanded={open} onclick={toggle}><Folder size={13} /> {folderLabel} <ChevronDown size={13} /></button>
          {/snippet}
          {#snippet children()}
            <div class="menu folders" role="listbox" aria-label="Folder">
              <button class="menu-item" class:active={p.folder === null} role="option" aria-selected={p.folder === null} onclick={() => pickFolder(null)}><FolderOpen size={14} /> All folders <span class="hint">{p.entries.length}</span></button>
              {#each p.folders as folder (folder)}
                <button class="menu-item" class:active={p.folder === folder} role="option" aria-selected={p.folder === folder} onclick={() => pickFolder(folder)}><Folder size={14} /> <span class="name">{folder}</span> <span class="hint">{inFolder(folder)}</span></button>
              {/each}
              {#if inFolder("")}
                <button class="menu-item" class:active={p.folder === ""} role="option" aria-selected={p.folder === ""} onclick={() => pickFolder("")}><Folder size={14} /> No folder <span class="hint">{inFolder("")}</span></button>
              {/if}
            </div>
          {/snippet}
        </Popover>
      {/if}
      <SyncStatus />
    </div>

    <div class="split" class:has-selection={p.panel.kind !== "none"}>
      <div class="list glass"><LoginList bind:this={list} onabove={() => searchInput?.focus()} /></div>
      <div class="panel glass">
        {#if p.panel.kind !== "none"}
          <button class="back" onclick={() => p.show({ kind: "none" })}><ArrowLeft size={15} /> All {p.things}</button>
        {/if}
        {#if p.panel.kind === "edit"}
          {#key `${p.panel.id}:${p.panel.of ?? ""}`}<EntryEditor id={p.panel.id} />{/key}
        {:else}
          <div class="panel-scroll">
            {#if p.panel.kind === "view"}
              {#key p.panel.id}<EntryView id={p.panel.id} />{/key}
            {:else}
              <Overview onbrowser={() => (browserOpen = true)} onbackup={() => (dialog = { kind: "export" })} />
            {/if}
          </div>
        {/if}
      </div>
    </div>
  {/if}
</div>

{#if dialog}
  {#key dialog.kind}<VaultDialog {dialog} onclose={() => (dialog = null)} />{/key}
{/if}
{#if sshOpen}<NewSshKey onclose={() => (sshOpen = false)} />{/if}
{#if browserOpen}
  <BrowserFilling onclose={() => (browserOpen = false)} />
{/if}

<style>
  /* Laid out by its own width, not the window's: the sidebar takes a share. It fills the page's height; the list and the entry scroll inside it. */
  .vault { position: relative; display: flex; flex: 1 1 auto; flex-direction: column; gap: 12px; min-width: 0; min-height: 0; container: vault / inline-size; }

  .toolbar { display: flex; align-items: center; gap: 8px; min-width: 0; }

  .toolbar :global(.btn) { height: var(--field-h); flex: none; }

  .square { width: var(--field-h); padding: 0; }

  .square.attention { color: var(--warn); }

  .menu { min-width: 0; }

  .menu:has(> .menu-item) { min-width: 210px; }

  .menu-item.danger { color: var(--danger); }

  .kinds { min-width: 300px; }

  .kind-text { display: grid; min-width: 0; padding: 2px 0; }

  .kind-text strong { font-weight: 600; line-height: 1.3; }

  .kind-text small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.35; }

  .folders { max-height: min(380px, 60vh); overflow-y: auto; }

  .folders .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .filters { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-width: 0; }

  .filters :global(.sync) { margin-left: auto; }

  /* Whatever height is left: a banner above makes it shorter, never the page longer. */
  .split { display: grid; flex: 1 1 auto; grid-template-columns: minmax(290px, 380px) minmax(0, 1fr); gap: 12px; min-height: 300px; }

  @container vault (min-width: 1100px) {
    .split { grid-template-columns: minmax(340px, 30%) minmax(0, 1fr); }
  }

  @container vault (min-width: 1700px) {
    .split { grid-template-columns: 500px minmax(0, 1fr); }
  }

  .list,
  .panel { display: flex; flex-direction: column; min-width: 0; min-height: 0; }

  .panel-scroll { flex: 1; min-height: 0; padding: clamp(16px, 2.2vw, 32px) clamp(16px, 2.6vw, 38px); overflow: auto; container: entry-panel / inline-size; }

  /* Only on a narrow page, where the list and the entry take turns. */
  .back { display: none; align-items: center; gap: 7px; align-self: flex-start; margin: 10px 0 0 12px; padding: 6px 10px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-sm); }

  .back:hover { background: var(--hover); color: var(--text-1); }

  @container vault (max-width: 760px) {
    .split { grid-template-columns: minmax(0, 1fr); }

    .split.has-selection .list,
    .split:not(.has-selection) .panel { display: none; }

    .back { display: inline-flex; }
  }

  @container vault (max-width: 560px) {
    .toolbar :global(.label) { display: none; }

    .toolbar .btn.new { width: var(--field-h); padding: 0; }
  }

  /* A phone: rows and bars a finger can hit, whatever the screen's height. */
  :global(html.mobile) .vault { --field-h: 46px; }

  :global(html.mobile) .toolbar { position: relative; }

  :global(html.mobile) .toolbar :global(input) { font-size: 16px; }

  :global(html.mobile) .toolbar > :global(.popover) { position: static; }

  :global(html.mobile) .toolbar > :global(.popover > .panel) { left: 0; right: 0; max-height: calc(100dvh - env(safe-area-inset-top) - 150px); overflow: auto; }

  :global(html.mobile) .split { min-height: 0; }

  /* An open entry has the whole screen; the button above it goes back. */
  :global(html.mobile) .vault:has(.split.has-selection) > .toolbar,
  :global(html.mobile) .vault:has(.split.has-selection) > .filters { display: none; }

  @media (max-height: 820px) {
    .vault,
    .split { gap: 10px; }

    .panel-scroll { padding-block: 14px; }
  }
</style>
