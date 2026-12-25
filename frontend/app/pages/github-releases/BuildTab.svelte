<script lang="ts">
  // Building a project: the detected commands (or a typed one), a live log, and a Problems panel whose items open in VS Code.
  import { onMount, untrack } from "svelte";
  import Circle from "@lucide/svelte/icons/circle";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import Copy from "@lucide/svelte/icons/copy";
  import Download from "@lucide/svelte/icons/download";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Play from "@lucide/svelte/icons/play";
  import Square from "@lucide/svelte/icons/square";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import {
    githubReleasesApi as api,
    messageOf,
    type Artifact,
    type BuildInfo,
    type EntryStatus,
  } from "./api";
  import BuildLog from "./BuildLog.svelte";
  import { formatBytes, ago, formatDuration } from "../../../lib/format";
  import { githubReleases as gr, stepReached, type ListItem } from "./state.svelte";

  let { item, entry }: { item: ListItem; entry: EntryStatus } = $props();

  const repoId = $derived(item.repo.id);
  // The panel is made again for another project, so the id stays.
  const session = gr.build(untrack(() => entry.id));
  const busy = $derived(gr.running(repoId));

  let info = $state<BuildInfo | null>(null);
  let error = $state<string | null>(null);
  let customOpen = $state(false);
  let custom = $state("");
  let problemsOpen = $state(false);
  let copied = $state<string | null>(null);

  onMount(() => {
    void load();
  });

  async function load() {
    try {
      info = await api.buildInfo(entry.id);
      error = null;
      custom = info.customCommand ?? "";
      if (info.customCommand) customOpen = true;
    } catch (e) {
      error = messageOf(e);
    }
  }

  const options = $derived((info?.plan.options ?? []).map((o) => ({ value: o.id, label: o.label })));
  const choice = $derived(info?.choice ?? info?.plan.options[0]?.id ?? "");
  const command = $derived(info?.customCommand ?? info?.plan.options.find((o) => o.id === choice)?.command ?? info?.plan.options[0]?.command ?? null);
  const option = $derived(info?.customCommand ? null : (info?.plan.options.find((o) => o.id === choice) ?? info?.plan.options[0] ?? null));
  /** The project's whole build, when another command is picked or typed. */
  const fullOption = $derived(info?.plan.options.find((o) => o.full) ?? null);
  const partial = $derived(!!fullOption && !!command && command !== fullOption.command);
  const steps = $derived(option?.steps ?? []);
  // The steps light up as the build reaches them (when this command runs).
  const tracking = $derived(session.command === command && !session.install && (session.running || !!session.outcome));
  const reached = $derived(tracking ? stepReached(session.stages, steps.map((s) => s.title)) : -1);
  function stepState(index: number): "done" | "running" | "failed" | "waiting" {
    if (!tracking) return "waiting";
    if (session.outcome?.ok) return "done";
    if (index < reached) return "done";
    if (index === reached) return session.running ? "running" : "failed";
    return "waiting";
  }

  async function choose(id: string) {
    if (!info) return;
    info.choice = id;
    info.customCommand = null;
    custom = "";
    try {
      await api.setEntry(entry.id, { buildChoice: id, buildCommand: null });
    } catch (e) {
      toast.error(messageOf(e));
    }
  }

  async function saveCustom() {
    if (!info) return;
    const value = custom.trim();
    try {
      await api.setEntry(entry.id, { buildCommand: value || null });
      info.customCommand = value || null;
      toast.success(value ? "Custom build command saved." : "Using the detected command again.");
    } catch (e) {
      toast.error(messageOf(e));
    }
  }

  async function build(install: boolean) {
    const cmd = install ? info?.plan.installCommand : command;
    if (!cmd) return;
    const s = session;
    s.reset(cmd, install);
    problemsOpen = !install;
    try {
      const result = await api.build(entry.id, cmd, install, (event) => s.apply(event));
      s.finish(result.outcome);
      if (!install) {
        s.artifacts = result.artifacts;
        s.selected = result.selected;
        s.startedAt = result.startedAt;
      }
      if (result.outcome.ok) toast.success(install ? "Dependencies installed." : `Build finished in ${formatDuration(result.outcome.durationMs / 1000)}.`);
      else if (!result.outcome.cancelled) problemsOpen = true;
    } catch (e) {
      s.running = false;
      s.outcome = null;
      toast.error(messageOf(e));
    }
  }

  async function cancel() {
    await api.cancel(repoId);
  }


  async function reveal(path: string) {
    try {
      await api.reveal(entry.id, path);
    } catch (e) {
      toast.error(messageOf(e));
    }
  }

  async function checksum(artifact: Artifact) {
    try {
      const sha = await api.checksum(entry.id, artifact.path);
      await navigator.clipboard.writeText(sha);
      copied = artifact.path;
      setTimeout(() => (copied === artifact.path ? (copied = null) : null), 2000);
    } catch (e) {
      toast.error(messageOf(e));
    }
  }

  const kindLabels: Record<string, string> = { installer: "Installer", program: "Program", package: "Package", archive: "Archive", update: "Update file", signature: "Signature" };
</script>

