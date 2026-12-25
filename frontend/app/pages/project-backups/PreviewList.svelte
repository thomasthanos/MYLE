<script lang="ts">
  // "What will be backed up": the project as a tree with sizes, what is left out marked with the rule that leaves it out, and a count per rule.
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import File from "@lucide/svelte/icons/file";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderX from "@lucide/svelte/icons/folder-x";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import type { Preview, PreviewNode, RuleKind } from "./api";
  import { formatBytes } from "../../../lib/format";

  let { preview }: { preview: Preview } = $props();

  const kindNames: Record<RuleKind, string> = { pattern: "One of your exclusions", detected: "What a program builds, or a cache", gitignore: "From .gitignore", internal: "MYLE's own file" };

  type Show = "all" | "kept" | "left";
  const SHOW = [
    { id: "all", label: "Everything" },
    { id: "kept", label: "Goes in" },
    { id: "left", label: "Left out" },
  ] as const satisfies readonly { id: Show; label: string }[];
  let show = $state<Show>("all");
  let query = $state("");
  let rule = $state<string | null>(null);
  /** Folders folded away; small projects start open, big ones folded. */
  let collapsed = $state(new Set<string>());
  const STEP = 1500;
  let limit = $state(STEP);

  $effect.pre(() => {
    const tree = preview.tree;
    collapsed = new Set(tree.length > 80 ? tree.filter((node) => node.isDir && !node.rule).map((node) => node.path) : []);
    limit = STEP;
  });

  const leftOut = (node: PreviewNode) => node.rule !== null;
  const flat = $derived(!!query.trim() || rule !== null || show !== "all");

  const lines = $derived.by(() => {
    const nodes = preview.tree;
    // A search, a rule or a kept/left filter shows matching rows on their own, flat; otherwise the tree, with folded folders' contents left out.
    if (flat) {
      const needle = query.trim().toLowerCase();
      return nodes.filter((node) =>
        (show === "all" || (show === "left") === leftOut(node)) &&
        (rule === null || node.rule === rule) &&
        (!needle || node.path.toLowerCase().includes(needle)));
    }
    const out: PreviewNode[] = [];
    let hideBelow = Infinity;
    for (const node of nodes) {
      if (node.depth > hideBelow) continue;
      hideBelow = Infinity;
      out.push(node);
      if (node.isDir && !node.rule && collapsed.has(node.path)) hideBelow = node.depth;
    }
    return out;
  });

  function toggle(path: string) {
    const next = new Set(collapsed);
    if (next.has(path)) next.delete(path); else next.add(path);
    collapsed = next;
  }

  function setAll(open: boolean) {
    collapsed = new Set(open ? [] : preview.tree.filter((node) => node.isDir && !node.rule).map((node) => node.path));
  }

  function onRowKey(event: KeyboardEvent, node: PreviewNode) {
    if (!node.isDir || node.rule) return;
    const open = !collapsed.has(node.path);
    if ((event.key === "ArrowRight" && !open) || (event.key === "ArrowLeft" && open)) {
      event.preventDefault();
      toggle(node.path);
    }
  }

  const plural = (count: number, one: string, many: string) => `${count.toLocaleString()} ${count === 1 ? one : many}`;
</script>

