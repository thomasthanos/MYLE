<script lang="ts">
  // The Windows program the hotkey was pressed in: the logins linked to it and what to type into it, or linking a login to it.
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Copy from "@lucide/svelte/icons/copy";
  import Link from "@lucide/svelte/icons/link";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type WindowsMatch } from "./api";
  import { passwords as p } from "./state.svelte";
  import { isLogin } from "./kinds";
  import { errorMessage } from "../../../lib/errors";

  let { hotkey }: { hotkey: string | null | undefined } = $props();

  let matches = $state<WindowsMatch[]>([]);
  let linking = $state(false);
  let query = $state("");
  let busy = $state(false);

  // Asked again when the program or the logins change.
  $effect(() => {
    const target = p.windowsTarget;
    void p.entries;
    if (!target) {
      matches = [];
      linking = false;
      return;
    }
    // Only the newest question's answer counts: an older one may come back last.
    let live = true;
    void api.windowsMatches().then(
      (found) => {
        if (live) matches = found;
      },
      () => {
        if (live) matches = [];
      },
    );
    return () => {
      live = false;
    };
  });

  const rows = $derived(
    matches.flatMap((match) => {
      const entry = p.entry(match.id);
      return entry ? [{ entry, exact: match.exact }] : [];
    }),
  );
  const linked = $derived(new Set(rows.filter((row) => row.exact).map((row) => row.entry.id)));
  const candidates = $derived.by(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return p.entries
      .filter((entry) => isLogin(entry) && !linked.has(entry.id))
      .filter((entry) => {
        const text = [entry.title, entry.username, ...entry.urls].join(" ").toLowerCase();
        return words.every((word) => text.includes(word));
      })
      .slice(0, 6);
  });
  const key = $derived(hotkey ?? "the hotkey");
  /** The program's own name, as its file is written ("Battle.net"). */
  const programName = $derived((p.windowsTarget?.path.split(/[\\/]/).pop() ?? "").replace(/\.exe$/i, ""));

  async function fill(id: string, field: "username" | "password" | "both") {
    busy = true;
    try {
      await api.windowsFill(id, field);
      p.windowsTarget = null;
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      busy = false;
    }
  }

  async function link(id: string) {
    busy = true;
    try {
      await api.windowsLink(id);
      await p.refresh();
      linking = false;
      query = "";
      toast.success(`Linked to ${p.windowsTarget?.exe ?? "the program"}. Fill it in now.`);
    } catch (error) {
      toast.error(errorMessage(error));
    } finally {
      busy = false;
    }
  }

  function newLogin() {
    const target = p.windowsTarget;
    if (!target) return;
    p.panel = { kind: "edit", id: null, program: { exe: target.path, name: programName } };
  }

  const focus = (element: HTMLElement) => element.querySelector("input")?.focus();
</script>

{#if p.windowsTarget}
  <div class="windows-fill">
    <div class="head">
      <AppWindow size={17} />
      <span>
        <strong>Fill in {p.windowsTarget.exe}</strong>
        <small>
          {#if p.windowsTarget.elevated}
            It runs as administrator, so Windows does not let MYLE type into it: copy the values instead.
          {:else}
            Pick what to type into the field you clicked before pressing {key}.
          {/if}
        </small>
        <code class="path" title={p.windowsTarget.path}>{p.windowsTarget.path}</code>
      </span>
      <button class="icon-btn" title="Dismiss" aria-label="Dismiss Windows fill" onclick={() => (p.windowsTarget = null)}><X size={15} /></button>
    </div>

    {#each rows as { entry, exact } (entry.id)}
      <div class="row" class:legacy={!exact}>
        <span class="name">
          <strong>{entry.title}</strong><small>{entry.username || "No user name"}</small>
          {#if !exact}<small class="wrong">Linked by file name only, which is not enough to fill: link it to this program.</small>{/if}
        </span>
        {#if !exact}
          <button class="btn small" disabled={busy} onclick={() => link(entry.id)}><Link size={13} /> Link to this program</button>
        {:else if p.windowsTarget.elevated}
          <button class="btn small" disabled={!entry.username} onclick={() => p.copy(entry.id, "username")}><Copy size={13} /> User name</button>
          <button class="btn small" disabled={!entry.hasPassword} onclick={() => p.copy(entry.id, "password")}><Copy size={13} /> Password</button>
        {:else}
          <button class="btn small primary" disabled={busy || !entry.username || !entry.hasPassword} title="The user name, Tab, then the password" onclick={() => fill(entry.id, "both")}>Fill both</button>
          <button class="btn small" disabled={busy || !entry.username} onclick={() => fill(entry.id, "username")}>User name</button>
          <button class="btn small" disabled={busy || !entry.hasPassword} onclick={() => fill(entry.id, "password")}>Password</button>
        {/if}
      </div>
    {/each}

    {#if !rows.length && !linking}
      <div class="empty">
        <span>No login is linked to <code>{p.windowsTarget.exe}</code> yet.</span>
        <button class="btn small primary" onclick={newLogin}><Plus size={13} /> New login for it</button>
        <button class="btn small" onclick={() => (linking = true)}><Link size={13} /> Link a login…</button>
      </div>
    {:else if !linking}
      <button class="btn small more" onclick={() => (linking = true)}><Link size={12} /> Link another login…</button>
    {/if}

    {#if linking}
      <div class="linking">
        <span class="search" {@attach focus}><SearchField label="Search the login for {programName}" bind:value={query} /></span>
        {#each candidates as entry (entry.id)}
          <div class="row">
            <span class="name"><strong>{entry.title}</strong><small>{entry.username || "No user name"}</small></span>
            <button class="btn small" disabled={busy} onclick={() => link(entry.id)}><Link size={13} /> Link</button>
          </div>
        {:else}
          <p class="note">No login matches. <button class="link" onclick={newLogin}>Make a new one</button></p>
        {/each}
        <button class="btn small more" onclick={() => ((linking = false), (query = ""))}>Cancel</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .windows-fill { display: grid; gap: 10px; padding: 14px 16px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .head,
  .row,
  .empty { display: flex; align-items: center; gap: 8px; }

  .head > :global(svg) { flex: none; margin-right: 4px; color: var(--text-3); }

  .head > span,
  .name { display: grid; flex: 1; min-width: 0; }

  .head strong,
  .name strong { font-size: var(--fs-md); }

  small,
  .empty,
  .note { color: var(--text-3); font-size: var(--fs-sm); }

  .path { overflow: hidden; color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .row { padding: 10px 0 0 29px; border-top: 1px solid var(--line); }

  .wrong { color: var(--warn); }

  .empty { flex-wrap: wrap; padding-left: 29px; }

  .empty span { flex: 1; }

  .more { justify-self: start; margin-left: 29px; }

  .linking { display: grid; gap: 10px; }

  .search { display: flex; margin-left: 29px; }

  .note { margin-left: 29px; }

  @container vault (max-width: 640px) {
    .row { flex-wrap: wrap; padding-left: 0; }

    .name { flex-basis: 100%; }
  }
</style>
