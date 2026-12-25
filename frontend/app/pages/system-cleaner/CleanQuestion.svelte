<script lang="ts">
  /* Before anything goes that is not surely left over, or that an open program uses: what goes, and what has to close for it. */
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { formatSize } from "./api";
  import { health, type Finding, type Question } from "./health.svelte";
  import { areOpen, items } from "./health-model";

  let { question }: { question: Question } = $props();

  const { rows, programs, answer } = $derived(question);
  const rest = $derived(rows.filter((f) => !f.blocked).length);
  const them = $derived(programs.length === 1 ? "it" : "them");
  const bytes = $derived(rows.reduce((sum, f) => sum + (f.size ?? 0), 0));
  const files = $derived(rows.some((f) => f.cleanupAction === "recycle"));
  const entries = $derived(rows.some((f) => f.cleanupAction === "deleteKey"));
  function what(f: Finding): string {
    const action = health.overrides[f.id] ?? f.cleanupAction;
    return action === "forceClean" ? "Registry entry and folders" : action === "deleteKey" ? "Registry entry" : f.size === null ? "" : formatSize(f.size);
  }
</script>

<Dialog title="Clean {items(rows.length)}?" icon={Sparkles} width={480} onclose={() => answer(null)}>
  {#if programs.length}
    <Banner tone="warn" title={areOpen(programs)}>MYLE closes {them} first. Save what you have open in {them}.</Banner>
  {/if}
  <ul>
    {#each rows as f (f.id)}<li><span class="text"><strong>{f.title}</strong>{#if !f.recommended && f.reviewReason}<small class="careful" title={f.path}>{f.reviewReason}</small>{:else if f.path}<small title={f.path}>{f.path}</small>{/if}</span><span class="what">{what(f)}</span></li>{/each}
  </ul>
  <p>
    {#if files}{bytes ? formatSize(bytes) : "It"} goes to the Recycle Bin, where you can still get it back.{/if}
    {#if entries}{files ? "Registry entries are" : rows.length === 1 ? "The Registry entry is" : "Registry entries are"} copied first, so the history can put {rows.length === 1 ? "it" : "them"} back.{/if}
  </p>
  {#snippet actions()}
    <button type="button" class="btn ghost" onclick={() => answer(null)}>Cancel</button>
    {#if programs.length && rest}<button type="button" class="btn" title="Cleans the other {items(rest)}" onclick={() => answer("rest")}>Leave {them} open</button>{/if}
    <button type="button" class="btn primary" data-autofocus onclick={() => answer("all")}>{programs.length ? `Close ${them} and clean` : `Clean ${items(rows.length)}`}</button>
  {/snippet}
</Dialog>

<style>
  ul { max-height: min(46vh, 300px); margin: 0; padding: 2px 14px; overflow-y: auto; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: flex; align-items: center; gap: 14px; padding: 8px 0; }

  li + li { border-top: 1px solid var(--line); }

  .text { display: grid; flex: 1; min-width: 0; }

  strong { font-size: var(--fs-md); line-height: 1.4; overflow-wrap: anywhere; }

  small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .careful { color: var(--warn); white-space: normal; }

  .what { flex: none; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }
</style>
