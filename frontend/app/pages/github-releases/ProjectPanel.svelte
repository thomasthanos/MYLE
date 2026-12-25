<script lang="ts">
  // One project: where it stands (GitHub, branch, versions, last release, CI) and its tabs.
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleSlash from "@lucide/svelte/icons/circle-slash";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import FileDiff from "@lucide/svelte/icons/file-diff";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Hammer from "@lucide/svelte/icons/hammer";
  import ListTree from "@lucide/svelte/icons/list-tree";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Rocket from "@lucide/svelte/icons/rocket";
  import Square from "@lucide/svelte/icons/square";
  import Tag from "@lucide/svelte/icons/tag";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { githubReleasesApi as api, messageOf } from "./api";
  import BuildTab from "./BuildTab.svelte";
  import ChangesTab from "./ChangesTab.svelte";
  import GithubMark from "./GithubMark.svelte";
  import HistoryTab from "./HistoryTab.svelte";
  import ReleaseTab from "./ReleaseTab.svelte";
  import { formatRelative, ago } from "../../../lib/format";
  import { buildKindLabels, githubReleases as gr, runState, syncText, type ListItem, type Tab } from "./state.svelte";
  let { item }: { item: ListItem } = $props();
  const status = $derived(item.status);
  const entry = $derived(item.entry);
  const repoId = $derived(item.repo.id);
  const remote = $derived(gr.remotes[repoId] ?? null);
  const github = $derived(status?.remote?.owner ? `https://github.com/${status.remote.owner}/${status.remote.repo}` : null);
  const lastRelease = $derived(entry ? (remote?.lastRelease[entry.id] ?? null) : null);
  const run = $derived(remote?.run ?? null);
  const ci = $derived(runState(run));
  const busy = $derived(gr.running(repoId));
  let menuOpen = $state(false);
  let cancellingCi = $state(false);
  // Poll remote while CI is running so the status updates to passed/failed/cancelled automatically as soon as the run finishes on GitHub.
  $effect(() => {
    if (ci === "running" && repoId) {
      const interval = setInterval(() => {
        void gr.loadRemote(repoId);
      }, 10_000);
      return () => clearInterval(interval);
    }
  });
  async function cancelCiRun() {
    if (!run || cancellingCi) return;
    const ok = await confirm({
      title: `Cancel ${run.name ?? "CI"} run?`,
      message: `Stop the GitHub Actions workflow run #${run.id} currently running on GitHub?`,
      confirmLabel: "Cancel run",
      danger: true,
    });
    if (!ok) return;
    cancellingCi = true;
    try {
      await api.cancelCi(repoId, run.id);
      toast.info(`Cancellation requested for ${run.name ?? "CI"} run.`);
      await gr.loadRemote(repoId);
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      cancellingCi = false;
    }
  }
  const tabs: { id: Tab; label: string; icon: typeof Hammer }[] = [
    { id: "changes", label: "Changes", icon: FileDiff },
    { id: "build", label: "Build", icon: Hammer },
    { id: "release", label: "Release", icon: Rocket },
    { id: "history", label: "Releases", icon: ListTree },
  ];
  async function remove() {
    menuOpen = false;
    const ok = await confirm({
      title: `Remove ${item.repo.name}?`,
      message: "It leaves this list only: the folder, its git history and its GitHub releases stay as they are.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!ok) return;
    try {
      await gr.removeRepo(repoId);
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  async function reveal() {
    menuOpen = false;
    try {
      if (entry) await api.reveal(entry.id, null);
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  const shownTabs = $derived(tabs.map((tab, index) => ({
    ...tab,
    title: `${tab.label} (Alt+${index + 1})`,
    count: tab.id === "changes" && changeCount ? changeCount : null,
    attention: tab.id === "changes",
    busy: !!entry && ((tab.id === "build" && gr.builds.get(entry.id)?.running) || (tab.id === "release" && gr.releases.get(entry.id)?.running)) || false,
  })));
  const changeCount = $derived(entry?.monorepo ? entry.changes : (status?.changes ?? 0));
  const versionFiles = $derived(entry ? entry.versions.files.filter((f) => !f.skipped).length : 0);
  const mismatched = $derived((entry?.versions.mismatched.length ?? 0) > 0);
  /** Alt+1…4 switch the tabs, Alt+R fetches and refreshes. */
  function onKeydown(event: KeyboardEvent) {
    if (!event.altKey || event.ctrlKey || event.metaKey || gr.settingsOpen || gr.found || event.defaultPrevented) return;
    const at = ["1", "2", "3", "4"].indexOf(event.key);
    if (at >= 0) {
      event.preventDefault();
      gr.setTab(tabs[at].id);
    } else if (event.key.toLowerCase() === "r" && !busy) {
      event.preventDefault();
      void gr.fetch(repoId);
    }
  }
</script>
<svelte:window onkeydown={onKeydown} />
<button class="back" onclick={() => (gr.showList = true)}><ArrowLeft size={15} /> All projects</button>
<header class="head">
  <span class="avatar" aria-hidden="true">{(entry?.name ?? item.repo.name).slice(0, 1).toUpperCase()}</span>
  <div class="title">
    <div class="name-row">
      <h2>{entry?.name ?? item.repo.name}</h2>
      {#if entry?.versions.files.length}
        <Popover align="start">
          {#snippet trigger({ toggle })}
            <button class="version" class:warn={mismatched} onclick={toggle} title={mismatched ? "The version files disagree" : `${versionFiles} version ${versionFiles === 1 ? "file" : "files"}`}>
              {#if mismatched}<CircleAlert size={12} />{/if}<span>v{entry.versions.current ?? "?"}</span>
            </button>
          {/snippet}
          {#snippet children()}
          <div class="menu versions">
            <div class="menu-label">Version files</div>
            {#each entry.versions.files as file (file.path)}
              <div class="vrow" class:off={file.skipped} class:bad={entry.versions.mismatched.includes(file.path)}>
                <code>{file.path}</code><span>{file.skipped ? "skipped" : file.version}</span>
              </div>
            {/each}
            {#if mismatched}
              <p>A release sets them all to the new version.</p>
            {/if}
          </div>
          {/snippet}
        </Popover>
      {:else if entry}
        <Badge title="No version file found">no version</Badge>
      {/if}
      {#if entry?.monorepo}<span class="in">in {item.repo.name}</span>{/if}
    </div>
    <div class="where">
      {#if github && status?.remote}
        <button class="repo" onclick={() => void openUrl(github)} title="Open on GitHub"><GithubMark size={12} /> {status.remote.owner}/{status.remote.repo}</button>
        <span class="sep" aria-hidden="true">·</span>
      {/if}
      <button class="path" title="Open the folder: {entry?.dir ?? item.repo.path}" onclick={() => void reveal()}>{entry?.dir ?? item.repo.path}</button>
    </div>
  </div>
  {#if entry && status && !status.problem}
    <div class="last" title={entry.lastTag?.legacy ? "A shared tag from before this app had its own" : "The newest release of this project"}>
      <small>Last release</small>
      {#if lastRelease}
        <strong><Tag size={12} /> {lastRelease.tagName}</strong>
        <em>{formatRelative(lastRelease.publishedAt ?? lastRelease.createdAt)}</em>
      {:else if entry.lastTag}
        <strong><Tag size={12} /> {entry.lastTag.name}</strong>
        <em>{formatRelative(entry.lastTag.date)}</em>
      {:else}
        <strong class="none">Not released yet</strong>
      {/if}
    </div>
  {/if}
  <div class="actions">
    {#if status && !status.problem}
      {#if status.branch.behind > 0}
        <button class="btn small primary" disabled={!!busy} onclick={() => void gr.pull(repoId)}>
          {#if busy === "pull"}<LoaderCircle size={13} class="spin" />{:else}<ArrowDown size={13} />{/if} Pull {status.branch.behind}
        </button>
      {/if}
      {#if status.branch.ahead > 0 || (!status.branch.upstream && status.branch.head)}
        <button class="btn small" disabled={!!busy || status.branch.behind > 0} onclick={() => void gr.push(repoId)} title={status.branch.behind > 0 ? "Pull first: GitHub has newer commits" : "Push your commits to GitHub"}>
          {#if busy === "push"}<LoaderCircle size={13} class="spin" />{:else}<ArrowUp size={13} />{/if} Push{status.branch.ahead ? ` ${status.branch.ahead}` : ""}
        </button>
      {/if}
    {/if}
    <button class="icon-btn" title="Fetch from GitHub and refresh (Alt+R)" aria-label="Refresh" disabled={!!busy} onclick={() => void gr.fetch(repoId)}>
      <RefreshCw size={15} class={busy === "fetch" || gr.refreshing[repoId] ? "spin" : ""} />
    </button>
    <Popover bind:open={menuOpen} align="end">
      {#snippet trigger({ toggle, open })}
        <button class="icon-btn" aria-label="More" aria-haspopup="menu" aria-expanded={open} onclick={toggle}><Ellipsis size={16} /></button>
      {/snippet}
      {#snippet children()}
      <div class="menu">
        {#if entry}<button class="menu-item" onclick={() => void reveal()}><FolderOpen size={14} /> Open the folder</button>{/if}
        {#if github}<button class="menu-item" onclick={() => ((menuOpen = false), void openUrl(github))}><GithubMark size={14} /> Open on GitHub</button>{/if}
        <button class="menu-item danger" onclick={() => void remove()}><Trash2 size={14} /> Remove from the list</button>
      </div>
      {/snippet}
    </Popover>
  </div>
</header>
{#if !status}
  <div class="state"><Skeleton shape="panes" label="Reading the repository" /></div>
{:else if status.problem}
  <div class="state">
    <Banner tone="warn">
      {status.problem}
      {#snippet actions()}<button class="btn small" onclick={() => void gr.refresh(repoId)}>Try again</button>{/snippet}
    </Banner>
  </div>
{:else}
  <!-- The Release tab says all of this in its checks: its room goes to the form. -->
  <div class="facts" hidden={gr.tab === "release"}>
    {#if !github}
      <span class="fact warn"><CircleAlert size={13} /> No GitHub remote</span>
    {/if}
    <span class="fact" title={status.branch.upstream ? `Tracks ${status.branch.upstream}` : "This branch isn't on GitHub yet"}>
      <GitBranch size={13} /> {status.branch.branch ?? "detached HEAD"}
      <em class:attention={status.branch.behind > 0}>{syncText(status)}</em>
    </span>
    <span class="fact" class:attention={changeCount > 0}>
      <FileDiff size={13} /> {changeCount ? `${changeCount} changed ${changeCount === 1 ? "file" : "files"}` : "No changes"}
    </span>
    {#if run}
      <div class="fact ci-wrapper ci-{ci}">
        <button class="ci-btn" onclick={() => void openUrl(run.htmlUrl)} title="{run.displayTitle ?? run.name ?? 'Last Actions run'} (open in GitHub)">
          {#if ci === "running"}<LoaderCircle size={13} class="spin" />{:else if ci === "ok"}<CircleCheck size={13} />{:else if ci === "cancelled"}<CircleSlash size={13} />{:else}<CircleX size={13} />{/if}
          <span class="run">{run.name ?? "CI"}</span> <em>{ci === "running" ? "running" : ci === "ok" ? "passed" : ci === "cancelled" ? "cancelled" : "failed"} · {ago(run.updatedAt ?? run.createdAt)}</em>
        </button>
        {#if ci === "running"}
          <button
            class="btn small"
            title="Cancel this CI run on GitHub"
            disabled={cancellingCi}
            onclick={(e) => { e.stopPropagation(); void cancelCiRun(); }}
          >
            {#if cancellingCi}<LoaderCircle size={12} class="spin" />{:else}<Square size={10} />{/if}
            Cancel
          </button>
        {/if}
      </div>
    {/if}
    {#if entry?.buildKinds.length}
      <span class="kinds">{#each entry.buildKinds as kind (kind)}<Badge>{buildKindLabels[kind]}</Badge>{/each}</span>
    {/if}
  </div>
  <div class="tabs">
    <Tabs group="project" label="Project" tabs={shownTabs} value={gr.tab} onchange={(tab) => gr.setTab(tab)} />
  </div>
  <div class="body" id="project-{gr.tab}-panel" role="tabpanel" aria-labelledby="project-{gr.tab}-tab">
    {#if gr.tab === "changes"}
      <ChangesTab {item} />
    {:else if !entry}
      <div class="state">This repository has no project to build.</div>
    {:else if gr.tab === "build"}
      <BuildTab {item} {entry} />
    {:else if gr.tab === "release"}
      <ReleaseTab {item} {entry} />
    {:else}
      <HistoryTab {item} {entry} />
    {/if}
  </div>
{/if}
<style>
  .back { display: none; align-items: center; gap: 7px; align-self: flex-start; margin: 12px 0 0 14px; padding: 6px 10px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-md); }

  .back:hover { background: var(--hover); }

  @container releases (max-width: 820px) {
    .back { display: flex; }
  }

  .head { display: flex; align-items: center; gap: 14px; padding: 16px 18px 12px; }

  .avatar { display: grid; flex: none; place-items: center; width: 44px; height: 44px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); font-size: var(--fs-xl); font-weight: 700; }

  .title { display: grid; flex: 1; gap: 3px; min-width: 0; }

  .name-row { display: flex; align-items: center; gap: 9px; min-width: 0; }

  h2 { overflow: hidden; font-size: var(--fs-xl); text-overflow: ellipsis; white-space: nowrap; }

  .version { display: inline-flex; align-items: center; gap: 5px; max-width: 160px; height: 22px; padding: 0 8px; border-radius: var(--radius-xs); background: var(--btn-fill); box-shadow: var(--btn-sheen); font-family: var(--font-mono); font-size: var(--fs-xs); }

  .version span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .version:hover { background: var(--btn-fill-hover); }

  .version.warn { color: var(--warn); }

  .in { flex: none; color: var(--text-3); font-size: var(--fs-md); }

  .where { display: flex; align-items: center; gap: 7px; min-width: 0; font-size: var(--fs-sm); }

  .repo { display: inline-flex; flex: none; align-items: center; gap: 5px; color: var(--text-2); }

  .repo:hover { color: var(--text-1); text-decoration: underline; text-underline-offset: 2px; }

  .sep { color: var(--text-3); }

  .path { min-width: 0; overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); text-align: left; text-overflow: ellipsis; white-space: nowrap; }

  .path:hover { color: var(--text-2); }

  .last { display: grid; flex: none; justify-items: end; gap: 1px; padding-right: 14px; border-right: 1px solid var(--line); font-size: var(--fs-sm); }

  .last small,
  .last em { color: var(--text-3); font-size: var(--fs-xs); font-style: normal; }

  .last strong { display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; font-family: var(--font-mono); font-size: var(--fs-md); }

  .last strong.none { color: var(--text-2); font-family: inherit; font-weight: 500; }

  .actions { display: flex; flex: none; align-items: center; gap: 6px; }

  .versions { min-width: 280px; }

  .versions p { margin: 6px 10px 4px; color: var(--text-3); font-size: var(--fs-sm); }

  .vrow { display: flex; justify-content: space-between; gap: 14px; padding: 4px 10px; font-size: var(--fs-sm); }

  .vrow code { color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); }

  .vrow.bad { color: var(--warn); }

  .vrow.off { opacity: 0.5; }

  .facts { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 18px; padding: 0 18px 12px; color: var(--text-2); font-size: var(--fs-sm); }

  .fact { display: inline-flex; align-items: center; gap: 7px; min-width: 0; max-width: 100%; min-height: var(--btn-h-small); white-space: nowrap; }

  .fact em { color: var(--text-3); font-style: normal; }

  .fact.warn,
  .fact .attention,
  .fact.attention { color: var(--warn); }

  .fact.ci-ok { color: var(--ok); }

  .fact.ci-failed { color: var(--danger); }

  .fact.ci-cancelled { color: var(--text-3); }

  .fact.ci-running { color: var(--info); }

  .ci-btn { display: inline-flex; align-items: center; gap: 7px; min-width: 0; }

  .ci-btn :global(svg),
  .ci-btn em { flex: none; }

  .run { overflow: hidden; text-overflow: ellipsis; }

  .ci-btn:hover { text-decoration: underline; text-underline-offset: 2px; }

  .kinds { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; }

  .tabs { padding: 0 18px 12px; border-bottom: 1px solid var(--line); }

  .body { display: flex; flex: 1; flex-direction: column; min-height: 0; }

  .state { padding: 6px 18px 18px; }

  @container releases (max-width: 760px) {
    .last { display: none; }
  }

  @container releases (max-width: 1100px) {
    .facts .kinds { display: none; }
  }
</style>
