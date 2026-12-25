<script lang="ts">
  // Nothing to commit: what the project can do next (build, release, push), and the commits since its last release.
  import { onMount } from "svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import GitCommitHorizontal from "@lucide/svelte/icons/git-commit-horizontal";
  import Hammer from "@lucide/svelte/icons/hammer";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Rocket from "@lucide/svelte/icons/rocket";
  import Tag from "@lucide/svelte/icons/tag";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { toast } from "../../../lib/toast.svelte";
  import { githubReleasesApi as api, messageOf, type RecentCommits } from "./api";
  import GithubMark from "./GithubMark.svelte";
  import { githubReleases as gr, syncText, type ListItem } from "./state.svelte";
  import { ago } from "../../../lib/format";

  let { item, hidden = 0, onShowHidden }: { item: ListItem; hidden?: number; onShowHidden?: () => void } = $props();

  const entry = $derived(item.entry);
  const status = $derived(item.status);
  const repoId = $derived(item.repo.id);
  const busy = $derived(gr.running(repoId));
  const github = $derived(status?.remote?.owner ? `https://github.com/${status.remote.owner}/${status.remote.repo}` : null);
  const ahead = $derived(status?.branch.ahead ?? 0);
  const behind = $derived(status?.branch.behind ?? 0);

  let recent = $state<RecentCommits | null>(null);
  let recentError = $state<string | null>(null);

  async function load() {
    if (!entry) return;
    try {
      recent = await api.recentCommits(entry.id, 8);
      recentError = null;
    } catch (error) {
      recentError = messageOf(error);
    }
  }

  onMount(() => {
    void load();
  });

  // A commit, push or pull moved HEAD: read the log again.
  let seenHead = "";
  $effect(() => {
    const head = `${status?.branch.head}|${ahead}`;
    if (seenHead && head !== seenHead) void load();
    seenHead = head;
  });

  async function reveal() {
    try {
      if (entry) await api.reveal(entry.id, null);
    } catch (error) {
      toast.error(messageOf(error));
    }
  }

  const releaseLabel = $derived(recent && recent.unreleased > 0 ? `Release ${recent.unreleased} ${recent.unreleased === 1 ? "commit" : "commits"}` : "Release");
</script>

