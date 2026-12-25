<script lang="ts">
  import { onMount } from "svelte";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import FolderCheck from "@lucide/svelte/icons/folder-check";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { formatBytes } from "../../../lib/format";
  import { projectBackupsApi as api, type CandidateFolder, type DriveInfo, type Project, type ProjectRelocation } from "./api";
  import { projectBackupsState as pb } from "./state.svelte";
  import { errorMessage } from "../../../lib/errors";

  interface ProjectRowState {
    project: Project;
    selected: boolean;
    newPath: string;
    candidates: CandidateFolder[];
    isManual: boolean;
  }

  let drives = $state<DriveInfo[]>([]);
  let selectedRoot = $state("A:\\");
  let scanning = $state(false);
  let scanError = $state<string | null>(null);
  let allCandidates = $state<CandidateFolder[]>([]);

  let prefixFrom = $state("");
  let prefixTo = $state("A:\\");
  let filterMissingOnly = $state(true);

  let rows = $state<ProjectRowState[]>([]);

  function normalize(str: string): string {
    return str.toLowerCase().replace(/[^a-z0-9]/g, "");
  }

  function getFolderStem(path: string): string {
    return path.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? "";
  }

  function detectCommonPrefix(projects: Project[]): string {
    const paths = projects.map((p) => p.sourcePath.trim()).filter((p) => p.length > 2);
    if (!paths.length) return "";
    let prefix = paths[0];
    for (const p of paths.slice(1)) {
      while (prefix.length && !p.toLowerCase().startsWith(prefix.toLowerCase())) {
        const lastSlash = Math.max(prefix.lastIndexOf("\\"), prefix.lastIndexOf("/"));
        if (lastSlash < 0) {
          prefix = "";
          break;
        }
        prefix = prefix.slice(0, lastSlash);
      }
    }
    if (prefix && !prefix.endsWith("\\") && !prefix.endsWith("/")) {
      prefix += "\\";
    }
    return prefix;
  }

  function matchScore(project: Project, candidate: CandidateFolder): number {
    const cName = candidate.name.toLowerCase();
    const cNorm = normalize(candidate.name);
    const pNorm = normalize(project.name);
    const appNorm = normalize(project.appName);
    const oldFolder = getFolderStem(project.sourcePath).toLowerCase();
    const oldFolderNorm = normalize(oldFolder);

    // 1. Exact folder name
    if (oldFolder && cName === oldFolder) return 100;

    // 2. Git remote URL matches
    if (candidate.gitRemote) {
      const gitStem = candidate.gitRemote.replace(/\.git$/i, "").split(/[\\/]/).pop()?.toLowerCase() ?? "";
      const gitNorm = normalize(gitStem);
      if (gitNorm === pNorm || gitNorm === appNorm || gitNorm === oldFolderNorm) return 98;
      if (gitStem === "myle" && pNorm.includes("makeyourlifeeasier")) return 98;
    }

    // 3. Package name matches
    if (candidate.packageName) {
      const pkgNorm = normalize(candidate.packageName);
      if (pkgNorm === pNorm || pkgNorm === appNorm || pkgNorm === oldFolderNorm) return 96;
      if (pkgNorm.includes("makeyourlifeeasier") && pNorm.includes("makeyourlifeeasier")) return 96;
    }

    // 4. Normalized name matches
    if (cNorm === pNorm || cNorm === appNorm || cNorm === oldFolderNorm) return 92;
    if (cNorm === "myle" && pNorm.includes("makeyourlifeeasier")) return 95;

    // 5. Contains substring
    if (pNorm.length > 3 && cNorm.includes(pNorm)) return 75;
    if (cNorm.length > 3 && pNorm.includes(cNorm)) return 75;

    return 0;
  }

  function updateCandidateMatches() {
    const list = pb.projects;
    const newRows: ProjectRowState[] = [];

    for (const project of list) {
      const isMissing = pb.health(project) === "missing";
      if (filterMissingOnly && !isMissing) continue;

      const scored = allCandidates
        .map((candidate) => ({ candidate, score: matchScore(project, candidate) }))
        .filter((item) => item.score > 0)
        .sort((a, b) => b.score - a.score);

      const matchedCandidates = scored.map((s) => s.candidate);
      const best = matchedCandidates[0];

      // Keep previous manual path if user typed/browsed one
      const prev = rows.find((r) => r.project.id === project.id);
      const newPath = prev?.isManual ? prev.newPath : best ? best.path : "";
      const selected = prev?.isManual ? prev.selected : !!best;

      newRows.push({
        project,
        selected,
        newPath,
        candidates: matchedCandidates,
        isManual: prev?.isManual ?? false,
      });
    }

    rows = newRows;
  }

  async function scanRoot(root: string) {
    selectedRoot = root;
    scanning = true;
    scanError = null;
    try {
      allCandidates = await api.scanCandidates(root, 3);
      updateCandidateMatches();
    } catch (err) {
      scanError = errorMessage(err);
      allCandidates = [];
    } finally {
      scanning = false;
    }
  }

  function applyPrefix() {
    const from = prefixFrom.trim().toLowerCase();
    const to = prefixTo.trim();
    if (!from || !to) return;

    for (const row of rows) {
      const old = row.project.sourcePath;
      if (old.toLowerCase().startsWith(from)) {
        const rest = old.slice(from.length).replace(/^[\\/]+/, "");
        setPath(row, to.replace(/[\\/]+$/, "") + "\\" + rest);
      }
    }
  }

  async function pickCustomRoot() {
    const folder = await pb.pickFolder("Choose drive or folder to scan for projects");
    if (folder) {
      void scanRoot(folder);
    }
  }

  async function pickProjectFolder(row: ProjectRowState) {
    const folder = await pb.pickFolder(`Choose folder for ${row.project.name}`);
    if (folder) setPath(row, folder);
  }

  function toggleAll(checked: boolean) {
    for (const row of rows) {
      if (row.newPath.trim()) {
        row.selected = checked;
      }
    }
  }

  const selectedCount = $derived(rows.filter((r) => r.selected && r.newPath.trim()).length);

  async function applyReplacements() {
    const replacements: ProjectRelocation[] = rows
      .filter((r) => r.selected && r.newPath.trim())
      .map((r) => ({
        projectId: r.project.id,
        newSourcePath: r.newPath.trim(),
      }));

    if (!replacements.length) return;
    await pb.relocateProjects(replacements);
  }

  const withPath = $derived(rows.filter((row) => row.newPath.trim()).length);

  /** What was found for a project, and what was chosen by hand. */
  function choices(row: ProjectRowState) {
    const found = row.candidates.map((folder) => ({ value: folder.path, label: folder.path }));
    if (row.newPath && !found.some((folder) => folder.value === row.newPath)) found.unshift({ value: row.newPath, label: row.newPath });
    return found;
  }

  function setPath(row: ProjectRowState, path: string) {
    row.newPath = path;
    row.selected = !!path.trim();
    row.isManual = true;
  }

  onMount(() => {
    const missing = pb.projects.filter((p) => pb.health(p) === "missing");
    prefixFrom = detectCommonPrefix(missing);

    void api
      .getDrives()
      .then((foundDrives) => {
        drives = foundDrives;
        const targetDrive = foundDrives.find((d) => d.root.toUpperCase() === "A:\\") ?? foundDrives[0];
        const initialRoot = targetDrive ? targetDrive.root : "A:\\";
        selectedRoot = initialRoot;
        prefixTo = initialRoot;
        void scanRoot(initialRoot);
      })
      .catch(() => {});
  });
