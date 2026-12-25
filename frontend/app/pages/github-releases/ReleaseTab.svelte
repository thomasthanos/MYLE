<script lang="ts">
  // Releasing a project: the version (synced across its files), the notes (AI from the commits), checks, then build → commit → push → tag → release and upload, or the tag's GitHub Actions workflow.
  import { onMount, untrack } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Circle from "@lucide/svelte/icons/circle";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import CircleSlash from "@lucide/svelte/icons/circle-slash";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Rocket from "@lucide/svelte/icons/rocket";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Square from "@lucide/svelte/icons/square";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { confirm } from "../../../lib/confirm.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import {
    githubReleasesApi as api,
    messageOf,
    problemOf,
    type Artifact,
    type Check,
    type EntryStatus,
    type Mode,
    type ReleaseInfo,
    type ReleaseOutcome,
    type StepId,
  } from "./api";
  import BuildLog from "./BuildLog.svelte";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Console from "../../../lib/components/Console.svelte";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { formatBytes, ago } from "../../../lib/format";
  import { actionsSteps, failureKey, githubReleases as gr, localSteps, runState, stepLabels, type ListItem } from "./state.svelte";
  let { item, entry }: { item: ListItem; entry: EntryStatus } = $props();
  const repoId = $derived(item.repo.id);
  // The panel is made again for another project, so the id stays.
  const s = gr.release(untrack(() => entry.id));
  const busy = $derived(gr.running(repoId));
  let info = $state<ReleaseInfo | null>(null);
  let loadError = $state<string | null>(null);
  let checks = $state<Check[] | null>(null);
  let checking = $state(false);
  let writing = $state(false);
  let commitsOpen = $state(false);
  let found = $state<Artifact[] | null>(null);
  let finding = $state(false);
  let stopping = $state(false);
  let branches = $state<string[] | null>(null);
  const branchOptions = $derived<SelectOption<string>[]>([
    { value: "", label: "None" },
    ...(branches ?? []).map((b) => ({ value: b, label: b })),
  ]);
  const isProtectedBranch = $derived(
    ["main", "master", "old"].includes(s.mergeBranch.trim().toLowerCase())
  );
  onMount(() => {
    void load();
    void loadBranches();
  });
  async function loadBranches() {
    try {
      branches = await api.branches(repoId);
      if (s.mergeBranch && !branches.includes(s.mergeBranch)) s.mergeBranch = "";
    } catch {
      branches = [];
    }
  }
  async function load() {
    try {
      info = await api.releaseInfo(entry.id);
      loadError = null;
      if (!s.touched && !s.running) {
        s.version = info.next.patch ?? "1.0.0";
        s.mode = info.mode;
        s.build = !!info.buildCommand;
        s.notesFile = info.notesDir ? `${info.notesDir}/${s.version}.md` : null;
      }
    } catch (error) {
      loadError = messageOf(error);
    }
  }
  const tag = $derived(`${info?.tagPrefix ?? entry.tagPrefix}${s.version.trim()}`);
  const hasWorkflow = $derived(!!entry.releaseWorkflow);
  const steps = $derived<StepId[]>([
    ...(s.mergeBranch ? (["merge"] as StepId[]) : []),
    ...(s.mode === "actions" ? actionsSteps : localSteps),
  ]);
  const versionFiles = $derived(info?.versions.files ?? []);
  /** The version files the release changes (not the ones skipped). */
  const activeFiles = $derived(versionFiles.filter((file) => !file.skipped).length);
  const mismatchedFiles = $derived(info?.versions.mismatched ?? []);
  const mismatched = $derived(mismatchedFiles.length > 0);
  const commits = $derived(info?.commits ?? []);
  const lastTag = $derived(info?.lastTag ?? null);
  const ownChanges = $derived(entry.changes);
  const modes = $derived([
    { id: "local", label: "Build here", title: "MYLE builds, then makes the GitHub release and uploads the files" },
    { id: "actions", label: "GitHub Actions", disabled: !hasWorkflow, title: hasWorkflow ? `Pushing ${tag} starts ${entry.releaseWorkflow}; it builds and publishes` : "No workflow of this repository runs on a pushed tag" },
  ] as const);
  const TARGETS = [
    { id: "windows", label: "Windows only", title: "The tag says Build: windows; the phone apps are skipped" },
    { id: "full", label: "Everything", title: "Every workflow of the tag builds: Windows, phones and the rest" },
  ] as const;
  const hasOptions = $derived(!!s.mergeBranch || s.mode === "local" || !!info?.notesDir || ownChanges > 0);
  function pickVersion(version: string) {
    s.version = version;
    s.touched = true;
    if (info?.notesDir && s.notesFile !== null) s.notesFile = `${info.notesDir}/${version.trim()}.md`;
  }
  function setMode(mode: Mode) {
    s.mode = mode;
    s.touched = true;
    // The automatic choice is saved as none, so a new workflow is noticed.
    const auto: Mode = entry.releaseWorkflow ? "actions" : "local";
    void api.setEntry(entry.id, { releaseMode: mode === auto ? "" : mode }).catch(() => {});
  }
  async function toggleSkip(path: string) {
    const skip = new Set(entry.skipVersionFiles);
    if (skip.has(path)) skip.delete(path);
    else skip.add(path);
    try {
      await api.setEntry(entry.id, { skipVersionFiles: [...skip] });
      await gr.refresh(repoId);
      await load();
    } catch (error) {
      toast.error(messageOf(error));
    }
  }
  // The checks follow the form (a moment after the last change).
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const key = [s.version, s.mode, s.includeChanges, s.build, entry.changes, item.status?.branch.behind, item.status?.branch.head, gr.page?.account?.login].join("|");
    if (s.running || !info) return;
    clearTimeout(timer);
    void key;
    timer = setTimeout(() => void check(), 450);
    return () => clearTimeout(timer);
  });
  // The checks run again as the form changes; only the newest answer counts (an older one finishing later would show checks for another version).
  let checkSeq = 0;
  async function check() {
    if (!s.version.trim()) return;
    const seq = ++checkSeq;
    checking = true;
    try {
      const result = await api.preflight(entry.id, s.version.trim(), s.mode, s.includeChanges, s.mode === "local" && s.build);
      if (seq === checkSeq) checks = result;
    } catch (error) {
      if (seq === checkSeq) checks = [{ id: "check", state: "fail", message: messageOf(error), fix: null }];
    } finally {
      if (seq === checkSeq) checking = false;
    }
  }
  const failed = $derived(checks?.filter((c) => c.state === "fail") ?? []);
  function fix(check: Check) {
    switch (check.fix) {
      case "pull":
        void gr.pull(repoId);
        break;
      case "commit":
        gr.setTab("changes");
        break;
      case "connect":
        gr.settingsOpen = "account";
        break;
      case "build":
        gr.setTab("build");
        break;
    }
  }
  const fixLabels: Record<string, string> = { pull: "Pull", commit: "Open Changes", connect: "Connect", build: "Open Build" };
  function writeNotes(polish: boolean) {
    void gr.ai({
      run: (provider) => api.aiNotes(entry.id, s.version.trim(), provider, polish ? s.notes : null),
      apply: (notes) => {
        s.notes = notes.notes;
        if (notes.title && !s.title.trim()) s.title = notes.title;
        s.touched = true;
      },
      setBusy: (value) => (writing = value),
    });
  }
  async function findFiles() {
    finding = true;
    try {
      found = await api.artifacts(entry.id, 0);
      s.assets = found.filter((a) => a.kind === "installer" || a.kind === "update" || a.kind === "signature").map((a) => a.path);
    } catch (error) {
      toast.error(messageOf(error));
    } finally {
      finding = false;
    }
  }
  // Files from a build made here, offered when the release doesn't build.
  const lastBuild = $derived(gr.builds.get(entry.id));
  $effect(() => {
    if (!found && lastBuild?.artifacts.length && !lastBuild.running) {
      found = lastBuild.artifacts;
      if (s.assets === null) s.assets = lastBuild.selected.slice();
    }
  });
  function toggleAsset(path: string) {
    const list = new Set(s.assets ?? []);
    if (list.has(path)) list.delete(path);
    else list.add(path);
    s.assets = [...list];
  }
  // The GitHub repository's name ("MYLE"), not the folder's ("Make_Your_Life_Easier.A.E").
  const repoName = $derived(item.status?.remote?.repo ?? item.repo.name);
  const defaultTitle = $derived(entry.monorepo ? `${entry.name} ${tag}` : `${repoName} ${tag}`);
  async function release() {
    if (s.running) return;
    const version = s.version.trim();
    const local = s.mode === "local";
    const parts = [
      s.mergeBranch ? `${s.mergeBranch} is merged into ${info?.branch ?? "the branch"}` : "",
      `The version files become ${version}`,
      local && s.build ? "the project is built" : "",
      `a commit and the tag ${tag} are pushed to ${info?.branch ?? "the branch"}`,
      local
        ? `a ${s.draft ? "draft " : ""}release with ${local && !s.build ? (s.assets?.length ?? 0) : "the built"} files is ${s.draft ? "made" : "published"}`
        : `GitHub Actions (${entry.releaseWorkflow ?? "the workflow"}) builds ${s.target === "windows" ? "the Windows .exe only" : "everything"} and publishes it`,
    ].filter(Boolean);
    const ok = await confirm({
      title: `Release ${tag}?`,
      message: `${parts.join(", ")}. Before the push, a failure puts everything back.`,
      confirmLabel: "Release",
    });
    if (!ok) return;
    s.start();
    try {
      const outcome = await api.release(
        {
          entryId: entry.id,
          version,
          mode: s.mode,
          build: local && s.build,
          command: null,
          includeChanges: s.includeChanges,
          commitMessage: s.commitMessage.trim() || null,
          title: s.title.trim() || defaultTitle,
          notes: s.notes,
          assets: local && !s.build ? (s.assets ?? []) : null,
          draft: s.draft,
          prerelease: s.prerelease,
          makeLatest: s.makeLatest && !s.prerelease,
          notesFile: s.mode === "actions" && s.notesFile ? s.notesFile : null,
          mergeBranch: s.mergeBranch || null,
          deleteMergedBranch: s.mergeBranch ? s.deleteMergedBranch && !isProtectedBranch : false,
          target: s.mode === "actions" ? s.target : null,
        },
        (event) => s.apply(event),
      );
      finish(outcome);
    } catch (error) {
      s.outcome = null;
      gr.showProblem(problemOf(error), repoId);
    } finally {
      stopping = false;
      s.running = false;
      await gr.refresh(repoId);
      await gr.loadRemote(repoId);
      void load();
    }
  }
  function finish(outcome: ReleaseOutcome) {
    stopping = false;
    s.outcome = outcome;
    if (outcome.ok) {
      s.touched = false;
      s.notes = "";
      s.title = "";
      s.commitMessage = "";
      s.assets = null;
      found = null;
      void loadBranches();
      const url = outcome.release?.htmlUrl ?? outcome.run?.htmlUrl;
      toast.success(`${outcome.tag} is out.`, url ? { label: "Open", run: () => void openUrl(url) } : undefined);
    }
  }
  async function resume() {
    const resumeState = s.outcome?.resume;
    if (!resumeState || s.running) return;
    const before = s.outcome;
    s.start();
    stopping = false;
    try {
      const outcome = await api.resume(entry.id, resumeState, (event) => s.apply(event));
      finish({ ...outcome, version: outcome.version || before?.version || "", tag: outcome.tag || before?.tag || "" });
    } catch (error) {
      s.outcome = before;
      gr.showProblem(problemOf(error), repoId);
    } finally {
      stopping = false;
      s.running = false;
      void gr.loadRemote(repoId);
    }
  }
  async function watchAgain() {
    const commit = s.outcome?.commit;
    if (!commit || s.running) return;
    const before = s.outcome;
    s.running = true;
    stopping = false;
    try {
      const run = await api.watch(entry.id, commit, before?.tag ?? null, (event) => s.apply(event));
      if (before) s.outcome = { ...before, run, ok: runState(run) === "ok", problem: runState(run) === "ok" ? null : before.problem };
    } catch (error) {
      gr.showProblem(problemOf(error), repoId);
    } finally {
      stopping = false;
      s.running = false;
      void gr.loadRemote(repoId);
    }
  }
  /* Following the workflow on GitHub: the tag is out, so stopping means either no longer following, or cancelling the run there. */
  const following = $derived(s.mode === "actions" && s.steps.workflow?.state === "running");
  /** The failures' box: brought into view when a failure is told. */
  let failuresBox = $state<HTMLElement>();
  let failuresSeen = 0;
  $effect(() => {
    const count = s.failures.length;
    if (count > failuresSeen) failuresBox?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    failuresSeen = count;
  });
  async function stopFollowing() {
    if (stopping) return;
    stopping = true;
    try {
      await api.cancel(repoId);
    } catch (error) {
      toast.error(messageOf(error));
      stopping = false;
    }
  }
  async function cancelOnGithub() {
    const run = s.run;
    if (stopping || !run?.id) return;
    const ok = await confirm({
      title: "Cancel the run on GitHub?",
      message: `${run.name ?? "The workflow"} stops on GitHub, and ${tag} is not published by it. The tag stays pushed.`,
      confirmLabel: "Cancel the run",
      danger: true,
    });
    if (!ok) return;
    stopping = true;
    try {
      await api.cancelCi(repoId, run.id);
      await api.cancel(repoId);
    } catch (error) {
      toast.error(`The run goes on on GitHub: ${messageOf(error)}`, { label: "Open", run: () => void openUrl(run.htmlUrl) });
      stopping = false;
    }
  }
  async function cancel() {
    if (stopping) return;
    stopping = true;
    try {
      await api.cancel(repoId);
      const run = s.run;
      if (run?.id) {
        void api.cancelCi(repoId, run.id).catch((error) =>
          toast.error(`The run goes on on GitHub: ${messageOf(error)}`, {
            label: "Open",
            run: () => void openUrl(run.htmlUrl),
          }),
        );
      }
    } catch (error) {
      toast.error(messageOf(error));
      stopping = false;
    }
  }
  function stepIcon(id: StepId) {
    return s.steps[id]?.state ?? null;
  }
  const showForm = $derived(!s.running && !s.outcome);
  const uploadPercent = $derived(s.upload && s.upload.total ? Math.round((s.upload.sent / s.upload.total) * 100) : 0);
