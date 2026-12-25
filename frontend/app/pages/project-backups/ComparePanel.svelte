<script lang="ts">
  import { onMount } from "svelte";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Columns2 from "@lucide/svelte/icons/columns-2";
  import FileCode from "@lucide/svelte/icons/file-code";
  import FileImage from "@lucide/svelte/icons/file-image";
  import FileQuestion from "@lucide/svelte/icons/file-question";
  import Rows2 from "@lucide/svelte/icons/rows-2";
  import Equal from "@lucide/svelte/icons/equal";
  import SearchX from "@lucide/svelte/icons/search-x";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { readJson, writeJson } from "../../../lib/storage";
  import {
    projectBackupsApi as api,
    SOURCE_ID,
    type Change,
    type ChangeStatus,
    type CompareProgress,
    type CompareResult,
    type FileDiff,
  } from "./api";
  import DiffView from "./DiffView.svelte";
  import { formatBytes } from "../../../lib/format";
  import { projectBackupsState as pb } from "./state.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { errorMessage } from "../../../lib/errors";
  const view = pb.compare!;
  const project = pb.projects.find((item) => item.id === view.projectId);
  let result = $state<CompareResult | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let progress = $state<CompareProgress | null>(null);
  let cancelling = $state(false);
  let query = $state("");
  let shown = $state<Record<ChangeStatus, boolean>>({ added: true, modified: true, deleted: true });
  let selected = $state<Change | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffError = $state<string | null>(null);
  let diffLoading = $state(false);
  let listElement = $state<HTMLUListElement>();
  let search = $state<HTMLInputElement>();
  const MODE_KEY = "myle.projectBackups.diffMode";
  let mode = $state<"split" | "unified">(
    readJson(MODE_KEY, "split", (value) => value === "split" || value === "unified"),
  );
  /** Rows of the change list drawn (a comparison can list many thousands). */
  const LIST_STEP = 400;
  let listLimit = $state(LIST_STEP);
  /** Previews already read, so going back and forth is instant. */
  const cache = new Map<string, FileDiff>();
  let closed = false;
  const labels: Record<ChangeStatus, string> = { added: "Added", modified: "Changed", deleted: "Deleted" };
  const letters: Record<ChangeStatus, string> = { added: "A", modified: "M", deleted: "D" };
  const MODES = [
    { id: "split", label: "Side by side", icon: Columns2, bare: true },
    { id: "unified", label: "One column", icon: Rows2, bare: true },
  ] as const;
  function label(id: string) {
    if (id === SOURCE_ID) return "Project folder (now)";
    const backup = pb.backups[view.projectId]?.find((item) => item.id === id);
    return backup?.name ?? id.split("/").pop() ?? id;
  }
  onMount(() => {
    void (async () => {
      try {
        result = await api.compare(view.projectId, view.firstId, view.secondId, (value) => (progress = value));
        // The first change is opened right away: one less click.
        if (!closed && visible.length) void choose(visible[0]);
      } catch (cause) {
        error = errorMessage(cause);
      } finally {
        loading = false;
      }
    })();
    return () => {
      closed = true;
    };
  });
  const visible = $derived(
    (result?.comparison.changes ?? []).filter(
      (change) => shown[change.status] && (!query || change.path.toLowerCase().includes(query.toLowerCase())),
    ),
  );
  const incomplete = $derived((result?.comparison.changes ?? []).filter((change) => change.stillInSource).length);
  $effect(() => {
    // A new filter starts the list from the top again.
    void query;
    void shown;
    listLimit = LIST_STEP;
  });
  const key = (change: Change) => `${change.oldName ?? ""}|${change.newName ?? ""}`;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** Opens the preview of `change`; `delay` while stepping with the keyboard. */
  async function choose(change: Change, delay = 0) {
    if (!result) return;
    selected = change;
    diffError = null;
    clearTimeout(timer);
    const known = cache.get(key(change));
    if (known) {
      diff = known;
      diffLoading = false;
      return;
    }
    diff = null;
    diffLoading = true;
    if (delay) {
      await new Promise((resolve) => (timer = setTimeout(resolve, delay)));
      if (selected !== change) return;
    }
    try {
      const value = await api.fileDiff(view.projectId, result.oldId, result.newId, change.oldName, change.newName);
      if (cache.size > 40) cache.delete(cache.keys().next().value!);
      cache.set(key(change), value);
      if (selected === change) diff = value;
    } catch (cause) {
      if (selected === change) diffError = errorMessage(cause);
    } finally {
      if (selected === change) diffLoading = false;
    }
  }
  function step(by: number) {
    if (!visible.length) return;
    const index = selected ? visible.findIndex((change) => change.path === selected!.path) : -1;
    const next = Math.max(0, Math.min(visible.length - 1, index < 0 ? 0 : index + by));
    if (next >= listLimit) listLimit = next + LIST_STEP;
    void choose(visible[next], 140);
    requestAnimationFrame(() =>
      listElement?.querySelector<HTMLElement>(`[data-index="${next}"]`)?.scrollIntoView({ block: "nearest" }),
    );
  }
  function setMode(value: "split" | "unified") {
    mode = value;
    writeJson(MODE_KEY, value);
  }
  async function cancelCompare() {
    if (!loading || cancelling) return;
    cancelling = true;
    try {
      await api.cancel("compare");
    } catch {
      cancelling = false;
    }
  }
  function close() {
    closed = true;
    clearTimeout(timer);
    if (loading) void api.cancel("compare");
    pb.closeCompare();
  }
  function onKeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement | null;
    const typing = !!target?.closest("input, textarea") && !target?.closest(".search");
    if (typing || !result) return;
    if (event.key === "ArrowDown" || (event.key === "j" && !target?.closest("input"))) {
      event.preventDefault();
      step(1);
    } else if (event.key === "ArrowUp" || (event.key === "k" && !target?.closest("input"))) {
      event.preventDefault();
      step(-1);
    } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
      event.preventDefault();
      search?.focus();
    }
  }
  const size = (value: number | null) => (value === null ? "—" : formatBytes(value));