</script>

<Dialog title="Find projects that moved" icon={FolderSearch} width={860} busy={pb.busy === "relocate"} onclose={() => pb.closeRelocateModal()}>
  <p>After a format, or when a drive got another letter: MYLE looks for the folders and points their backups to them.</p>

  <div class="drives" role="group" aria-label="Where to look">
    {#each drives as drive (drive.letter)}
      <button class="chip" class:active={selectedRoot.toLowerCase() === drive.root.toLowerCase()} disabled={scanning || !!pb.busy} title="{drive.root}, {formatBytes(drive.free)} free" onclick={() => scanRoot(drive.root)}>{drive.label ? `${drive.label} (${drive.letter})` : drive.root}</button>
    {/each}
    <button class="btn small" disabled={scanning || !!pb.busy} onclick={pickCustomRoot}><FolderOpen size={13} /> Another folder</button>
    <span class="found" role="status">
      {#if scanning}<LoaderCircle size={13} class="spin" /> Looking in {selectedRoot}{:else if !scanError && drives.length}{allCandidates.length} project {allCandidates.length === 1 ? "folder" : "folders"} in {selectedRoot}{/if}
    </span>
    <button class="icon-btn" title="Look again" aria-label="Look again" disabled={scanning || !!pb.busy} onclick={() => scanRoot(selectedRoot)}><RefreshCw size={14} class={scanning ? "spin" : ""} /></button>
  </div>
  {#if scanError}<Banner tone="bad">{scanError}</Banner>{/if}

  <Disclosure title="Or change how every path begins">
    <div class="prefix">
      <input class="input mono" bind:value={prefixFrom} placeholder="H:\Projects\" aria-label="How the paths begin now" />
      <ArrowRight size={15} />
      <input class="input mono" bind:value={prefixTo} placeholder="A:\" aria-label="How they should begin" />
      <button class="btn" disabled={!prefixFrom.trim() || !prefixTo.trim() || !!pb.busy} onclick={applyPrefix}>Change</button>
    </div>
  </Disclosure>

  <div class="head">
    <label><input type="checkbox" class="check" checked={withPath > 0 && selectedCount === withPath} indeterminate={selectedCount > 0 && selectedCount < withPath} disabled={!withPath} aria-label="Pick every project with a folder" onchange={(event) => toggleAll(event.currentTarget.checked)} /> {rows.length} {rows.length === 1 ? "project" : "projects"}</label>
    <label><input type="checkbox" class="check" bind:checked={filterMissingOnly} onchange={updateCandidateMatches} /> Only those whose folder is missing</label>
  </div>

  {#if rows.length === 0}
    <EmptyState icon={FolderCheck} title="No project is missing">Every project's folder is where it should be.</EmptyState>
  {:else}
    <ul>
      {#each rows as row (row.project.id)}
        <li>
          <input type="checkbox" class="check" aria-label="Move {row.project.name}" bind:checked={row.selected} disabled={!row.newPath.trim()} />
          <span class="project">
            <strong title={row.project.name}>{row.project.name}</strong>
            <code title={row.project.sourcePath}>{row.project.sourcePath || "No folder"}</code>
          </span>
          <ArrowRight size={15} />
          {#if row.candidates.length > 1}
            <Select value={row.newPath} options={choices(row)} fullWidth ariaLabel="New folder of {row.project.name}" onchange={(path) => setPath(row, path)} />
          {:else}
            <input class="input mono" value={row.newPath} placeholder="Not found yet" aria-label="New folder of {row.project.name}" oninput={(event) => setPath(row, event.currentTarget.value)} />
          {/if}
          <button class="icon-btn" title="Choose its folder" aria-label="Choose the folder of {row.project.name}" onclick={() => pickProjectFolder(row)}><FolderOpen size={15} /></button>
        </li>
      {/each}
    </ul>
  {/if}

  {#snippet actions()}
    <button type="button" class="btn" disabled={pb.busy === "relocate"} onclick={() => pb.closeRelocateModal()}>Cancel</button>
    <button class="btn primary" disabled={selectedCount === 0 || pb.busy === "relocate"} onclick={applyReplacements}>
      {#if pb.busy === "relocate"}<LoaderCircle size={14} class="spin" /> Changing…{:else}Use the new {selectedCount === 1 ? "folder" : "folders"}{selectedCount ? ` (${selectedCount})` : ""}{/if}
    </button>
  {/snippet}
</Dialog>

<style>
  .drives { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }

  .found { display: flex; align-items: center; gap: 7px; margin-left: auto; color: var(--text-3); font-size: var(--fs-sm); }

  .prefix { display: flex; align-items: center; gap: 9px; color: var(--text-3); }

  .prefix .input { flex: 1; min-width: 0; }

  .mono,
  code { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .head { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 8px 20px; padding: 0 14px; font-size: var(--fs-md); }

  .head label { display: flex; align-items: center; gap: 11px; cursor: pointer; }

  ul { display: grid; margin: 0; padding: 0 8px 0 14px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: grid; grid-template-columns: auto minmax(0, 0.8fr) auto minmax(0, 1fr) auto; align-items: center; gap: 11px; padding: 9px 0; color: var(--text-3); }

  li + li { border-top: 1px solid var(--line); }

  .project { display: grid; min-width: 0; }

  .project > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  strong { color: var(--text-1); font-size: var(--fs-md); }
</style>
