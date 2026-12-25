<script lang="ts">
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import Plus from "@lucide/svelte/icons/plus";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { gameSavesState as gs, samePath } from "./state.svelte";

  const editing = gs.editingCustomGame;
  let name = $state(editing?.name ?? "");
  let paths = $state<string[]>(editing ? [...editing.paths] : []);
  let installPath = $state(editing?.installPath ?? "");
  let autoBackup = $state(editing?.autoBackup ?? true);

  async function addSavePath() {
    const path = await gs.pickFolder("Choose a game save folder");
    if (path && !paths.some((existing) => samePath(existing, path))) paths = [...paths, path];
  }

  async function chooseInstallPath() {
    const path = await gs.pickFolder("Choose the game's install folder");
    if (path) installPath = path;
  }

  function removePath(path: string) {
    paths = paths.filter((item) => item !== path);
  }

  function submit() {
    const clean = name.trim();
    if (!clean || !paths.length || gs.locked) return;
    void gs.saveCustomGame({
      id: editing?.id ?? "",
      name: clean,
      paths,
      installPath: installPath.trim() || null,
      autoBackup,
    });
  }
</script>

<Dialog title={editing ? `Edit ${editing.name}` : "Add a game"} width={560} busy={gs.locked} onclose={() => gs.closeCustomDialog()} onsubmit={submit}>
  {#if !editing}<p>For a game that MYLE does not find by itself.</p>{/if}

  <label class="field">
    Name
    <input bind:value={name} class="input" data-autofocus disabled={gs.locked} maxlength="120" placeholder="The game's title" required />
  </label>

  <div class="field">
    Folders with its saves
    {#if paths.length}
      <ul>
        {#each paths as path (path)}
          <li>
            <code class="selectable" title={path}>{path}</code>
            <button type="button" class="icon-btn" disabled={gs.locked} title="Leave this folder out" aria-label={`Leave out ${path}`} onclick={() => removePath(path)}><Trash2 size={14} /></button>
          </li>
        {/each}
      </ul>
    {/if}
    <button type="button" class="btn add" disabled={gs.locked} onclick={addSavePath}><Plus size={14} /> {gs.settingsBusy === "folderPicker" ? "Choosing a folder…" : paths.length ? "Another folder" : "Choose a folder"}</button>
  </div>

  <div class="field">
    <span>Folder it is installed in <small>if you want MYLE to see when you play</small></span>
    <div class="row">
      <code class="well selectable" class:none={!installPath} title={installPath}>{installPath || "Not chosen"}</code>
      {#if installPath}<button type="button" class="btn" disabled={gs.locked} onclick={() => (installPath = "")}>Clear</button>{/if}
      <button type="button" class="btn" disabled={gs.locked} onclick={chooseInstallPath}><FolderSearch size={14} /> Choose</button>
    </div>
  </div>

  <label class="auto">
    <span><strong>Back it up by itself</strong><small>With the other games, on the schedule you chose.</small></span>
    <input class="switch" type="checkbox" disabled={gs.locked} bind:checked={autoBackup} />
  </label>

  {#snippet actions()}
    <button type="button" class="btn" disabled={gs.locked} onclick={() => gs.closeCustomDialog()}>Cancel</button>
    <button type="submit" class="btn primary" disabled={!name.trim() || !paths.length || gs.locked}>{gs.settingsBusy === "customGame" ? "Saving…" : editing ? "Save" : "Add"}</button>
  {/snippet}
</Dialog>

<style>
  .field { display: grid; gap: 7px; color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  small { color: var(--text-3); font-size: var(--fs-sm); font-weight: 400; }

  ul { display: grid; max-height: 156px; margin: 0; padding: 4px; overflow: auto; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: flex; align-items: center; gap: 8px; padding-left: 10px; }

  code { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 400; text-overflow: ellipsis; white-space: nowrap; }

  .add { justify-self: start; }

  .row { display: flex; align-items: center; gap: 8px; }

  .well { height: var(--field-h); padding: 0 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); line-height: var(--field-h); }

  .none { color: var(--text-3); font-family: inherit; }

  .auto { display: flex; align-items: center; justify-content: space-between; gap: 20px; cursor: pointer; }

  .auto span { display: grid; }

  .auto strong { font-size: var(--fs-md); }
</style>
