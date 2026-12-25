<script lang="ts">
  import FolderSearch from "@lucide/svelte/icons/folder-search";
  import History from "@lucide/svelte/icons/history";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import X from "@lucide/svelte/icons/x";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { formatBytes, formatDate } from "../../../lib/format";
  import { gameSavesState as gs } from "./state.svelte";

  const choices = $derived(
    gs.selectedGames
      .map((game) => ({ gameId: game.id, snapshotId: gs.snapshotFor(game) }))
      .filter((item) => item.snapshotId),
  );
  const missingLocation = $derived(
    gs.selectedGames.some((game) => gs.lacksLocation(game)),
  );
  const canRestore = $derived(choices.length > 0 && choices.length === gs.selectedGames.length && !missingLocation);
  const selectedBytes = $derived(gs.selectedGames.reduce((sum, game) => sum + (game.snapshots.find((snapshot) => snapshot.id === gs.snapshotFor(game))?.bytes ?? 0), 0));

</script>

<Dialog title="Get your progress back" icon={History} width={680} busy={gs.locked} onclose={() => (gs.restoreDialogOpen = false)}>
  <p>Choose which copy to bring back. What you have now is kept first, so you can undo this for 7 days.</p>

  <div class="games">
    {#each gs.selectedGames as game (game.id)}
      {@const mapping = gs.mappingFor(game)}
      <article>
        <div class="title">
          <strong title={game.title}>{game.title}</strong>
          <span>{game.snapshots.length} {game.snapshots.length === 1 ? "copy" : "copies"}</span>
        </div>

        {#if game.snapshots.length}
          <Select
            value={gs.snapshotFor(game)}
            options={game.snapshots.map((snapshot) => ({
              value: snapshot.id,
              label: `${formatDate(snapshot.timestamp)} · ${formatBytes(snapshot.bytes)}${snapshot.label ? ` · ${snapshot.label}` : ""}${snapshot.isSafety ? " · kept before a restore" : ""}`,
            }))}
            ariaLabel={`Which copy of ${game.title}`}
            fullWidth
            disabled={gs.locked}
            onchange={(id) => gs.setSnapshot(game.id, id)}
          />
        {:else}
          <p class="problem">There is no copy to bring back.</p>
        {/if}

        {#if game.status === "needsLocation" || mapping}
          {@const lacks = gs.lacksLocation(game)}
          {@const left = lacks ? gs.unmappedLeft(game)[0] : undefined}
          {@const shown = left ? `${mapping ? "Another save folder needs a place" : "Choose a folder on this PC"}: ${left}` : (mapping?.target ?? "Choose a folder on this PC")}
          <div class="where">
            <span class="to" class:problem={lacks} title={shown}><small>Into</small> <code class="selectable">{shown}</code></span>
            {#if lacks && game.suggestedTarget}
              <button class="btn small primary" disabled={gs.locked} title={`Restore into ${game.suggestedTarget}`} onclick={() => gs.useSuggestedLocation(game)}>Use this PC's Documents</button>
            {/if}
            <button class="btn small" disabled={gs.locked} onclick={() => gs.chooseRestoreLocation(game)}><FolderSearch size={13} /> {mapping && !lacks ? "Change" : "Choose"}</button>
            {#if mapping}
              <button class="icon-btn" disabled={gs.locked} title="Forget this folder" aria-label={`Forget the folder for ${game.title}`} onclick={() => gs.removeRestoreLocation(game)}><X size={14} /></button>
            {/if}
          </div>
        {/if}
      </article>
    {/each}
  </div>

  <p class="safe"><ShieldCheck size={15} /> Close these games before you go on.</p>

  {#snippet actions()}
    <span class="summary" aria-live="polite">{choices.length} {choices.length === 1 ? "game" : "games"}, {formatBytes(selectedBytes)}{missingLocation ? ". One needs a folder" : ""}</span>
    <button type="button" class="btn" data-autofocus disabled={gs.locked} onclick={() => (gs.restoreDialogOpen = false)}>Cancel</button>
    <button type="button" class="btn primary" disabled={!canRestore || gs.locked} onclick={() => gs.restore(choices)}><RotateCcw size={15} /> Restore</button>
  {/snippet}
</Dialog>

<style>
  .games { display: grid; padding: 2px 14px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  article { display: grid; grid-template-columns: minmax(120px, 0.7fr) minmax(220px, 1.3fr); align-items: center; gap: 8px 16px; padding: 12px 0; }

  article + article { border-top: 1px solid var(--line); }

  .title { display: grid; min-width: 0; }

  .title strong { overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .title span,
  .summary,
  small { color: var(--text-3); font-size: var(--fs-sm); }

  .where { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; }

  .to { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  code { font-family: var(--font-mono); font-size: var(--fs-sm); }

  .problem { color: var(--warn); font-size: var(--fs-sm); }

  .safe { display: flex; align-items: center; gap: 9px; color: var(--text-2); font-size: var(--fs-sm); }

  .safe :global(svg) { flex: none; color: var(--ok); }

  .summary { margin-right: auto; }

  @media (max-width: 620px) {
    article { grid-template-columns: minmax(0, 1fr); }
  }
</style>