</script>
<div class="release">
  {#if loadError}
    <Banner tone="bad">
      {loadError}
      {#snippet actions()}<button class="btn small" onclick={() => void load()}>Try again</button>{/snippet}
    </Banner>
  {:else if !info}
    <Skeleton shape="text" label="Reading the versions and commits" />
  {:else if showForm}
    <div class="field">
      <span class="label">Version</span>
      <div class="row wrap">
        {#each ["patch", "minor", "major"] as const as bump (bump)}
          {#if info.next[bump]}
            <button class="chip" class:active={s.version === info.next[bump]} aria-pressed={s.version === info.next[bump]} onclick={() => pickVersion(info!.next[bump]!)} title={`${bump[0].toUpperCase() + bump.slice(1)} release`}>
              {info.next[bump]}
            </button>
          {/if}
        {/each}
        <input class="input version" value={s.version} oninput={(e) => pickVersion((e.currentTarget as HTMLInputElement).value)} aria-label="Version" spellcheck="false" />
        <span class="dim">tag <code>{tag}</code></span>
        <span class="grow"></span>
        <Popover align="end" bind:open={commitsOpen}>
          {#snippet trigger({ toggle, open })}
            <button class="btn small" class:warn={!versionFiles.length || mismatched} aria-expanded={open} aria-haspopup="dialog" onclick={toggle}
              title="{activeFiles} version {activeFiles === 1 ? 'file' : 'files'} and {commits.length} {commits.length === 1 ? 'commit' : 'commits'} since {lastTag?.name ?? 'the start'}">
              {#if !versionFiles.length || mismatched}<TriangleAlert size={13} />{/if}
              {versionFiles.length ? `${activeFiles} ${activeFiles === 1 ? "file" : "files"}` : "No version file"} · {commits.length} {commits.length === 1 ? "commit" : "commits"}
              <ChevronDown size={13} />
            </button>
          {/snippet}
          {#snippet children()}
            <div class="menu pop" role="dialog" aria-label="Version files and commits">
              <h4>Version files</h4>
              {#if versionFiles.length}
                {#each versionFiles as file (file.path)}
                  <label class="file" class:off={file.skipped}>
                    <input type="checkbox" class="check" checked={!file.skipped} onchange={() => void toggleSkip(file.path)} />
                    <code>{file.path}</code>
                    <span class="from" class:bad={mismatchedFiles.includes(file.path)}>{file.version}</span>
                    {#if !file.skipped}<ArrowRight size={12} /><span class="to">{s.version || "?"}</span>{/if}
                  </label>
                {/each}
                <p>Lock files (package-lock.json, Cargo.lock) follow.</p>
              {:else}
                <p>None was found: only the tag carries the version.</p>
              {/if}
              <h4>{commits.length} {commits.length === 1 ? "commit" : "commits"} since {lastTag?.name ?? "the start"}</h4>
              <p>
                {#if lastTag}Released {ago(lastTag.date)}{lastTag.legacy ? ", with a tag from before this app had its own" : ""}.
                {:else}This is the first release of the project.{/if}
              </p>
              <ul class="commits">
                {#each commits.slice(0, 80) as c (c.sha)}<li><code>{c.sha.slice(0, 7)}</code> {c.subject}</li>{/each}
              </ul>
            </div>
          {/snippet}
        </Popover>
      </div>
    </div>

    <div class="field">
      <span class="label">How</span>
      <div class="row wrap">
        <Tabs small label="How to release" tabs={modes} value={s.mode} onchange={setMode} />
        {#if s.mode === "actions"}<Tabs small label="What the workflows build" tabs={TARGETS} value={s.target} onchange={(target) => (s.target = target)} />{/if}
        <span class="grow"></span>
        <span class="merge" title="A branch that is merged into {info.branch ?? 'the branch'} before the release">
          <span class="dim">Merge</span>
          <Select bind:value={s.mergeBranch} options={branchOptions} disabled={branches === null} ariaLabel="Merge a branch into {info.branch ?? 'the branch'} first" minWidth="100px" align="end" />
          <button class="icon-btn" title="Read the branches again" aria-label="Read the branches again" onclick={() => void loadBranches()}><RefreshCw size={14} /></button>
        </span>
      </div>
    </div>

    {#if hasOptions}
      <div class="field">
        <span class="label">Options</span>
        <div class="row wrap options">
          {#if s.mergeBranch}
            {#if isProtectedBranch}
              <span class="dim"><code>{s.mergeBranch}</code> is kept (a protected branch)</span>
            {:else}
              <label class="opt" title="origin/{s.mergeBranch} is merged into {info.branch ?? 'the branch'} first; a conflict stops the release and changes nothing">
                <input type="checkbox" class="switch" bind:checked={s.deleteMergedBranch} />
                <span>Delete <code>{s.mergeBranch}</code> once released</span>
              </label>
            {/if}
          {/if}
          {#if s.mode === "local"}
            <label class="opt" title={info.buildCommand ? info.buildSteps.join(" → ") : "No build command: set one in Build"}>
              <input type="checkbox" class="switch" bind:checked={s.build} onchange={() => (s.touched = true)} disabled={!info.buildCommand} />
              <span>Build first {#if info.buildCommand}<code>{info.buildCommand}</code>{:else}(none set){/if}</span>
            </label>
            {#if !s.build}
              <Popover align="start">
                {#snippet trigger({ toggle, open })}
                  <button class="btn small" aria-expanded={open} aria-haspopup="dialog" onclick={toggle}>{s.assets?.length ?? 0} {s.assets?.length === 1 ? "file" : "files"} to attach <ChevronDown size={13} /></button>
                {/snippet}
                {#snippet children()}
                  <div class="menu pop" role="dialog" aria-label="Files to attach">
                    <div class="pop-head">
                      <h4>Files to attach</h4>
                      <button class="btn small ghost" disabled={finding} onclick={() => void findFiles()}>
                        {#if finding}<LoaderCircle size={13} class="spin" />{:else}<RefreshCw size={13} />{/if} Find built files
                      </button>
                    </div>
                    {#if found?.length}
                      {#each found as a (a.path)}
                        <label class="file">
                          <input type="checkbox" class="check" checked={s.assets?.includes(a.path) ?? false} onchange={() => toggleAsset(a.path)} />
                          <span class="name">{a.name}</span>
                          <small>{formatBytes(a.size)} · {ago(a.modified)}</small>
                        </label>
                      {/each}
                    {:else if found}
                      <p>No built files were found. Build the project, or release without files.</p>
                    {:else}
                      <p>None yet: the release has no files unless you pick some.</p>
                    {/if}
                  </div>
                {/snippet}
              </Popover>
            {/if}
          {:else if info.notesDir}
            <label class="opt" title="Saved to {info.notesDir}/{s.version.trim()}.md in the release commit; the workflow publishes them">
              <input type="checkbox" class="switch" checked={!!s.notesFile} onchange={(e) => (s.notesFile = (e.currentTarget as HTMLInputElement).checked ? `${info!.notesDir}/${s.version.trim()}.md` : null)} />
              <span>Keep the notes in a file</span>
            </label>
          {/if}
          {#if ownChanges > 0}
            <label class="opt" title="Commit the {ownChanges} uncommitted {ownChanges === 1 ? 'change' : 'changes'} with the release">
              <input type="checkbox" class="switch" bind:checked={s.includeChanges} />
              <span>With {ownChanges} uncommitted {ownChanges === 1 ? "change" : "changes"}</span>
            </label>
          {/if}
        </div>
      </div>
    {/if}

    {#if s.mode === "local" && s.build && info.fullBuild}
      <Banner tone="warn">
        This builds only a part of the project. All of it is <code>{info.fullBuild}</code>.
        {#snippet actions()}<button class="btn small" onclick={() => gr.setTab("build")}>Change it in Build</button>{/snippet}
      </Banner>
    {/if}

    <div class="field">
      <span class="label">Title</span>
      <div class="row">
        <input class="input title" bind:value={s.title} placeholder={defaultTitle} aria-label="Release title" oninput={() => (s.touched = true)} />
        <span class="label beside">Commit</span>
        <input class="input commit" bind:value={s.commitMessage} placeholder={entry.monorepo ? `${entry.name} ${s.version.trim()}` : `Release ${s.version.trim()}`} aria-label="Commit message" />
      </div>
    </div>

    <div class="field words">
      <div class="label tools">
        <span>Notes</span>
        <button class="btn small" disabled={writing} aria-label="AI notes" onclick={() => (gr.aiReady ? writeNotes(false) : (gr.settingsOpen = "ai"))} title="Write the notes from the commits since the last release">
          {#if writing}<LoaderCircle size={13} class="spin" />{:else}<Sparkles size={13} />{/if} <span>AI notes</span>
        </button>
        {#if s.notes.trim()}
          <button class="btn small" disabled={writing} aria-label="Polish" onclick={() => (gr.aiReady ? writeNotes(true) : (gr.settingsOpen = "ai"))} title="Better words for what you wrote">
            <WandSparkles size={13} /> <span>Polish</span>
          </button>
        {/if}
      </div>
      <textarea class="input" bind:value={s.notes}
        placeholder={s.mode === "actions" ? "What changed (Markdown). Left empty, GitHub lists the changes since the last release." : "What changed (Markdown)"}
        aria-label="Release notes" oninput={() => (s.touched = true)}></textarea>
    </div>

    <!-- A failing check shows here, one line each; all of them behind the button below -->
    {#if checks?.some((c) => c.state !== "ok")}
      <ul class="checks shown" aria-label="Checks to look at">
        {#each checks.filter((c) => c.state !== "ok") as c (c.id)}{@render checkRow(c)}{/each}
      </ul>
    {/if}

    <div class="go">
      <Popover placement="top" align="start">
        {#snippet trigger({ toggle, open })}
          <button class="btn small checked" class:bad={failed.length > 0} class:ok={!!checks && !checking && !failed.length} aria-expanded={open} aria-haspopup="dialog" onclick={toggle}>
            {#if checking || !checks}<LoaderCircle size={13} class="spin" /> Checking…
            {:else if failed.length}<CircleX size={13} /> {failed.length} {failed.length === 1 ? "check fails" : "checks fail"}
            {:else}<CircleCheck size={13} /> {checks.every((c) => c.state === "ok") ? "Every check passed" : `${checks.filter((c) => c.state === "ok").length} of ${checks.length} checks passed`}{/if}
          </button>
        {/snippet}
        {#snippet children()}
          <div class="menu pop" role="dialog" aria-label="Checks">
            <div class="pop-head">
              <h4>Checks</h4>
              <button class="icon-btn" aria-label="Check again" title="Check again" onclick={() => void check()}><RefreshCw size={14} /></button>
            </div>
            {#if checks}<ul class="checks">{#each checks as c (c.id)}{@render checkRow(c)}{/each}</ul>{/if}
          </div>
        {/snippet}
      </Popover>
      {#if s.mode === "local"}<label class="opt"><input type="checkbox" class="check" bind:checked={s.draft} /> Draft</label>{/if}
      <label class="opt"><input type="checkbox" class="check" bind:checked={s.prerelease} /> Pre-release</label>
      <label class="opt"><input type="checkbox" class="check" bind:checked={s.makeLatest} disabled={s.prerelease} /> Latest</label>
      <span class="grow"></span>
      <button class="btn primary" disabled={!!busy || checking || !checks || failed.length > 0 || !s.version.trim()} onclick={() => void release()}>
        <Rocket size={15} /> Release {tag}
      </button>
    </div>
  {:else}
    <!-- The run -->
    <div class="run-head">
      <h3>
        {#if s.running}{stopping ? "Stopping" : "Releasing"} {tag}{:else}{s.outcome?.tag ?? tag}{/if}
      </h3>
      {#if s.running}
        <Badge tone={stopping ? "warn" : "info"}>{stopping ? "Putting it back" : "In progress"}</Badge>
      {:else}
        <Badge tone={s.outcome?.ok ? "good" : s.outcome?.cancelled ? "plain" : "bad"}>{s.outcome?.ok ? "Published" : s.outcome?.cancelled ? "Cancelled" : "Failed"}</Badge>
      {/if}
      <span class="grow"></span>
      {#if s.running && following}
        <!-- The tag is pushed: the release goes on on GitHub whatever MYLE does. -->
        <button class="btn small" disabled={stopping} onclick={() => void stopFollowing()} title="MYLE stops following the run; it goes on on GitHub">Stop following</button>
        <button class="btn small danger" disabled={stopping || !s.run?.id} onclick={() => void cancelOnGithub()} title="Cancel the workflow run on GitHub">
          {#if stopping}<LoaderCircle size={13} class="spin" />{:else}<CircleSlash size={13} />{/if} Cancel the run
        </button>
      {:else if s.running}
        <button class="btn small danger" disabled={stopping} onclick={() => void cancel()}>
          {#if stopping}<LoaderCircle size={13} class="spin" /> Stopping…{:else}<Square size={12} /> Stop{/if}
        </button>
      {/if}
    </div>

    {#if s.outcome && !s.running}
      {@const out = s.outcome}
      <Banner tone={out.ok ? "good" : out.cancelled ? "warn" : "bad"} title={out.ok ? `${out.tag} is published` : out.cancelled ? "The release was cancelled" : "The release stopped"}>
        {#if out.ok}
          {out.release?.draft ? "It is a draft on GitHub, for you to publish." : "It is on GitHub."}
        {:else}
          {out.problem?.message ?? ""}
          {#if out.rolledBack}Nothing was pushed: the version files and the commit were put back.{/if}
        {/if}
        {#snippet actions()}
          {#if !out.ok && !out.cancelled}
            {#if out.resume}
              <button class="btn small primary" disabled={!!busy} onclick={() => void resume()}><RotateCcw size={13} /> Go on from here</button>
            {:else if out.commit && s.mode === "actions"}
              <button class="btn small" disabled={!!busy} onclick={() => void watchAgain()}><RefreshCw size={13} /> Follow the run</button>
            {/if}
          {/if}
          {#if out.release}<button class="btn small" onclick={() => void openUrl(out.release!.htmlUrl)}><ExternalLink size={13} /> Open the release</button>{/if}
          {#if out.run}<button class="btn small" onclick={() => void openUrl(out.run!.htmlUrl)}><ExternalLink size={13} /> Open the run</button>{/if}
        {/snippet}
      </Banner>
    {/if}

    {#if s.failures.length}
      <div class="failures" role="alert" bind:this={failuresBox}>
        {#each s.failures as f (failureKey(f))}
          <div class="failure">
            <p class="f-head">
              <CircleX size={14} />
              <strong>{f.job}</strong>{#if f.step}<span>failed at <b>{f.step}</b></span>{/if}
              {#if f.url}<button class="link" onclick={() => void openUrl(f.url!)}>Open the job <ExternalLink size={11} /></button>{/if}
            </p>
            {#each f.errors.slice(0, 5) as e, i (i)}<p class="f-error selectable">{e}</p>{/each}
            {#if f.logTail}<pre class="selectable">{f.logTail}</pre>{/if}
          </div>
        {/each}
      </div>
    {/if}

    <ol class="steps">
      {#each steps as id (id)}
        {@const state = stepIcon(id)}
        <li class="step s-{state ?? 'waiting'}">
          {#if state === "running"}<LoaderCircle size={15} class="spin" />{:else if state === "done"}<CircleCheck size={15} />{:else if state === "failed"}<CircleX size={15} />{:else if state === "skipped"}<CircleDashed size={15} />{:else}<Circle size={15} />{/if}
          <span class="step-name">{stepLabels[id]}<span class="sr-only">: {state ?? "waiting"}</span></span>
          {#if s.steps[id]?.message}<span class="msg">{s.steps[id]?.message}</span>{/if}
        </li>
        {#if id === "upload" && s.upload && state === "running"}
          <li class="under">
            <span class="msg">{s.upload.name} ({s.upload.index + 1} of {s.upload.count}), {formatBytes(s.upload.sent)} of {formatBytes(s.upload.total)}</span>
            <ProgressBar value={uploadPercent / 100} label="Upload" thin />
          </li>
        {/if}
        {#if id === "workflow" && (s.run || s.jobs.length)}
          <li class="under">
            {#if s.run}<button class="link" onclick={() => void openUrl(s.run!.htmlUrl)}>{s.run.name ?? "Workflow run"} <ExternalLink size={11} /></button>{/if}
            {#each s.jobs as job (job.id)}
              {@const js = runState(job)}
              {@const at = job.steps.find((step) => (js === "running" ? step.status === "in_progress" : js === "failed" && step.conclusion === "failure"))}
              <div class="job j-{js}">
                {#if js === "running"}<LoaderCircle size={13} class="spin" />{:else if js === "ok"}<CircleCheck size={13} />{:else if js === "failed"}<CircleX size={13} />{:else}<CircleDashed size={13} />{/if}
                <strong>{job.name}</strong>
                {#if at}<span>{at.name}</span>{/if}
              </div>
            {/each}
          </li>
        {/if}
      {/each}
    </ol>

    {#if s.steps.build && s.mode === "local" && (s.steps.build.state === "running" || s.steps.build.state === "failed")}
      <div class="build-log"><BuildLog session={s.buildLog} entryId={entry.id} compact /></div>
    {/if}
    {#if s.log.length}
      <Disclosure title="What git and the build said"><Console lines={s.log} label="What git and the build said" active={s.running} /></Disclosure>
    {/if}
    {#if s.outcome && !s.running}
      <div><button class="btn" onclick={() => (s.outcome = null)}><ArrowLeft size={14} /> {s.outcome.ok ? "Make the next release" : "Back to the form"}</button></div>
    {/if}
  {/if}
</div>

{#snippet checkRow(c: Check)}
  <li class="c-{c.state}">
    {#if c.state === "ok"}<CircleCheck size={14} />{:else if c.state === "warn"}<CircleAlert size={14} />{:else}<CircleX size={14} />{/if}
    <span>{c.message}</span>
    {#if c.fix && c.state !== "ok"}<button class="btn small" onclick={() => fix(c)}>{fixLabels[c.fix] ?? "Fix"}</button>{/if}
  </li>
{/snippet}

<style>
  .release { display: flex; flex: 1; flex-direction: column; gap: 10px; min-height: 0; padding: 14px 18px 18px; overflow: auto; container: release / inline-size; }

  .release > :global(*) { flex: none; }

  /* The form: names at the left, and the notes take the height that is left. */
  .field { display: grid; grid-template-columns: 78px minmax(0, 1fr); align-items: center; gap: 6px 14px; }

  .label { color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  .row { display: flex; align-items: center; gap: 8px; min-width: 0; }

  .wrap { flex-wrap: wrap; }

  .grow { flex: 1; }

  .dim { color: var(--text-3); font-size: var(--fs-sm); white-space: nowrap; }

  code { font-family: var(--font-mono); font-size: var(--fs-xs); }

  .chip,
  .version { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .version { width: 96px; }

  .btn.warn { color: var(--warn); }

  .options { gap: 8px 20px; }

  .opt { display: flex; align-items: center; gap: 9px; color: var(--text-2); font-size: var(--fs-md); white-space: nowrap; }

  .opt code { color: var(--text-3); }

  .title { flex: 1.3; min-width: 0; }

  .commit { flex: 1; min-width: 0; }

  .beside { margin-left: 8px; }

  .merge { display: flex; align-items: center; gap: 8px; }

  .merge .icon-btn { margin-left: -4px; }

  .release > .words { flex: 1 1 0; grid-template-rows: minmax(0, 1fr); align-items: stretch; min-height: 104px; }

  .tools { display: flex; flex-direction: column; align-items: stretch; gap: 8px; padding-top: 7px; }

  .tools .btn { padding: 0 8px; }

  textarea { height: 100%; min-height: 0; padding: 10px 12px; resize: none; font-family: var(--font-mono); font-size: var(--fs-sm); line-height: 1.5; }

  .go { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 18px; padding-top: 12px; border-top: 1px solid var(--line); }

  .checked.ok :global(svg) { color: var(--ok); }

  .checked.bad { color: var(--danger); }

  /* What the small windows hold */
  .pop { display: grid; gap: 3px; width: min(460px, 80vw); max-height: 340px; padding: 10px; overflow: auto; }

  .pop h4 { padding: 4px 6px; font-size: var(--fs-md); font-weight: 700; }

  .pop p { padding: 0 6px 4px; color: var(--text-3); font-size: var(--fs-sm); }

  .pop-head { display: flex; align-items: center; justify-content: space-between; }

  .file { display: flex; align-items: center; gap: 9px; min-height: 30px; padding: 4px 6px; border-radius: var(--radius-xs); font-size: var(--fs-sm); }

  .file:hover { background: var(--hover); }

  .file.off { opacity: 0.55; }

  .file code,
  .name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .file small { color: var(--text-3); font-size: var(--fs-xs); }

  .from,
  .to { color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); }

  .from.bad { color: var(--warn); }

  .to { color: var(--ok); }

  .commits { display: grid; gap: 4px; max-height: 150px; margin: 0; padding: 10px 12px; overflow: auto; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-sm); list-style: none; }

  .commits code { color: var(--text-3); }

  .checks { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }

  .checks.shown { max-height: 72px; overflow: auto; }

  .checks li { display: flex; align-items: center; gap: 9px; min-height: 30px; padding: 1px 6px; font-size: var(--fs-sm); }

  .checks li :global(svg) { flex: none; }

  .checks li span { flex: 1; color: var(--text-2); }

  .c-ok { color: var(--ok); }
  .c-warn { color: var(--warn); }
  .c-fail { color: var(--danger); }

  /* The run */
  .run-head { display: flex; align-items: center; gap: 10px; min-height: var(--btn-h-small); }

  h3 { font-size: var(--fs-lg); font-weight: 700; }

  .steps { display: grid; margin: 0; padding: 6px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  .step { display: flex; align-items: center; gap: 11px; min-height: 32px; padding: 4px 10px; color: var(--text-3); font-size: var(--fs-md); }

  .step :global(svg) { flex: none; }

  .step-name { flex: none; min-width: 130px; color: var(--text-2); }

  .s-running .step-name { color: var(--text-1); font-weight: 700; }

  .s-waiting .step-name,
  .s-skipped .step-name { color: var(--text-3); }

  .s-running,
  .j-running { color: var(--info); }
  .s-done,
  .j-ok { color: var(--ok); }
  .s-failed,
  .j-failed { color: var(--danger); }

  .msg { min-width: 0; overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .under { display: grid; justify-items: start; gap: 6px; padding: 2px 10px 8px 36px; font-size: var(--fs-sm); }

  .under > :global(.track) { width: 100%; }

  .job { display: flex; align-items: center; gap: 8px; }

  .job strong { color: var(--text-2); font-weight: 600; }

  .job span { color: var(--text-3); }

  .failures { display: grid; gap: 10px; max-height: 300px; padding: 12px 14px; overflow: auto; border: 1px solid color-mix(in srgb, var(--danger) 32%, transparent); border-radius: var(--radius-md); background: color-mix(in srgb, var(--danger) 7%, transparent); }

  .failure { display: grid; gap: 5px; }

  .f-head { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; font-size: var(--fs-md); }

  .f-head > :global(svg) { color: var(--danger); }

  .f-head span { color: var(--text-2); }

  .f-error { color: var(--danger); font-size: var(--fs-sm); overflow-wrap: anywhere; }

  pre { max-height: 180px; margin: 0; padding: 10px 12px; overflow: auto; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-xs); line-height: 1.5; white-space: pre-wrap; }

  .build-log { display: flex; flex-direction: column; gap: 8px; }

  /* A narrow page: the fields say themselves what they are, and the notes keep their buttons beside them, without words. */
  @container release (max-width: 640px) {
    .field { grid-template-columns: minmax(0, 1fr); }
    .field > .label:not(.tools),
    .beside,
    .tools span { display: none; }
    .release > .words { grid-template-columns: minmax(0, 1fr) auto; }
    .words textarea { order: -1; }
    .tools { flex-direction: row; align-items: flex-start; gap: 6px; padding-top: 0; }
    .tools .btn { width: var(--btn-h-small); padding: 0; }
  }

  /* A low window: everything still shows at once, without a scroll bar. */
  @media (max-height: 800px) {
    .release { gap: 6px; padding: 10px 18px 12px; }
    .release > .words { min-height: 36px; }
    .checks li { min-height: 24px; }
    .checks li .btn { height: 24px; }
    .go { padding-top: 7px; }
  }
</style>
