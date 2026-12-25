<script lang="ts">
  // The project's releases on GitHub: edit their notes, delete some (and their tags, if asked), or combine several into one set of notes; and the tags no release uses, to delete on their own.
  import { onMount, untrack } from "svelte";
  import Combine from "@lucide/svelte/icons/combine";
  import Download from "@lucide/svelte/icons/download";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Rocket from "@lucide/svelte/icons/rocket";
  import Tag from "@lucide/svelte/icons/tag";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { confirm } from "../../../lib/confirm.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { githubReleasesApi as api, messageOf, type Deleted, type EntryStatus, type LoneTag, type Release } from "./api";
  import { githubReleases as gr, type ListItem } from "./state.svelte";
  import { ago } from "../../../lib/format";
  let { item, entry }: { item: ListItem; entry: EntryStatus } = $props();
  const repoId = $derived(item.repo.id);
  let releases = $state<Release[] | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let all = $state(untrack(() => !entry.monorepo));
  let picked = $state<number[]>([]);
  let deleteTags = $state(false);
  let working = $state(false);
  let combining = $state(false);
  let view = $state<"releases" | "tags">("releases");
  let tags = $state<LoneTag[] | null>(null);
  let tagsError = $state<string | null>(null);
  let pickedTags = $state<string[]>([]);
  /** The release being edited (or the combined notes being saved), and how it was. */
  let editor = $state<{ id: number; title: string; notes: string; prerelease: boolean; combined: number[] | null; before: string } | null>(null);
  const words = (title: string, notes: string) => JSON.stringify([title, notes]);
  const editing = $derived(editor && (releases ?? []).find((r) => r.id === editor!.id)?.tagName);

  async function leaveEditor() {
    if (!editor) return;
    const same = words(editor.title, editor.notes) === editor.before;
    if (!same && !(await confirm({ title: "Leave without saving?", message: "What you wrote is not on GitHub yet.", confirmLabel: "Leave", cancelLabel: "Keep writing", danger: true }))) return;
    editor = null;
  }
  onMount(() => {
    void load();
  });
  async function load() {
    if (!gr.page?.account) {
      error = "Connect your GitHub account to see the releases.";
      return;
    }
    loading = true;
    const lone = loadTags();
    try {
      releases = await api.listReleases(repoId);
      error = null;
      picked = picked.filter((id) => releases!.some((r) => r.id === id));
    } catch (e) {
      error = messageOf(e);
    } finally {
      await lone;
      loading = false;
    }
  }
  async function loadTags() {
    try {
      tags = await api.loneTags(repoId);
      tagsError = null;
      pickedTags = pickedTags.filter((name) => tags!.some((t) => t.name === name));
    } catch (e) {
      tagsError = messageOf(e);
    }
  }
  /** This app's releases: its own tags, and the shared v… tags before them. */
  function mine(release: Release): boolean {
    if (!entry.monorepo) return true;
    if (release.tagName.startsWith(entry.tagPrefix)) return true;
    return entry.lastTag?.legacy === true && /^v\d/.test(release.tagName) && release.tagName.split(".")[0] === entry.lastTag.name.split(".")[0];
  }
  /** The same for a tag. */
  function mineTag(name: string): boolean {
    if (!entry.monorepo || name.startsWith(entry.tagPrefix)) return true;
    return entry.lastTag?.legacy === true && /^v\d/.test(name) && name.split(".")[0] === entry.lastTag.name.split(".")[0];
  }
  const shown = $derived((releases ?? []).filter((r) => all || mine(r)));
  const shownTags = $derived((tags ?? []).filter((t) => all || mineTag(t.name)));
  const pickedLone = $derived(shownTags.filter((t) => pickedTags.includes(t.name)));
  const allTagsPicked = $derived(shownTags.length > 0 && pickedLone.length === shownTags.length);
  function toggleTag(name: string) {
    pickedTags = pickedTags.includes(name) ? pickedTags.filter((n) => n !== name) : [...pickedTags, name];
  }
  function where(tag: LoneTag): string {
    return tag.local && tag.remote ? "on GitHub and this PC" : tag.remote ? "only on GitHub" : "only on this PC";
  }
  async function removeTags(names: string[]) {
    const list = shownTags.filter((t) => names.includes(t.name));
    if (!list.length) return;
    const listed = list.slice(0, 15).map((t) => t.name).join(", ") + (list.length > 15 ? ` and ${list.length - 15} more` : "");
    const ok = await confirm({
      title: list.length === 1 ? `Delete the tag ${list[0].name}?` : `Delete ${list.length} tags?`,
      message: `${listed}. No release uses ${list.length === 1 ? "it" : "them"}; ${list.length === 1 ? "it is" : "they are"} deleted on GitHub and on this PC. Links to ${list.length === 1 ? "it" : "them"} stop working. This can't be undone.`,
      confirmLabel: list.length === 1 ? "Delete tag" : `Delete ${list.length} tags`,
      danger: true,
    });
    if (!ok) return;
    working = true;
    try {
      const results = await api.deleteTags(repoId, list.map((t) => t.name));
      const done = results.filter((r) => !r.error && (r.remoteDeleted || r.localDeleted)).length;
      if (done) toast.success(`Deleted ${done} ${done === 1 ? "tag" : "tags"}.`);
      for (const f of results.filter((r) => r.error)) toast.error(`${f.tag}: ${f.error}`);
      pickedTags = [];
      await loadTags();
      void gr.refresh(repoId);
    } catch (e) {
      toast.error(messageOf(e));
    } finally {
      working = false;
    }
  }
  const pickedReleases = $derived(shown.filter((r) => picked.includes(r.id)));
  function toggle(id: number) {
    picked = picked.includes(id) ? picked.filter((p) => p !== id) : [...picked, id];
  }
  async function remove(ids: number[]) {
    const list = (releases ?? []).filter((r) => ids.includes(r.id));
    if (!list.length) return;
    const names = list.map((r) => r.tagName).join(", ");
    const ok = await confirm({
      title: list.length === 1 ? `Delete the release ${list[0].tagName}?` : `Delete ${list.length} releases?`,
      message: `${names}. ${deleteTags ? "Their tags are deleted too, on GitHub and here." : "Their tags stay."} Downloads of their files stop working. This can't be undone.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    working = true;
    try {
      const results = await api.deleteReleases(repoId, ids, deleteTags);
      const done = results.filter((r) => r.ok).length;
      if (done) toast.success(`Deleted ${done} ${done === 1 ? "release" : "releases"}.`);
      for (const f of results.filter((r) => r.error)) toast.error(`${f.tag || f.releaseId}: ${f.error}`);
      for (const kept of results.filter((r) => r.tagKept)) toast.info(`${kept.tag}: ${kept.tagKept}`);
      picked = [];
      await load();
      void gr.loadRemote(repoId);
      if (deleteTags) void gr.refresh(repoId);
    } catch (e) {
      toast.error(messageOf(e));
    } finally {
      working = false;
    }
  }
  function edit(release: Release) {
    const title = release.name ?? release.tagName, notes = release.body ?? "";
    editor = { id: release.id, title, notes, prerelease: release.prerelease, combined: null, before: words(title, notes) };
  }
  async function save() {
    if (!editor) return;
    if (editor.combined) return saveCombined();
    working = true;
    try {
      const updated = await api.updateRelease(repoId, editor.id, editor.title.trim(), editor.notes, editor.prerelease);
      releases = (releases ?? []).map((r) => (r.id === updated.id ? updated : r));
      editor = null;
      toast.success(`Saved ${updated.tagName}.`);
    } catch (e) {
      toast.error(messageOf(e));
    } finally {
      working = false;
    }
  }
  /** The releases a combine deletes (all picked but the one getting the notes). */
  const combineOthers = $derived(editor?.combined ? (releases ?? []).filter((r) => editor!.combined!.includes(r.id) && r.id !== editor!.id) : []);
  /** Why a release's tag stays when its release goes, if it does. */
  function tagStays(release: Release, target: Release, combined: number[]): string | null {
    if (release.tagName === target.tagName) return `the combined release uses it`;
    if ((releases ?? []).some((r) => r.tagName === release.tagName && !combined.includes(r.id))) return "another release uses it";
    return null;
  }
  /** What a combine couldn't delete, to try again. */
  let leftovers = $state<{ targetId: number; targetTag: string; failures: Deleted[] } | null>(null);
  let retrying = $state(false);
  function report(results: Deleted[], targetId: number, targetTag: string, combinedInto: string | null) {
    const failures = results.filter((d) => d.error);
    const releasesGone = results.filter((d) => d.ok && d.releaseId).length;
    const tagsGone = results.filter((d) => d.tagDeleted).length;
    if (combinedInto) {
      toast.success(
        `Combined into ${combinedInto}. Deleted ${releasesGone} ${releasesGone === 1 ? "release" : "releases"} and ${tagsGone} ${tagsGone === 1 ? "tag" : "tags"}.`,
      );
    } else if (releasesGone || tagsGone) {
      toast.success(`Deleted ${releasesGone ? `${releasesGone} ${releasesGone === 1 ? "release" : "releases"}` : ""}${releasesGone && tagsGone ? " and " : ""}${tagsGone ? `${tagsGone} ${tagsGone === 1 ? "tag" : "tags"}` : ""}.`);
    }
    for (const kept of results.filter((d) => d.tagKept)) toast.info(`${kept.tag}: ${kept.tagKept}`);
    leftovers = failures.length ? { targetId, targetTag, failures } : null;
  }
  async function saveCombined() {
    if (!editor?.combined) return;
    const combined = editor.combined;
    const target = (releases ?? []).find((r) => r.id === editor!.id);
    if (!target) return;
    const others = combineOthers;
    const lines = others.map((r) => {
      const stays = tagStays(r, target, combined);
      const name = r.name && r.name !== r.tagName ? `${r.name} (${r.tagName})` : r.tagName;
      return stays ? `• ${name}: the release only; its tag stays (${stays})` : `• ${name}: the release and its tag ${r.tagName}`;
    });
    const ok = await confirm({
      title: `Combine ${combined.length} releases into ${target.tagName}?`,
      message:
        `${target.tagName} gets the combined title and notes, and keeps its tag.\n\n` +
        `Then ${others.length === 1 ? "this is" : `these ${others.length} are`} deleted, on GitHub and on this PC:\n${lines.join("\n")}\n\n` +
        `If saving the notes fails, nothing is deleted. Downloads of the deleted releases' files stop working. This can't be undone.`,
      confirmLabel: `Save and delete ${others.length}`,
      danger: true,
    });
    if (!ok || !editor) return;
    working = true;
    try {
      const result = await api.combine(repoId, target.id, editor.title.trim(), editor.notes, editor.prerelease, others.map((r) => r.id));
      editor = null;
      picked = [];
      report(result.deleted, result.release.id, result.release.tagName, result.release.tagName);
      await load();
      void gr.loadRemote(repoId);
      void gr.refresh(repoId);
    } catch (e) {
      // Nothing was deleted: the editor stays open with the notes.
      toast.error(messageOf(e));
    } finally {
      working = false;
    }
  }
  async function retryLeftovers() {
    if (!leftovers) return;
    const { targetId, targetTag, failures } = leftovers;
    retrying = true;
    try {
      const results = await api.combineRetry(
        repoId,
        targetId,
        failures.filter((d) => !d.ok && d.releaseId).map((d) => d.releaseId),
        failures.filter((d) => d.ok && !d.tagDeleted && !d.tagKept && d.tag).map((d) => d.tag),
      );
      report(results, targetId, targetTag, null);
      await load();
      void gr.refresh(repoId);
    } catch (e) {
      toast.error(messageOf(e));
    } finally {
      retrying = false;
    }
  }
  function combine() {
    // The notes go on the newest one.
    const byDate = [...pickedReleases].sort((a, b) => Date.parse(b.publishedAt ?? b.createdAt ?? "") - Date.parse(a.publishedAt ?? a.createdAt ?? "") || 0);
    const ids = byDate.map((r) => r.id);
    if (ids.length < 2) return;
    const newest = byDate[0];
    void gr.ai({
      run: (provider) => api.aiCombine(repoId, ids, provider),
      apply: (notes) => {
        editor = { id: newest.id, title: notes.title ?? newest.name ?? newest.tagName, notes: notes.notes, prerelease: newest.prerelease, combined: ids, before: "" };
      },
      setBusy: (value) => (combining = value),
    });
  }
  const views = $derived([
    { id: "releases", label: "Releases", count: releases && shown.length },
    { id: "tags", label: "Tags without a release", icon: Tag, count: tags && shownTags.length, attention: true, title: "A failed or abandoned release leaves its tag behind" },
  ] as const);
  const downloads = (r: Release) => r.assets.reduce((sum, a) => sum + a.downloadCount, 0);
</script>
<div class="history">
  <div class="bar">
    <Tabs small group="history" label="Show" tabs={views} value={view} onchange={(id) => (view = id)} />
    {#if entry.monorepo}<label class="opt"><input type="checkbox" class="switch" bind:checked={all} /> All of {item.repo.name}</label>{/if}
    <span class="grow"></span>
    <button class="icon-btn" aria-label="Refresh" title="Refresh" disabled={loading} onclick={() => void load()}><RefreshCw size={15} class={loading ? "spin" : ""} /></button>
  </div>

  {#snippet problem(text: string)}
    <Banner tone={gr.page?.account ? "bad" : "info"}>
      {text}
      {#snippet actions()}
        {#if gr.page?.account}<button class="btn small" onclick={() => void load()}>Try again</button>
        {:else}<button class="btn small primary" onclick={() => (gr.settingsOpen = "account")}>Connect GitHub</button>{/if}
      {/snippet}
    </Banner>
  {/snippet}

  <div class="view" id="history-{view}-panel" role="tabpanel" aria-labelledby="history-{view}-tab">
    {#if view === "tags"}
      {#if tagsError}
        {@render problem(tagsError)}
      {:else if !tags}
        <Skeleton shape="list" label="Loading the tags" />
      {:else if !shownTags.length}
        <EmptyState icon={Tag} title="Every tag has a release" />
      {:else}
        <div class="picked-bar">
          <label class="opt">
            <input type="checkbox" class="check" checked={allTagsPicked} indeterminate={pickedLone.length > 0 && !allTagsPicked} onchange={() => (pickedTags = allTagsPicked ? [] : shownTags.map((t) => t.name))} aria-label="Pick all" />
            {pickedLone.length ? `${pickedLone.length} of ${shownTags.length} picked` : `Pick all ${shownTags.length}`}
          </label>
          <span class="grow"></span>
          <button class="btn small danger" disabled={working || !pickedLone.length} onclick={() => void removeTags(pickedLone.map((t) => t.name))}>
            {#if working}<LoaderCircle size={13} class="spin" />{:else}<Trash2 size={13} />{/if} Delete {pickedLone.length || ""} {pickedLone.length === 1 ? "tag" : "tags"}
          </button>
        </div>
        <ul class="list">
          {#each shownTags as t (t.name)}
            <li class:picked={pickedTags.includes(t.name)}>
              <input type="checkbox" class="check" checked={pickedTags.includes(t.name)} onchange={() => toggleTag(t.name)} aria-label="Pick {t.name}" />
              <div class="text">
                <strong><code>{t.name}</code></strong>
                <small>{where(t)}{t.date ? ` · ${ago(t.date)}` : ""}</small>
              </div>
              <button class="icon-btn" title="Delete this tag" aria-label="Delete {t.name}" disabled={working} onclick={() => void removeTags([t.name])}><Trash2 size={14} /></button>
            </li>
          {/each}
        </ul>
      {/if}
    {:else}
      {#if picked.length}
        <div class="picked-bar">
          <span>{pickedReleases.length} picked</span>
          <label class="opt"><input type="checkbox" class="check" bind:checked={deleteTags} /> Delete their tags too</label>
          <span class="grow"></span>
          <button class="btn small" disabled={pickedReleases.length < 2 || combining || working} onclick={() => (gr.aiReady ? combine() : (gr.settingsOpen = "ai"))} title="One set of notes from the picked releases, on the newest one. The others and their tags are deleted then; you confirm first.">
            {#if combining}<LoaderCircle size={13} class="spin" />{:else}<Combine size={13} />{/if} Combine
          </button>
          <button class="btn small danger" disabled={working} onclick={() => void remove(pickedReleases.map((r) => r.id))}><Trash2 size={13} /> Delete</button>
          <button class="icon-btn" title="Pick none" aria-label="Pick none" onclick={() => (picked = [])}><X size={14} /></button>
        </div>
      {/if}

      {#if leftovers}
        <Banner tone="bad" title="Combining into {leftovers.targetTag} left some behind" ondismiss={() => (leftovers = null)}>
          <ul class="left-behind">
            {#each leftovers.failures as f (f.releaseId + f.tag)}<li><code>{f.tag || f.releaseId}</code> {f.error}</li>{/each}
          </ul>
          The notes are saved on {leftovers.targetTag}; its tag is never deleted.
          {#snippet actions()}
            <button class="btn small" disabled={retrying || working} onclick={() => void retryLeftovers()}>
              {#if retrying}<LoaderCircle size={13} class="spin" />{:else}<RefreshCw size={13} />{/if} Try again
            </button>
          {/snippet}
        </Banner>
      {/if}

      {#if error}
        {@render problem(error)}
      {:else if !releases}
        <Skeleton shape="list" label="Loading the releases" />
      {:else if !shown.length}
        <EmptyState icon={Rocket} title="No releases yet">
          {#snippet actions()}<button class="btn" onclick={() => gr.setTab("release")}>Make the first one</button>{/snippet}
        </EmptyState>
      {:else}
        <ul class="list">
          {#each shown as r (r.id)}
            <li class:picked={picked.includes(r.id)}>
              <input type="checkbox" class="check" checked={picked.includes(r.id)} onchange={() => toggle(r.id)} aria-label="Pick {r.tagName}" />
              <div class="text">
                <strong>
                  <span>{r.name || r.tagName}</span>
                  {#if r.draft}<Badge>Draft</Badge>{/if}
                  {#if r.prerelease}<Badge tone="warn">Pre-release</Badge>{/if}
                </strong>
                <small>
                  <code>{r.tagName}</code> · {ago(r.publishedAt ?? r.createdAt)} · {r.assets.length} {r.assets.length === 1 ? "file" : "files"}
                  {#if r.assets.length}· <Download size={11} /> {downloads(r).toLocaleString("en-US")}{/if}
                </small>
              </div>
              <button class="icon-btn" title="Edit" aria-label="Edit {r.tagName}" onclick={() => edit(r)}><Pencil size={14} /></button>
              <button class="icon-btn" title="Open on GitHub" aria-label="Open {r.tagName} on GitHub" onclick={() => void openUrl(r.htmlUrl)}><ExternalLink size={14} /></button>
              <button class="icon-btn" title="Delete" aria-label="Delete {r.tagName}" disabled={working} onclick={() => void remove([r.id])}><Trash2 size={14} /></button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </div>
</div>

{#if editor}
  <Dialog title={editor.combined ? `Combined notes for ${editing}` : `Edit ${editing}`} width={720} busy={working} onclose={() => void leaveEditor()}>
    <label class="field">Title <input class="input" bind:value={editor.title} data-autofocus /></label>
    <label class="field">Notes (Markdown) <textarea class="input" rows="14" bind:value={editor.notes}></textarea></label>
    {#if editor.combined}<p>Saving deletes {combineOthers.map((r) => r.tagName).join(", ")} and their tags. You confirm first.</p>{/if}
    {#snippet actions()}
      <label class="opt pre"><input type="checkbox" class="check" checked={editor?.prerelease} onchange={(event) => { if (editor) editor.prerelease = event.currentTarget.checked; }} /> Pre-release</label>
      <button class="btn" disabled={working} onclick={() => void leaveEditor()}>Cancel</button>
      <button class="btn primary" class:danger={!!editor?.combined} disabled={working || !editor?.title.trim() || (!!editor.combined && !editor.notes.trim())} onclick={() => void save()}>
        {#if working}<LoaderCircle size={14} class="spin" />{/if} {editor?.combined ? `Save and delete ${combineOthers.length}` : "Save on GitHub"}
      </button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .history { display: flex; flex: 1; flex-direction: column; gap: 10px; min-height: 0; padding: 14px 18px 18px; }

  .bar,
  .picked-bar { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 8px 14px; }

  .grow { flex: 1; }

  .opt { display: flex; align-items: center; gap: 9px; color: var(--text-2); font-size: var(--fs-md); }

  .view { display: flex; flex: 1; flex-direction: column; gap: 10px; min-height: 0; margin: 0 -8px; padding: 0 8px; overflow: auto; }

  .view > :global(.empty) { flex: 1; }

  .picked-bar { position: sticky; top: 0; z-index: 1; min-height: 44px; padding: 7px 8px 7px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-md); }

  .list { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }

  .list li { display: flex; align-items: center; gap: 4px; padding: 8px 8px 8px 14px; border-radius: var(--radius-sm); }

  .list li:hover { background: var(--hover); }

  .list li.picked { background: var(--selected); }

  .text { display: grid; flex: 1; gap: 2px; min-width: 0; padding-left: 10px; }

  .text strong { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: var(--fs-md); }

  .text strong > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .text small { display: flex; align-items: center; gap: 4px; color: var(--text-3); font-size: var(--fs-sm); }

  code { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .left-behind { margin: 4px 0; padding-left: 16px; }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  textarea { resize: vertical; font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 400; }

  .pre { margin-right: auto; }
</style>