<div class="clean">
  <div class="hero">
    <span class="tile" aria-hidden="true"><CircleCheck size={20} /></span>
    <div>
      <strong>Nothing to commit</strong>
      <p>
        {#if hidden}
          {hidden} changed {hidden === 1 ? "file is" : "files are"} in other apps of this repository.
          {#if onShowHidden}<button class="link" onclick={onShowHidden}>Show them</button>{/if}
        {:else}
          Your files match the last commit{status ? `. ${syncText(status)}` : ""}.
        {/if}
      </p>
    </div>
  </div>

  <div class="actions" role="group" aria-label="Next steps">
    {#if behind > 0}
      <button class="action next" disabled={!!busy} onclick={() => void gr.pull(repoId)}>
        {#if busy === "pull"}<LoaderCircle size={17} class="spin" />{:else}<ArrowDown size={17} />{/if}
        <span><strong>Pull {behind}</strong><small>Newer commits on GitHub</small></span>
      </button>
    {:else if ahead > 0}
      <button class="action next" disabled={!!busy} onclick={() => void gr.push(repoId)}>
        {#if busy === "push"}<LoaderCircle size={17} class="spin" />{:else}<ArrowUp size={17} />{/if}
        <span><strong>Push {ahead}</strong><small>{ahead === 1 ? "A commit" : "Commits"} not on GitHub yet</small></span>
      </button>
    {/if}
    {#if entry}
      <button class="action" onclick={() => gr.setTab("build")} title="Build (Alt+2)">
        <Hammer size={17} />
        <span><strong>Build</strong><small>Run it and follow the log</small></span>
      </button>
      <button class="action" class:next={!ahead && !behind && !!recent?.unreleased} onclick={() => gr.setTab("release")} title="Release (Alt+3)">
        <Rocket size={17} />
        <span><strong>{releaseLabel}</strong><small>{recent?.lastTag ? `Since ${recent.lastTag}` : "First release"}</small></span>
      </button>
      <button class="action" onclick={() => void reveal()}>
        <FolderOpen size={17} />
        <span><strong>Open folder</strong><small>In File Explorer</small></span>
      </button>
    {/if}
    {#if github}
      <button class="action" onclick={() => void openUrl(github)}>
        <GithubMark size={17} />
        <span><strong>Open on GitHub</strong><small>{status?.remote?.owner}/{status?.remote?.repo}</small></span>
      </button>
    {/if}
  </div>

  {#if entry}
    <section aria-label="Recent commits">
      <h3 class="section-title">
        {#if recent?.unreleased}
          {recent.unreleased} {recent.unreleased === 1 ? "commit" : "commits"} since {recent.lastTag ?? "the start"}
        {:else}
          Recent commits
          {#if recent?.lastTag}<small>Everything is released in {recent.lastTag}</small>{/if}
        {/if}
      </h3>
      {#if recentError}
        <Banner tone="bad">{recentError}{#snippet actions()}<button class="btn small" onclick={() => void load()}>Try again</button>{/snippet}</Banner>
      {:else if !recent}
        <Skeleton shape="text" count={5} label="Reading the commits" />
      {:else}
        <ol>
          {#each recent.commits as commit, i (commit.sha)}
            {#if recent.lastTag && recent.unreleased > 0 && i === recent.unreleased}
              <li class="divider" aria-label="Released in {recent.lastTag}"><Tag size={12} /> {recent.lastTag}</li>
            {/if}
            <li class:unreleased={i < recent.unreleased}>
              <GitCommitHorizontal size={15} />
              <span class="subject" title={commit.subject}>{commit.subject}</span>
              {#if i < ahead}<Badge tone="warn">Not pushed</Badge>{/if}
              <span class="meta">{commit.author} · {ago(commit.date)}</span>
              {#if github}
                <button class="sha" title="Open this commit on GitHub" onclick={() => void openUrl(`${github}/commit/${commit.sha}`)}>{commit.sha.slice(0, 7)} <ArrowUpRight size={12} /></button>
              {:else}
                <code class="sha">{commit.sha.slice(0, 7)}</code>
              {/if}
            </li>
          {:else}
            <li>No commits yet.</li>
          {/each}
        </ol>
      {/if}
    </section>
  {/if}

  <p class="keys" aria-label="Keyboard shortcuts">
    <span><kbd>Alt</kbd> <kbd>1</kbd> to <kbd>4</kbd> tabs</span>
    <span><kbd>Alt</kbd> <kbd>R</kbd> refresh</span>
  </p>
</div>

<style>
  .clean { display: flex; flex: 1; flex-direction: column; gap: 16px; min-height: 0; }

  .clean > * { flex: none; }

  .hero { display: flex; align-items: center; gap: 13px; }

  .hero strong { font-size: var(--fs-lg); }

  .hero p { color: var(--text-3); font-size: var(--fs-sm); }

  .tile { display: grid; flex: none; place-items: center; width: 40px; height: 40px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--ok); }

  .actions { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 8px; }

  .action { display: flex; align-items: center; gap: 12px; min-width: 0; min-height: 52px; padding: 8px 14px; border: 1px solid var(--btn-border); border-radius: var(--tile-radius); background: var(--btn-fill); box-shadow: var(--btn-sheen); text-align: left; transition: background var(--dur-fast), box-shadow var(--dur-fast); }

  .action:hover:not(:disabled) { background: var(--btn-fill-hover); box-shadow: var(--btn-sheen-hover); }

  .action :global(svg) { flex: none; }

  .action > span { display: grid; min-width: 0; }

  .action strong { font-size: var(--fs-md); }

  .action small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .next { background: var(--btn-primary); color: var(--btn-primary-text); }

  .next:hover:not(:disabled) { background: var(--btn-primary-hover); }

  .next small { color: inherit; opacity: 0.75; }

  ol { display: grid; gap: 1px; margin: 0; padding: 6px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: flex; align-items: center; gap: 10px; min-width: 0; min-height: 32px; padding: 3px 6px 3px 10px; border-radius: var(--radius-sm); color: var(--text-3); font-size: var(--fs-md); }

  li:not(.divider):hover { background: var(--hover); }

  li > :global(svg) { flex: none; }

  li.unreleased > :global(svg) { color: var(--text-1); }

  .subject { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); text-overflow: ellipsis; white-space: nowrap; }

  .unreleased .subject { color: var(--text-1); }

  .meta { flex: none; font-size: var(--fs-sm); }

  .sha { display: inline-flex; flex: none; align-items: center; gap: 4px; padding: 3px 7px; border-radius: var(--radius-xs); color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); }

  button.sha:hover { background: var(--hover); color: var(--text-1); }

  .divider { gap: 8px; min-height: 26px; font-family: var(--font-mono); font-size: var(--fs-xs); }

  .divider::after { flex: 1; height: 1px; background: var(--line); content: ""; }

  .keys { display: flex; flex-wrap: wrap; gap: 6px 18px; margin-top: auto; color: var(--text-3); font-size: var(--fs-sm); }

  @container changes (max-width: 560px) {
    .action small,
    .meta { display: none; }
  }
</style>