<div class="preview">
  <p class="summary">
    <strong>{plural(preview.fileCount, "file", "files")}, {formatBytes(preview.totalBytes)}</strong>, and {preview.excludedTotal.toLocaleString("en-US")} left out.
    {#if preview.envFiles.length}<code class="selectable">{preview.envFiles.join(", ")}</code> {preview.envFiles.length === 1 ? "goes" : "go"} in too.{/if}
  </p>
  {#if preview.skipped.length}
    <Banner tone="warn" title="These cannot go in">{preview.skipped.map((item) => `${item.path} (${item.reason})`).join(", ")}</Banner>
  {/if}

  {#if preview.byRule.length}
    <div class="rules" role="group" aria-label="Left out, by reason">
      {#each preview.byRule as count (count.rule)}
        <button type="button" class="chip" class:active={rule === count.rule} aria-pressed={rule === count.rule} title={`${kindNames[count.kind]}. Press to see what it leaves out.`}
          onclick={() => { rule = rule === count.rule ? null : count.rule; limit = STEP; }}>
          {count.rule}
          <span class="count">{(count.folders + count.files).toLocaleString("en-US")}</span>
        </button>
      {/each}
    </div>
  {/if}

  {#if preview.tree.length}
    <div class="bar">
      <Tabs small tabs={SHOW} value={show} label="Show" onchange={(id) => { show = id; limit = STEP; }} />
      <SearchField label="Search files" bind:value={query} />
      {#if !flat}
        <button type="button" class="btn small" onclick={() => setAll(true)}>Open all</button>
        <button type="button" class="btn small" onclick={() => setAll(false)}>Fold all</button>
      {/if}
    </div>

    <ul role="tree" aria-label="What goes into the backup">
      {#each lines.slice(0, limit) as node (node.path)}
        {@const folder = node.isDir && !node.rule}
        {@const open = folder && !collapsed.has(node.path)}
        <li role="treeitem" aria-selected="false" aria-expanded={folder ? open : undefined} class:left={!!node.rule}>
          <div class="row" style:padding-left={flat ? "6px" : `${6 + node.depth * 16}px`}>
            {#if folder && !flat}
              <button type="button" class="twisty" class:open aria-label={open ? `Fold ${node.name}` : `Open ${node.name}`} onclick={() => toggle(node.path)} onkeydown={(event) => onRowKey(event, node)}><ChevronRight size={13} /></button>
            {:else}
              <span class="twisty"></span>
            {/if}
            {#if node.rule && node.isDir}<FolderX size={14} />{:else if node.isDir}<Folder size={14} />{:else}<File size={14} />{/if}
            <span class="name selectable" title={node.path}>{flat ? node.path : node.name}{node.isDir ? "/" : ""}</span>
            {#if node.rule}
              <Badge title={node.kind ? kindNames[node.kind] : undefined}>{node.rule}</Badge>
            {:else if node.size !== null}
              <span class="size">{node.isDir ? `${plural(node.files, "file", "files")} · ` : ""}{formatBytes(node.size)}{node.hiddenFiles ? ` · ${node.hiddenFiles.toLocaleString("en-US")} not listed` : ""}</span>
            {/if}
          </div>
        </li>
      {:else}
        <li class="more">Nothing matches.</li>
      {/each}
      {#if lines.length > limit}
        <li class="more"><button type="button" class="btn small" onclick={() => (limit += STEP * 2)}>Show more ({(lines.length - limit).toLocaleString("en-US")} left)</button></li>
      {/if}
    </ul>
    {#if preview.treeHiddenFiles && !flat}
      <p>{plural(preview.treeHiddenFiles, "more file goes", "more files go")} in and {preview.treeHiddenFiles === 1 ? "is" : "are"} not listed, to keep this short.</p>
    {/if}
  {/if}
</div>

<style>
  .preview { display: grid; gap: 10px; width: 100%; color: var(--text-3); font-size: var(--fs-sm); }

  .summary { color: var(--text-2); font-size: var(--fs-md); overflow-wrap: anywhere; }

  code,
  .name { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .rules { display: flex; flex-wrap: wrap; gap: 6px; max-height: 104px; overflow: auto; }

  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  ul { display: grid; max-height: 320px; margin: 0; padding: 6px; overflow: auto; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { content-visibility: auto; contain-intrinsic-size: auto 26px; }

  .row { display: flex; align-items: center; gap: 6px; min-width: 0; min-height: 26px; padding-right: 8px; border-radius: var(--radius-xs); }

  .row:hover { background: var(--hover); }

  .row > :global(svg) { flex: none; }

  .twisty { display: grid; flex: none; place-items: center; width: 18px; height: 18px; border-radius: var(--radius-xs); color: var(--text-3); }

  .twisty :global(svg) { transition: rotate var(--dur-fast); }

  .twisty.open :global(svg) { rotate: 90deg; }

  button.twisty:hover { background: var(--hover); color: var(--text-1); }

  .name { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); text-overflow: ellipsis; white-space: nowrap; }

  .left .name { color: var(--text-3); text-decoration: line-through; text-decoration-color: rgb(255 255 255 / 0.25); }

  .size { flex: none; font-variant-numeric: tabular-nums; white-space: nowrap; }

  .more { padding: 8px; }
</style>
