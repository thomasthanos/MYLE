<script lang="ts">
  /* What the vault shows while nothing in it is open: how it stands, and what could be done next. */
  import type { Component } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Download from "@lucide/svelte/icons/download";
  import Globe from "@lucide/svelte/icons/globe";
  import Plus from "@lucide/svelte/icons/plus";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { ago } from "../../../lib/format";
  import { MOBILE } from "../../../lib/platform";
  import { KINDS } from "./kinds";
  import { passwords as p } from "./state.svelte";

  let { onbrowser, onbackup }: { onbrowser: () => void; onbackup: () => void } = $props();

  type Tone = "good" | "warn" | "plain";
  type Row = { icon: Component<{ size?: number | string; strokeWidth?: number | string }>; title: string; text: string; tone: Tone; run: () => void };

  const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;
  const inside = $derived(
    [...KINDS.map((spec) => { const count = p.kinds.get(spec.id); return count && plural(count, spec.one, spec.many); }), p.counts.totp && plural(p.counts.totp, "2FA key"), p.counts.passkeys && plural(p.counts.passkeys, "passkey")].filter(Boolean).join(" · "),
  );
  const rows = $derived.by((): Row[] => {
    const urgent = p.findings.urgent;
    const out: Row[] = [
      {
        icon: urgent ? ShieldAlert : ShieldCheck,
        title: "Security check",
        text: urgent ? `${plural(urgent, "password")} worth changing` : p.leaksCheckedAt ? "Nothing to change, and none was leaked" : "No weak or repeated passwords",
        tone: urgent ? "warn" : "good",
        run: () => void p.show({ kind: "none" }, "check"),
      },
    ];
    if (!MOBILE) {
      out.push(
        {
          icon: Archive,
          title: "Backup",
          text: p.lastBackupAt ? `Last saved ${ago(p.lastBackupAt)}` : "None saved yet",
          tone: p.backupDue === null ? "plain" : "warn",
          run: onbackup,
        },
        { icon: Globe, title: "Browser filling", text: "Fill and save logins on websites", tone: "plain", run: onbrowser },
      );
    }
    out.push({ icon: Trash2, title: "Recently deleted", text: "Bring something back within 30 days", tone: "plain", run: () => void p.show({ kind: "none" }, "deleted") });
    return out;
  });
</script>

<div class="overview">
  {#if p.entries.length}
    <div class="intro">
      <h2>Your vault</h2>
      <p>{inside}</p>
    </div>
    <div class="rows">
      {#each rows as row (row.title)}
        {@const Icon = row.icon}
        <button class="row {row.tone}" onclick={row.run}>
          <span class="tile" aria-hidden="true"><Icon size={18} strokeWidth={1.9} /></span>
          <span class="text"><strong>{row.title}</strong><small>{row.text}</small></span>
          <ChevronRight size={16} aria-hidden="true" />
        </button>
      {/each}
    </div>
    <p class="hint">Choose one from the list to see it, or press <kbd>Ctrl</kbd> <kbd>N</kbd> for a new login. Cards, notes and the rest are under New.</p>
  {:else}
    <div class="intro">
      <h2>Start with one login</h2>
      <p>Add one by hand, or bring them all from your browser or another password manager.</p>
    </div>
    <div class="start">
      <button class="btn primary" onclick={() => p.show({ kind: "edit", id: null })}><Plus size={15} /> New login</button>
      {#if !MOBILE}<button class="btn" onclick={() => p.show({ kind: "none" }, "import")}><Download size={15} /> Import passwords</button>{/if}
    </div>
  {/if}
</div>

<style>
  .overview { display: grid; align-content: center; gap: 20px; width: min(100%, 560px); min-height: 100%; margin: 0 auto; }

  .intro { display: grid; gap: 4px; }

  h2 { font-size: var(--fs-2xl); line-height: 1.25; }

  p { color: var(--text-2); font-size: var(--fs-md); }

  .rows { display: grid; overflow: hidden; border: 1px solid var(--panel-border); border-radius: var(--radius-md); background: var(--surface-fill); box-shadow: var(--surface-depth); }

  .row { display: flex; align-items: center; gap: 14px; min-width: 0; padding: 12px 14px; text-align: left; transition: background var(--dur-fast); }

  .row + .row { border-top: 1px solid var(--line); }

  .row:hover { background: var(--hover); }

  .row:focus-visible { outline-offset: -2px; border-radius: var(--radius-md); }

  .row > :global(svg) { flex: none; color: var(--text-3); }

  .tile { display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .good .tile { color: var(--ok); }

  .warn .tile { color: var(--warn); }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { font-size: var(--fs-lg); }

  .text small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .warn .text small { color: var(--warn); }

  .hint { color: var(--text-3); font-size: var(--fs-sm); }

  .start { display: flex; flex-wrap: wrap; gap: 10px; }

  .start .btn { height: 38px; padding: 0 16px; }

  :global(html.mobile) .hint { display: none; }
</style>
