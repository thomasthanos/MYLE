<script lang="ts">
  // GitHub Releases: your repositories, their changes, builds and releases.
  import { onMount } from "svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Download from "@lucide/svelte/icons/download";
  import FolderGit2 from "@lucide/svelte/icons/folder-git-2";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import SearchX from "@lucide/svelte/icons/search-x";
  import Settings from "@lucide/svelte/icons/settings";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { githubReleasesApi as api, messageOf } from "./api";
  import FoundDialog from "./FoundDialog.svelte";
  import GithubMark from "./GithubMark.svelte";
  import ProjectPanel from "./ProjectPanel.svelte";
  import SettingsDialog from "./SettingsDialog.svelte";
  import { buildKindLabels, githubReleases as gr, installTool, type ListItem } from "./state.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { ago } from "../../../lib/format";

  onMount(() => {
    void gr.init();
    // Back from the editor or a terminal: the files may have changed.
    const onFocus = () => {
      if (document.visibilityState === "visible") void gr.refreshSelected(false);
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });

  const account = $derived(gr.page?.account ?? null);
  const gbr = $derived(gr.page?.gbrImport ?? null);

  async function dismissImport() {
    try {
      await api.dismissImport();
      if (gr.page) gr.page.gbrImport = null;
    } catch (error) {
      toast.error(messageOf(error));
    }
  }

  function subtitle(item: ListItem): string {
    const status = item.status;
    if (!status) return item.repo.path;
    if (status.problem) return status.problem;
    const remote = status.remote?.owner ? `${status.remote.owner}/${status.remote.repo}` : "No GitHub remote";
    if (item.entry?.monorepo) return `${item.repo.name} · ${remote}`;
    return remote;
  }

  type Health = "problem" | "behind" | "changes" | "ahead" | "clean" | "unknown";

  /** One word for the dot beside a project. */
  function health(item: ListItem): Health {
    const status = item.status;
    if (!status) return "unknown";
    if (status.problem) return "problem";
    if (status.branch.behind) return "behind";
    if (item.entry ? item.entry.changes : status.changes) return "changes";
    if (status.branch.ahead) return "ahead";
    return "clean";
  }

  const healthText: Record<Health, string> = {
    problem: "Needs a look",
    behind: "Newer commits on GitHub",
    changes: "Uncommitted changes",
    ahead: "Commits to push",
    clean: "Clean and up to date",
    unknown: "Reading…",
  };

  const attention = $derived(gr.items.filter((item) => !["clean", "unknown"].includes(health(item))).length);

  const showBanner = $derived(!!gr.page && (!gr.page.git || !account || (gbr && !gbr.dismissed)));
</script>

<PageHeader title="GitHub Releases" subtitle="Commit, build and release your projects to GitHub, with AI help for the words.">
  {#if gr.page}
    {#if attention}<span class="page-status"><span class="light" aria-hidden="true"></span>{attention} {attention === 1 ? "project needs" : "projects need"} a look</span>{/if}
    <button class="btn" title={account ? `Signed in to GitHub as ${account.login}` : "Connect your GitHub account"} onclick={() => (gr.settingsOpen = "account")}>
      {#if account?.avatarUrl}<img src={account.avatarUrl} alt="" width="18" height="18" />{:else}<GithubMark size={15} />{/if}
      {account ? account.login : "Connect GitHub"}
    </button>
    <button class="btn square" aria-label="AI and account settings" title="AI and account settings" onclick={() => (gr.settingsOpen = "ai")}><Settings size={15} /></button>
  {/if}
</PageHeader>

{#if gr.loading && !gr.page}
  <Skeleton shape="panes" label="Loading your projects" />
{:else if gr.error && !gr.page}
  <Banner tone="bad">
    {gr.error}
    {#snippet actions()}<button class="btn small" onclick={() => void gr.init()}>Try again</button>{/snippet}
  </Banner>
{:else if gr.page}
  <div class="releases">
    <div class="toolbar">
      <SearchField main label="Search projects" bind:value={() => gr.query, (query) => { gr.query = query; if (query) gr.showList = true; }} />
      <button class="btn" onclick={() => void gr.addFolder()} title="Add a git repository"><FolderPlus size={15} /> Add</button>
      {#if gr.scanning}
        <button class="btn" onclick={() => gr.cancelScan()} title="Stop looking for git repositories"><LoaderCircle size={15} class="spin" /> Stop</button>
      {:else}
        <button class="btn" onclick={() => void gr.scanFolder()} title="Find the git repositories in a folder"><FolderSearch size={15} /> Scan folder</button>
      {/if}
    </div>

    {#if showBanner}
      <div class="banners">
        {#if !gr.page.git}
          <Banner tone="warn" title="Git is not installed">
            This page runs git for every project.
            {#snippet actions()}<button class="btn small primary" onclick={() => void installTool("git")}><Download size={13} /> Install Git</button>{/snippet}
          </Banner>
        {/if}
        {#if !account && gr.repos.length}
          <Banner title="Connect your GitHub account">
            It shows releases and Actions runs here, and lets you publish.
            {#snippet actions()}<button class="btn small primary" onclick={() => (gr.settingsOpen = "account")}>Connect</button>{/snippet}
          </Banner>
        {/if}
        {#if gbr && !gbr.dismissed}
          <Banner tone="good" title="Brought over from Github-Build-Release" ondismiss={() => void dismissImport()}>
            {#if gbr.project}Its last project was added{gbr.deepseekKey ? " and" : "."}{/if}
            {#if gbr.deepseekKey}{gbr.project ? " its" : "Its"} DeepSeek key is now kept encrypted here{gbr.plaintextRemoved ? "; the plain-text copy in its settings file was deleted." : "."}{/if}
            {#if gbr.error}<em>{gbr.error}</em>{/if}
          </Banner>
        {/if}
      </div>
    {/if}

    {#if !gr.repos.length}
      <div class="welcome surface">
        <EmptyState icon={FolderGit2} title="Add your first project">
          Pick a folder with a git repository, or look for all of them in a folder. In a repository with several apps, each one has its own versions and tags.
          {#snippet actions()}
            <button class="btn primary" onclick={() => void gr.addFolder()}><FolderPlus size={15} /> Add a project</button>
            <button class="btn" onclick={() => void gr.scanFolder()}><FolderSearch size={15} /> Scan a folder</button>
            {#if !gr.aiReady}<button class="btn ghost" title="AI writes commit messages and release notes. A Groq key is free." onclick={() => (gr.settingsOpen = "ai")}><Sparkles size={14} /> Set up AI</button>{/if}
          {/snippet}
        </EmptyState>
      </div>
    {:else}
      <div class="split" class:has-selection={!gr.showList && !!gr.selected}>
        <div class="list glass">
          <div class="list-head">
              <h2 class="section-title">Projects <span class="count">{gr.visible.length === gr.items.length ? gr.items.length : `${gr.visible.length} of ${gr.items.length}`}</span></h2>
          </div>
          <div class="list-scroll" role="listbox" aria-label="Projects">
            {#each gr.visible as item (item.id)}
              {@const status = item.status}
              {@const entry = item.entry}
              {@const active = gr.running(item.repo.id)}
              <button
                class="item"
                class:selected={gr.selected?.id === item.id}
                class:missing={!!status?.problem}
                role="option"
                aria-selected={gr.selected?.id === item.id}
                onclick={() => gr.select(item.id)}
              >
                <span class="dot d-{health(item)}" title={healthText[health(item)]}></span>
                <span class="text">
                  <strong>
                    {entry?.name ?? item.repo.name}
                    {#if entry?.versions.current}<span class="ver">{entry.versions.current}</span>{/if}
                  </strong>
                  <small>{subtitle(item)}</small>
                  {#if entry && !status?.problem}
                    <span class="kinds">
                      {#each entry.buildKinds.slice(0, 2) as kind (kind)}<Badge>{buildKindLabels[kind]}</Badge>{/each}
                      <em>{entry.lastTag ? `${entry.lastTag.name} · ${ago(entry.lastTag.date)}` : "not released"}</em>
                    </span>
                  {/if}
                </span>
                <span class="marks">
                  {#if active || gr.refreshing[item.repo.id]}
                    <LoaderCircle size={13} class="spin" />
                  {/if}
                  {#if (entry ? entry.changes : status?.changes) }
                    <Badge tone="warn" title="Uncommitted changes">{entry ? entry.changes : status?.changes}</Badge>
                  {/if}
                  {#if status?.branch.ahead}<span class="sync" title="Commits to push"><ArrowUp size={11} />{status.branch.ahead}</span>{/if}
                  {#if status?.branch.behind}<span class="sync behind" title="Commits to pull"><ArrowDown size={11} />{status.branch.behind}</span>{/if}
                  {#if entry?.versions.mismatched.length}<span class="warn-dot" title="The version files disagree"><CircleAlert size={13} /></span>{/if}
                </span>
              </button>
            {:else}
              <EmptyState icon={SearchX} title="No project matches">
                {#snippet actions()}<button class="btn" onclick={() => (gr.query = "")}>Show all projects</button>{/snippet}
              </EmptyState>
            {/each}
            {#if gr.visible.length && gr.visible.length < 5 && !gr.query}
              <button class="btn ghost" onclick={() => void gr.addFolder()}><FolderPlus size={14} /> Add another project</button>
            {/if}
          </div>
        </div>

        <div class="panel glass">
          {#if gr.selected}
            {#key gr.selected.id}
              <ProjectPanel item={gr.selected} />
            {/key}
          {:else}
            <EmptyState icon={FolderGit2} title="Choose a project">Its changes, builds and releases show here.</EmptyState>
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/if}

{#if gr.settingsOpen}
  <SettingsDialog section={gr.settingsOpen} onclose={() => (gr.settingsOpen = null)} />
{/if}
{#if gr.found}
  <FoundDialog found={gr.found} onclose={() => (gr.found = null)} />
{/if}

<style>
  .releases { display: flex; flex: 1 1 auto; flex-direction: column; gap: 12px; min-width: 0; min-height: 0; container: releases / inline-size; }

  .btn img { border-radius: 50%; }

  .square { width: var(--btn-h); padding: 0; }

  .light { width: 8px; height: 8px; border-radius: 50%; background: var(--warn); }

  .toolbar { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; }

  .banners { display: grid; flex: none; gap: 10px; }

  em { display: block; color: var(--danger); font-style: normal; }

  .split { display: grid; flex: 1 1 auto; grid-template-columns: minmax(280px, 340px) minmax(0, 1fr); gap: 12px; min-height: 360px; }

  @container releases (min-width: 1300px) {
    .split { grid-template-columns: 370px minmax(0, 1fr); }
  }

  .list,
  .panel { display: flex; flex-direction: column; min-width: 0; min-height: 0; }

  .panel > :global(.empty) { flex: 1; }

  .list-head { padding: 14px 18px 4px; }

  .list-head .section-title { margin: 0; }

  /* Rows as tall as what is in them: a long list scrolls, it is not squeezed. */
  .list-scroll { display: grid; flex: 1; grid-auto-rows: max-content; align-content: start; gap: 2px; min-height: 0; padding: 7px; overflow: auto; }

  .item { display: flex; align-items: center; gap: 11px; width: 100%; min-height: 56px; padding: 9px 12px; border-radius: var(--radius-sm); text-align: left; transition: background var(--dur-fast); }

  .item:hover { background: var(--hover); }

  .item.selected { background: var(--well); box-shadow: var(--sunk); }

  .item:focus-visible { outline-offset: -2px; }

  .item.missing small { color: var(--warn); }

  .dot { flex: none; align-self: flex-start; margin-top: 6px; }

  .d-clean { background: var(--ok); }
  .d-changes { background: var(--warn); }
  .d-ahead { background: var(--accent); }
  .d-behind { background: var(--info); }
  .d-problem { background: var(--danger); }

  .text { display: grid; flex: 1; gap: 2px; min-width: 0; }

  .text strong,
  .text small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .text strong { font-size: var(--fs-md); }

  .ver { margin-left: 5px; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); font-weight: 400; }

  .text small { color: var(--text-2); font-size: var(--fs-sm); }

  .kinds { display: flex; align-items: center; gap: 6px; min-width: 0; margin-top: 3px; }

  .kinds em { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .marks { display: flex; flex: none; align-items: center; gap: 7px; color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }

  .sync { display: inline-flex; align-items: center; color: var(--text-1); }

  .sync.behind { color: var(--info); }

  .warn-dot { display: inline-flex; color: var(--warn); }

  @container releases (max-width: 820px) {
    .split {
      grid-template-columns: minmax(0, 1fr);
    }

    .split.has-selection .list,
    .split:not(.has-selection) .panel {
      display: none;
    }
  }
</style>