</script>
<svelte:window onkeydown={onKeydown} />

<Dialog title="Compare {project?.name ?? 'backups'}" width={1180} height={800} onclose={close}>
  <div class="all">
    <p class="sides"><code class="selectable">{label(result?.oldId ?? view.firstId)}</code> <ArrowRight size={14} /> <code class="selectable">{label(result?.newId ?? view.secondId)}</code></p>

    {#if loading}
      <div class="reading" role="status">
        <strong>{progress?.total ? `${progress.done.toLocaleString("en-US")} of ${progress.total.toLocaleString("en-US")} files` : "Reading both sides…"}</strong>
        <ProgressBar value={progress?.total ? progress.done / progress.total : null} label="Comparing the files" />
        <small>Files of the same size and date are compared by what is in them, which takes a moment in a large project.</small>
        <button class="btn" disabled={cancelling} onclick={cancelCompare}>{cancelling ? "Stopping…" : "Cancel"}</button>
      </div>
    {:else if error}
      <Banner tone="bad">{error}</Banner>
    {:else if result}
      {@const comparison = result.comparison}
      <div class="filters">
        {#each ["added", "modified", "deleted"] as const as status (status)}
          <button class="chip" class:active={shown[status]} aria-pressed={shown[status]} onclick={() => (shown = { ...shown, [status]: !shown[status] })}>{labels[status]} <span class="count">{comparison[status].toLocaleString("en-US")}</span></button>
        {/each}
        <small>{comparison.unchanged.toLocaleString("en-US")} the same</small>
        <span class="search"><SearchField label="Search files" keys={["Ctrl", "F"]} bind:value={query} bind:input={search} /></span>
      </div>

      {#if incomplete}
        <Banner tone="warn">{incomplete} deleted {incomplete === 1 ? "file is" : "files are"} still in the project's folder. The newer backup lacks {incomplete === 1 ? "it" : "them"}: it was cut short, or it left out other things.</Banner>
      {/if}

      {#if !comparison.changes.length}
        <EmptyState icon={Equal} title="No differences">Both hold the same files.</EmptyState>
      {:else}
        <div class="panes">
          <div class="list">
            <ul aria-label="Changed files" bind:this={listElement}>
              {#each visible.slice(0, listLimit) as change, index (change.path)}
                <li>
                  <button class="change" class:active={selected?.path === change.path} data-index={index} aria-current={selected?.path === change.path ? "true" : undefined}
                    title={`${labels[change.status]}: ${change.path}`} onclick={() => choose(change)}>
                    <span class="letter {change.status}" aria-hidden="true">{letters[change.status]}</span>
                    {#if change.kind === "image"}<FileImage size={13} />{:else if change.kind === "binary"}<FileQuestion size={13} />{:else}<FileCode size={13} />{/if}
                    <span class="path"><bdi>{change.path}</bdi></span>
                    {#if change.stillInSource}<Badge tone="warn" title="Still in the project's folder">In folder</Badge>{/if}
                  </button>
                </li>
              {:else}
                <li><EmptyState icon={SearchX} title="No file matches">{#snippet actions()}<button class="btn small" onclick={() => { query = ""; shown = { added: true, modified: true, deleted: true }; }}>Show all</button>{/snippet}</EmptyState></li>
              {/each}
              {#if visible.length > listLimit}
                <li class="more"><button class="btn small" onclick={() => (listLimit += LIST_STEP * 2)}>Show more ({(visible.length - listLimit).toLocaleString("en-US")} left)</button></li>
              {/if}
            </ul>
            <p class="keys"><kbd>↑</kbd> <kbd>↓</kbd> go through the files</p>
          </div>

          <div class="diff">
            {#if !selected}
              <p class="none">Choose a file to see what changed.</p>
            {:else}
              <div class="diff-head">
                <span class="letter {selected.status}" title={labels[selected.status]}>{letters[selected.status]}</span>
                <code class="selectable" title={selected.path}>{selected.path}</code>
                <small>{selected.status === "added" ? size(selected.newSize) : selected.status === "deleted" ? size(selected.oldSize) : `${size(selected.oldSize)} → ${size(selected.newSize)}`}</small>
                {#if diff && (diff.kind === "text" || (diff.kind === "image" && diff.rows)) && selected.status === "modified"}
                  <Tabs small tabs={MODES} value={mode} label="How to show it" onchange={setMode} />
                {/if}
              </div>
              {#if diffLoading}
                <div class="none"><Skeleton shape="text" count={8} label="Reading {selected.path}" /></div>
              {:else if diffError}
                <div class="none"><Banner tone="bad">{diffError}</Banner></div>
              {:else if diff}
                {#key key(selected)}
                  <DiffView change={selected} {diff} {mode} />
                {/key}
              {/if}
            {/if}
          </div>
        </div>
      {/if}
    {/if}
  </div>
</Dialog>

<style>
  .all { display: flex; flex-direction: column; gap: 12px; min-height: 0; padding: 0 20px 20px; }

  .all > :global(.empty) { flex: 1; }

  code { font-family: var(--font-mono); font-size: var(--fs-sm); }

  small { color: var(--text-3); font-size: var(--fs-sm); }

  .sides { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; color: var(--text-2); }

  .reading { display: grid; flex: 1; align-content: center; justify-items: center; gap: 12px; text-align: center; }

  .reading > :global(.track) { width: min(380px, 80%); }

  .reading small { max-width: 52ch; }

  .filters { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }

  .filters small { margin-left: 6px; }

  .search { display: flex; width: 260px; margin-left: auto; }

  .panes { display: grid; flex: 1; grid-template-columns: minmax(220px, 0.42fr) minmax(0, 1fr); gap: 12px; min-height: 0; }

  .list,
  .diff { display: flex; flex-direction: column; min-width: 0; min-height: 0; overflow: hidden; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  ul { flex: 1; min-height: 0; margin: 0; padding: 6px; overflow: auto; list-style: none; }

  .change { display: flex; align-items: center; gap: 8px; width: 100%; min-width: 0; min-height: 28px; padding: 3px 8px; border-radius: var(--radius-xs); color: var(--text-3); text-align: left; content-visibility: auto; contain-intrinsic-size: auto 28px; }

  .change:hover { background: var(--hover); }

  .change.active { background: var(--selected); }

  .change > :global(svg) { flex: none; }

  .letter { flex: none; width: 14px; font-family: var(--font-mono); font-size: var(--fs-xs); font-weight: 700; text-align: center; }

  .added { color: var(--ok); }
  .modified { color: var(--warn); }
  .deleted { color: var(--danger); }

  /* A long path is cut at its beginning: the name stays. */
  .path { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); text-align: left; text-overflow: ellipsis; white-space: nowrap; direction: rtl; }

  .more { display: grid; justify-items: center; padding: 10px; }

  .keys { padding: 8px 14px; border-top: 1px solid var(--line); color: var(--text-3); font-size: var(--fs-sm); }

  .diff-head { display: flex; flex: none; align-items: center; gap: 11px; min-height: 48px; padding: 6px 8px 6px 14px; border-bottom: 1px solid var(--line); }

  .diff-head code { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .none { padding: 16px; color: var(--text-3); font-size: var(--fs-md); }

  @media (max-width: 780px) {
    .panes { grid-template-columns: minmax(0, 1fr); grid-template-rows: 40% 1fr; }
    .search { width: 100%; }
  }
</style>
