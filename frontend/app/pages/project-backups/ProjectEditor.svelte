<script lang="ts">
  import { onMount } from "svelte";
  import Eye from "@lucide/svelte/icons/eye";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { projectBackupsApi as api, type Preview } from "./api";
  import PreviewList from "./PreviewList.svelte";
  import { parseLines, projectBackupsState as pb } from "./state.svelte";
  import { errorMessage } from "../../../lib/errors";

  const editing = pb.editor?.project ?? null;
  const fixMissing = pb.editor?.fixMissing ?? false;
  let name = $state(editing?.name ?? "");
  let appName = $state(editing?.appName ?? "");
  let appNameTouched = $state(!!editing);
  let sourcePath = $state(editing?.sourcePath ?? "");
  let closeApp = $state(editing?.closeApp ?? "");
  let extra = $state((editing?.extraExclusions ?? []).join("\n"));
  let keep = $state((editing?.keep ?? []).join("\n"));
  let preview = $state<Preview | null>(null);
  let previewError = $state<string | null>(null);
  let previewing = $state(false);

  const initial = JSON.stringify([editing?.name ?? "", editing?.appName ?? "", editing?.sourcePath ?? "", editing?.closeApp ?? "", (editing?.extraExclusions ?? []).join("\n"), (editing?.keep ?? []).join("\n")]);
  const dirty = $derived(JSON.stringify([name, appName, sourcePath, closeApp, extra, keep]) !== initial);

  // A preview still reading a big folder stops with the window.
  onMount(() => () => { if (previewing) void api.cancelPreview() });

  /** What was changed is asked about first. */
  async function close() {
    if (pb.busy) return;
    if (dirty && !(await confirm({ title: "Leave without saving?", message: "What you changed here is lost.", confirmLabel: "Leave", cancelLabel: "Keep editing", danger: true }))) return;
    pb.closeEditor();
  }

  /** A folder's name, made usable as a backup folder name. */
  function suggestAppName(path: string) {
    const last = path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? "";
    return last.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").replace(/[. ]+$/, "").trim();
  }

  function setSource(path: string) {
    sourcePath = path;
    preview = null;
    if (!appNameTouched) appName = suggestAppName(path);
    if (!name.trim()) name = suggestAppName(path);
  }

  async function chooseSource() {
    const path = await pb.pickFolder("Choose the project folder");
    if (path) setSource(path);
  }

  async function runPreview() {
    if (!sourcePath.trim()) return;
    previewing = true;
    previewError = null;
    try {
      preview = await api.preview({ sourcePath: sourcePath.trim(), projectId: editing?.id ?? null, extraExclusions: parseLines(extra), keep: parseLines(keep) });
    } catch (error) {
      preview = null;
      const reason = errorMessage(error);
      previewError = reason === "Cancelled." ? null : reason; // a newer preview (or closing) stopped this one
    } finally {
      previewing = false;
    }
  }

  function submit() {
    if (!name.trim() || !appName.trim() || !sourcePath.trim() || pb.busy) return;
    void pb.saveProject({
      id: editing?.id ?? "",
      name: name.trim(),
      appName: appName.trim(),
      sourcePath: sourcePath.trim(),
      closeApp: closeApp.trim() || null,
      extraExclusions: parseLines(extra),
      keep: parseLines(keep),
      lastBackup: editing?.lastBackup ?? null,
      lastResult: editing?.lastResult ?? null,
    });
  }
</script>

