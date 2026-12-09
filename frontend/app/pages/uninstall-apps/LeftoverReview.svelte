<script lang="ts">
  // What an uninstall left behind, grouped by kind, for the user to pick from.
  // Nothing starts ticked: removing an item is always the user's choice here.
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import { formatBytes } from "../../../lib/format";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { portal } from "../../../lib/portal";
  import { toast } from "../../../lib/toast.svelte";
  import { api, type Finding, type FindingGroup, type FindingLevel, type Preview } from "./api";
  import { uninstallState as feature } from "./state.svelte";

  let { preview, error = "", onClose, onApply }: {
    preview: Preview;
    error?: string;
    onClose: () => void;
    onApply: () => void;
  } = $props();

  const sections: { id: string; label: string; groups: FindingGroup[] }[] = [
    { id: "cache", label: "Cache", groups: ["cache"] },
    { id: "appData", label: "App data", groups: ["appData"] },
    { id: "files", label: "Files and folders", groups: ["files"] },
    { id: "registry", label: "Registry", groups: ["registry"] },
    { id: "services", label: "Services & drivers", groups: ["services"] },
    { id: "tasks", label: "Scheduled tasks", groups: ["tasks"] },
    { id: "firewall", label: "Firewall", groups: ["firewall"] },
  ];
  const levels: Partial<Record<FindingLevel, { label: string; hint: string }>> = {
    veryGood: { label: "Very good", hint: "Very good: clearly left behind by this app." },
    good: { label: "Good", hint: "Good: very likely left behind by this app." },
    questionable: { label: "Questionable", hint: "Questionable: check it before you remove it." },
  };
  let revealing = $state(false);
  let closeButton = $state<HTMLButtonElement>();

  $effect(() => {
    const button = closeButton;
    if (!button) return;
    const frame = requestAnimationFrame(() => button.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  const busy = $derived(feature.locked);
  const selected = $derived(new Set(feature.selected));
  const eligible = $derived(preview.findings.filter(finding => finding.eligible));
  const blocks = $derived(preview.apps
    ? preview.apps.map(app => ({ id: app.id, name: app.name, findings: preview.findings.slice(app.firstFinding, app.firstFinding + app.findingCount) }))
    : [{ id: preview.id, name: "", findings: preview.findings }]);

  function grouped(findings: Finding[]) {
    return sections.map(section => ({
      ...section,
      // Items from an older scan carry no group: they are files.
      findings: findings.filter(finding => section.groups.includes(finding.group ?? "files")
        || (section.id === "files" && !sections.some(known => known.groups.includes(finding.group)))),
    })).filter(section => section.findings.length);
  }

  /** A file or folder on a drive, which File Explorer can show. */
  function locationOf(finding: Finding) {
    const file = !finding.group || finding.group === "files" || finding.group === "cache" || finding.group === "appData";
    return file && /^[a-z]:\\/i.test(finding.label) ? finding.label : null;
  }

  function reasonsOf(finding: Finding) {
    return [levels[finding.level]?.hint, ...(finding.reasons ?? [])].filter(Boolean).join("\n");
  }

  async function reveal(path: string) {
    if (revealing) return;
    revealing = true;
    try {
      await api.reveal(path);
    } catch (problem) {
      toast.error({ title: "Couldn't open the location", detail: problem instanceof Error ? problem.message : String(problem) });
    } finally {
      revealing = false;
    }
  }
</script>

<svelte:window onkeydown={(event) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  if (!busy) onClose();
}} />

<div class="backdrop" role="presentation" {@attach portal} in:fade={{ duration: 140 }}>
<div class="review glass glass--3" role="dialog" aria-modal="true" aria-labelledby="review-title" tabindex="-1"
  {@attach dialogFocus} in:scale={{ start: 0.96, duration: 180, easing: cubicOut }}>
  <div class="heading">
    <div>
      <h2 id="review-title">{preview.apps ? "Leftovers by app" : `Leftovers from ${preview.name}`}</h2>
      {#if preview.findings.length}
        <p>{preview.findings.length} {preview.findings.length === 1 ? "item" : "items"} found{#if eligible.length} · {selected.size} selected{/if}</p>
      {/if}
    </div>
    <button class="icon-btn" type="button" aria-label="Close preview" title="Close preview" disabled={busy}
      bind:this={closeButton} onclick={onClose}><X size={18} /></button>
  </div>
  <div class="review-body">
    {#if error}<p class="notice error" role="alert">{error}</p>{/if}
    <div class="review-tools">
      {#if eligible.length && selected.size !== eligible.length}
        <button class="btn small" type="button" disabled={busy} onclick={() => feature.selectAllCleanupItems()}>Select all</button>
      {/if}
      {#if eligible.some(finding => !finding.needsAdmin)}
        <button class="btn small" type="button" disabled={busy} onclick={() => feature.selectUserItems()}>Select user items</button>
      {/if}
      {#if feature.selected.length}
        <button class="btn small ghost" type="button" disabled={busy} onclick={() => feature.clearCleanupSelection()}>Clear selection</button>
      {/if}
    </div>
    {#if preview.skippedApps}
      <p class="review-note">{preview.skippedApps === 1 ? "MYLE could not check the leftovers for 1 app." : `MYLE could not check the leftovers for ${preview.skippedApps} apps.`}</p>
    {/if}
    {#if !preview.findings.length}
      <p class="empty">{preview.skippedApps ? "No leftovers found in the apps MYLE could check." : "No leftovers found."}</p>
    {:else}
      <div role="region" aria-label={preview.apps ? "Leftovers by app" : "Leftovers"}>
        {#each blocks as block (block.id)}
          {#if block.name}<h3 class="review-app">{block.name}</h3>{/if}
          {#each grouped(block.findings) as section (section.id)}
            <details class="review-group" open>
              <summary>{section.label}<span class="count">{section.findings.length}</span></summary>
              <ul aria-label={section.label}>
                {#each section.findings as finding (finding.id)}
                  {@const location = locationOf(finding)}
                  {@const level = levels[finding.level]}
                  <li class="finding" class:picked={selected.has(finding.id)}>
                    <label>
                      <input type="checkbox" disabled={busy || !finding.eligible} checked={selected.has(finding.id)}
                        onchange={(event) => feature.select(finding.id, event.currentTarget.checked)} />
                      <span class="finding-text">
                        <strong>{finding.label}</strong>
                        {#if finding.detail}<small>{finding.detail}</small>{/if}
                      </span>
                    </label>
                    <div class="finding-meta">
                      {#if level}<span class="tag level" data-level={finding.level} title={reasonsOf(finding)}>{level.label}</span>{/if}
                      {#if typeof finding.sizeBytes === "number"}<span class="tag size">{formatBytes(finding.sizeBytes)}</span>{/if}
                      {#if finding.needsAdmin}<span class="tag admin" title="Windows asks for administrator approval to remove this item.">Needs administrator</span>{/if}
                      {#if finding.containsPersonalData}<span class="tag warn">May contain saved data</span>{/if}
                      {#if !finding.eligible}<span class="tag">Kept</span>{/if}
                      {#if location || finding.tool}
                        <span class="finding-actions">
                          {#if location}
                            <button class="btn small ghost" type="button" disabled={revealing} onclick={() => reveal(location)}><FolderOpen size={13} /> Open location</button>
                          {/if}
                          {#if finding.tool}
                            <button class="btn small ghost" type="button" onclick={() => feature.open(finding.tool ?? "installed")}>Open Windows tool <ExternalLink size={13} /></button>
                          {/if}
                        </span>
                      {/if}
                    </div>
                  </li>
                {/each}
              </ul>
            </details>
          {/each}
        {/each}
      </div>
    {/if}
  </div>
  {#if eligible.length}
    <div class="actions">
      <button class="btn danger" type="button" disabled={busy || !feature.selected.length} onclick={onApply}>
        <Trash2 size={15} /> Remove selected ({feature.selected.length})
      </button>
    </div>
  {/if}
</div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 91; display: grid; place-items: center; padding: 20px; background: var(--scrim); }
  .review {
    display: flex;
    flex-direction: column;
    width: min(660px, 100%);
    max-height: calc(var(--modal-viewport-height, 100vh) - 40px);
    min-height: 0;
    overflow: hidden;
    border-radius: 18px;
  }
  .heading { display: flex; justify-content: space-between; align-items: flex-start; gap: 9px; padding: 17px; border-bottom: 1px solid var(--glass-border); }
  .heading > div { min-width: 0; overflow-wrap: anywhere; }
  h2, h3, p { margin: 0; }
  h2 { font-size: 1.05rem; }
  .heading p { margin-top: 4px; color: var(--text-2); }
  .review-body { flex: 1 1 auto; min-height: 0; overflow: auto; scrollbar-gutter: stable; overscroll-behavior: contain; }
  .notice { margin: 12px 15px 0; padding: 10px 12px; border: 1px solid var(--glass-border); border-radius: 8px; overflow-wrap: anywhere; }
  .notice.error { color: var(--danger); }
  .review-tools { display: flex; gap: 7px; flex-wrap: wrap; padding: 12px 15px; }
  .review-tools:empty { display: none; }
  .review-note { padding: 0 15px 12px; color: var(--text-2); }
  .empty { padding: 12px 15px; color: var(--text-2); }
  .review-app { padding: 11px 15px; background: var(--input-fill); color: var(--text-1); font-size: .94rem; overflow-wrap: anywhere; border-top: 1px solid var(--glass-border); }
  .review-group summary {
    cursor: pointer;
    padding: 9px 15px 7px;
    border-top: 1px solid var(--glass-border);
    color: var(--text-2);
    font-size: .8rem;
    font-weight: 700;
    letter-spacing: .02em;
    text-transform: uppercase;
  }
  .review-group summary .count { margin-inline-start: 7px; }
  .count { padding: 0 6px; border-radius: 5px; background: var(--hover); font-size: .75rem; font-variant-numeric: tabular-nums; letter-spacing: 0; }
  ul { margin: 0; padding: 0; list-style: none; }
  .finding { display: grid; gap: 6px; padding: 9px 15px 10px; border-top: 1px solid var(--glass-border); }
  .finding.picked { background: rgb(var(--accent-rgb) / .07); }
  .finding label { display: flex; align-items: flex-start; gap: 9px; min-width: 0; cursor: pointer; }
  .finding input { margin-top: 1px; }
  .finding-text { display: grid; gap: 2px; min-width: 0; overflow-wrap: anywhere; }
  .finding-text strong { font-weight: 600; font-size: .9rem; color: var(--text-1); }
  .finding-text small { color: var(--text-2); font-size: .8rem; }
  .finding-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; margin-inline-start: 27px; }
  .tag {
    display: inline-flex;
    align-items: center;
    min-height: 20px;
    padding: 1px 7px;
    border-radius: 6px;
    color: var(--text-2);
    background: var(--hover);
    font-size: .74rem;
    font-weight: 600;
    white-space: nowrap;
  }
  .tag.size { font-variant-numeric: tabular-nums; }
  .tag.level { cursor: help; }
  .tag.level[data-level="veryGood"] { color: var(--ok); background: color-mix(in srgb, var(--ok) 14%, transparent); }
  .tag.level[data-level="good"] { color: rgb(var(--accent-soft-rgb)); background: rgb(var(--accent-rgb) / .14); }
  .tag.level[data-level="questionable"], .tag.warn { color: var(--warn); background: color-mix(in srgb, var(--warn) 13%, transparent); }
  .tag.admin { color: var(--text-1); border: 1px solid var(--glass-border); background: transparent; }
  .finding-actions { display: inline-flex; flex-wrap: wrap; gap: 4px; margin-inline-start: auto; }
  .actions { display: flex; justify-content: flex-end; padding: 13px 17px; border-top: 1px solid var(--glass-border); }
  @media (max-height: 560px) {
    .heading, .actions { padding-block: 10px; }
  }
</style>