<div class="build">
  {#if error}
    <Banner tone="bad">{error}</Banner>
  {:else if !info}
    <Skeleton shape="text" label="Looking at how it is built" />
  {:else}
    <div class="bar">
      {#if customOpen}
        <input class="input" bind:value={custom} placeholder="The command that builds this project" spellcheck="false" onkeydown={(e) => e.key === "Enter" && void saveCustom()} />
        <button class="btn small" onclick={() => void saveCustom()}>Save</button>
        <button class="icon-btn" title="Use a detected command" aria-label="Use a detected command" onclick={() => (customOpen = false)}><Pencil size={14} /></button>
      {:else if options.length}
        <Select value={choice} {options} fullWidth ariaLabel="Build command" onchange={choose} />
        <button class="icon-btn" title="Type a custom command" aria-label="Type a custom command" onclick={() => (customOpen = true)}><Pencil size={14} /></button>
      {:else}
        <span class="none">No build command was found for this project.</span>
        <button class="btn small" onclick={() => (customOpen = true)}><Pencil size={13} /> Type one</button>
      {/if}

      {#if info.plan.needsInstall && info.plan.installCommand && !session.running}
        <button class="btn small" disabled={!!busy} title={info.plan.installCommand} onclick={() => void build(true)}>
          <Download size={13} /> Install dependencies
        </button>
      {/if}
      {#if session.running}
        <button class="btn danger" onclick={() => void cancel()}><Square size={13} /> Cancel</button>
      {:else}
        <button class="btn primary" disabled={!!busy || !(customOpen ? custom.trim() : command)} onclick={() => (customOpen && custom.trim() !== (info?.customCommand ?? "") ? saveCustom().then(() => build(false)) : build(false))}>
          <Play size={14} /> Build
        </button>
      {/if}
    </div>

    {#if command && !customOpen}
      <code class="cmd selectable">{command}</code>
    {/if}
    {#if steps.length > 1 && !customOpen}
      <ol class="pipeline" aria-label="Build steps">
        {#each steps as step, i (i)}
          {@const state = stepState(i)}
          <li class="p-{state}" title={step.command ?? step.title}>
            {#if state === "done"}<CircleCheck size={13} />{:else if state === "running"}<LoaderCircle size={13} class="spin" />{:else if state === "failed"}<CircleX size={13} />{:else}<Circle size={13} />{/if}
            {step.title}
          </li>
        {/each}
      </ol>
    {/if}
    {#if partial && fullOption && !session.running}
      <Banner tone="warn">
        This runs only a part of the project's build{option?.id === "tauri" && option.label.includes("only") ? ": the app, without its installer" : ""}. All of it is <code>{fullOption.command}</code>.
        {#snippet actions()}<button class="btn small" onclick={() => void choose(fullOption!.id)}>Use the full build</button>{/snippet}
      </Banner>
    {/if}
    {#if info.lastBuild && !session.running && !session.outcome}
      <span class="last">Last build {ago(info.lastBuild.at)} · {formatDuration(info.lastBuild.durationMs / 1000)} · {info.lastBuild.lines.toLocaleString()} lines</span>
    {/if}

    {#if session.running || session.outcome || session.lines.length}
      <BuildLog {session} entryId={entry.id} bind:problemsOpen />
    {:else}
      <EmptyState icon={Play} title="Not built yet">Its output shows here, with every problem as a link into the editor.</EmptyState>
    {/if}

    {#if session.outcome?.ok && !session.install && !session.artifacts.length && session.command === command}
      <p class="none-made">The build made no files to ship (installers, archives, update files). Check its output folder.</p>
    {/if}
    {#if session.artifacts.length}
      <div class="artifacts">
        <h3 class="section-title">Files the build made <span class="count">{session.artifacts.length}</span></h3>
        {#each session.artifacts as artifact (artifact.path)}
          <div class="artifact">
            <div class="art-text">
              <strong>{artifact.name}</strong>
              <small>{kindLabels[artifact.kind] ?? "File"} · {formatBytes(artifact.size)} · {artifact.rel}</small>
            </div>
            <button class="icon-btn" title={copied === artifact.path ? "Copied" : "Copy the SHA-256"} aria-label="Copy the SHA-256" onclick={() => void checksum(artifact)}>
              {#if copied === artifact.path}<CircleCheck size={14} />{:else}<Copy size={14} />{/if}
            </button>
            <button class="icon-btn" title="Show in Explorer" aria-label="Show in Explorer" onclick={() => void reveal(artifact.path)}><FolderOpen size={14} /></button>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</div>

<style>
  .build { display: flex; flex: 1; flex-direction: column; gap: 10px; min-height: 0; padding: 14px 18px 18px; overflow-y: auto; }

  .build > :global(*) { flex: none; }

  .build > :global(.empty) { flex: 1; }

  .bar { display: flex; align-items: center; gap: 8px; min-width: 0; }

  .bar :global(.select) { flex: 1; min-width: 0; }

  .bar .input { flex: 1; min-width: 0; font-family: var(--font-mono); font-size: var(--fs-sm); }

  .none { flex: 1; color: var(--text-3); font-size: var(--fs-md); }

  .cmd { overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  code { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .last,
  .none-made { color: var(--text-3); font-size: var(--fs-sm); }

  .pipeline { display: flex; flex-wrap: wrap; gap: 6px 16px; margin: 0; padding: 0; color: var(--text-3); font-size: var(--fs-sm); list-style: none; }

  .pipeline li { display: flex; align-items: center; gap: 6px; }

  .p-done :global(svg) { color: var(--ok); }

  .p-running { color: var(--text-1); }

  .p-failed { color: var(--danger); }

  .artifacts { display: grid; gap: 2px; padding: 10px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .artifacts .section-title { margin: 2px 8px 6px; }

  .artifact { display: flex; align-items: center; gap: 6px; padding: 5px 8px; border-radius: var(--radius-sm); }

  .artifact:hover { background: var(--hover); }

  .art-text { display: grid; flex: 1; min-width: 0; }

  .art-text strong { overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .art-text small { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }
</style>