<Dialog title={fixMissing ? "Where is the project now?" : editing ? `Edit ${editing.name}` : "Add a project"} width={640} busy={!!pb.busy} onclose={() => void close()} onsubmit={submit}>
  {#if fixMissing}
    <Banner tone="warn">Its folder <code class="selectable">{editing?.sourcePath || "(none)"}</code> is not there. Choose where it is now, and the backup goes on.</Banner>
  {/if}

  <label class="field">
    Folder of the project
    <span class="row">
      <input class="input mono" value={sourcePath} disabled={!!pb.busy} placeholder="D:\Projects\MyApp" data-autofocus={fixMissing || undefined}
        oninput={(event) => setSource(event.currentTarget.value)} required />
      <button type="button" class="btn" disabled={!!pb.busy} onclick={chooseSource}><FolderSearch size={14} /> Choose</button>
    </span>
  </label>

  <div class="two">
    <label class="field">
      Name
      <input bind:value={name} class="input" disabled={!!pb.busy} maxlength="100" placeholder="My App" data-autofocus={!fixMissing || undefined} required />
    </label>
    <label class="field">
      <span>Name of its backups <small>folder and files</small></span>
      <input bind:value={appName} class="input mono" disabled={!!pb.busy} maxlength="100" placeholder="MyApp" oninput={() => (appNameTouched = true)} required />
    </label>
  </div>
  <p class="hint">They go to <code>Projects Backup\{appName.trim() || "MyApp"}</code> in your cloud folder, as <code>{appName.trim() || "MyApp"}_D&lt;day&gt;_V&lt;number&gt;.zip</code>.</p>

  <label class="field">
    <span>Close this program first <small>if it keeps its files open</small></span>
    <input bind:value={closeApp} class="input mono" disabled={!!pb.busy} maxlength="100" placeholder="MyApp.exe" />
  </label>

  <div class="two">
    <label class="field">
      <span>Leave out too <small>one on each line</small></span>
      <textarea bind:value={extra} class="input mono" rows="4" disabled={!!pb.busy} placeholder={"secrets/\n*.psd"} oninput={() => (preview = null)}></textarea>
    </label>
    <label class="field">
      <span>Always take <small>even if left out elsewhere</small></span>
      <textarea bind:value={keep} class="input mono" rows="4" disabled={!!pb.busy} placeholder={"build/\nvendor/keep.zip"} oninput={() => (preview = null)}></textarea>
    </label>
  </div>
  <p class="hint">The page's own list, “What is left out”, goes for every project (node_modules, dist, .git, caches). What Rust, .NET, Java, Python, C/C++, Flutter and Unity build is found by itself.</p>

  <div class="preview">
    <button type="button" class="btn" disabled={!sourcePath.trim() || previewing || !!pb.busy} onclick={runPreview}>
      {#if previewing}<LoaderCircle size={14} class="spin" /> Reading the folder…{:else}<Eye size={14} /> {preview ? "Look again" : "See what goes in"}{/if}
    </button>
    {#if previewError}<Banner tone="bad">{previewError}</Banner>{/if}
    {#if preview}<PreviewList {preview} />{/if}
  </div>

  {#snippet actions()}
    <button type="button" class="btn" disabled={!!pb.busy} onclick={() => void close()}>Cancel</button>
    <button type="submit" class="btn primary" disabled={!name.trim() || !appName.trim() || !sourcePath.trim() || !!pb.busy}>{pb.busy === "save" ? "Saving…" : fixMissing ? "Save and back up" : editing ? "Save" : "Add"}</button>
  {/snippet}
</Dialog>

<style>
  .field { display: grid; align-content: start; gap: 7px; min-width: 0; color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  small { color: var(--text-3); font-size: var(--fs-sm); font-weight: 400; }

  .two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }

  .row { display: flex; align-items: center; gap: 8px; }

  .row .input { flex: 1; min-width: 0; }

  .mono,
  code { font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 400; }

  code { overflow-wrap: anywhere; }

  textarea { min-height: 84px; resize: vertical; }

  p.hint { margin-top: -4px; color: var(--text-3); font-size: var(--fs-sm); }

  .preview { display: grid; justify-items: start; gap: 10px; }

  .preview > :global(:not(button)) { justify-self: stretch; }

  @media (max-width: 560px) {
    .two { grid-template-columns: minmax(0, 1fr); }
  }
</style>
