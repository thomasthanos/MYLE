<script lang="ts">
  /* Debug builds only, for the trials on the real screen: what the touches did, and typing and opening a file. */
  import { tick } from "svelte";
  import { errorMessage } from "../lib/errors";
  import { dashboard, type Trial } from "./api";

  let { trial, editing, onPanel, onproblem }: {
    trial: Trial;
    editing: boolean;
    onPanel: boolean;
    onproblem: (text: string) => void;
  } = $props();

  let field: HTMLInputElement;
  let text = $state("");
  let file = $state("");

  const numbers = $derived([
    { label: "Touches", value: String(trial.touches), bad: false },
    { label: "Focus moved", value: String(trial.focusChanged + trial.tookFocus), bad: trial.focusChanged + trial.tookFocus > 0 },
    { label: "Cursor away or hidden", value: trial.cursorWrong === null ? "–" : `${trial.cursorWrong} ms`, bad: (trial.cursorWrong ?? 0) > 50 },
    { label: "Answer", value: trial.answered === null ? "–" : `${trial.answered} ms`, bad: (trial.answered ?? 0) > 100 },
  ]);

  async function attempt(work: () => Promise<void>) {
    try {
      await work();
      onproblem("");
    } catch (error) {
      onproblem(errorMessage(error));
    }
  }
  const type = () => attempt(async () => {
    if (!editing) await dashboard.setMode(true);
    await tick();
    field.focus();
  });
</script>

<section class="glass" aria-label="Trial">
  <dl>
    {#each numbers as { label, value, bad } (label)}
      <div class:bad><dt>{label}</dt><dd>{value}</dd></div>
    {/each}
  </dl>
  <div class="row">
    <input bind:this={field} bind:value={text} type="text" aria-label="A field to type in" placeholder="Tap to type. The game waits." readonly={onPanel && !editing} onclick={type} />
    {#if editing}
      <label class="btn">
        {file || "Open a file"}
        <input type="file" onchange={(event) => { file = event.currentTarget.files?.[0]?.name ?? ""; }} />
      </label>
      <button class="btn primary" onclick={() => attempt(() => dashboard.setMode(false))}>Done</button>
    {/if}
  </div>
</section>

<style>
  section { display: grid; gap: var(--gap); padding: 12px 16px; }

  dl { display: grid; grid-template-columns: repeat(4, 1fr); gap: var(--gap); margin: 0; }

  dt { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  dd { margin: 0; font-size: var(--fs-xl); font-variant-numeric: tabular-nums; font-weight: 700; line-height: 1.2; }

  .bad dd { color: var(--danger); }

  .row { display: flex; gap: var(--gap); min-width: 0; }

  .btn { flex: none; font-size: var(--fs-md); }

  label.btn { max-width: 240px; overflow: hidden; text-overflow: ellipsis; }

  input[type="text"] { flex: 1; min-width: 0; height: var(--field-h); padding: 0 16px; border: 0; border-radius: var(--radius-sm); outline: none; background: var(--input-fill); box-shadow: var(--sunk); color: var(--text-1); font: inherit; font-size: var(--fs-md); }

  input[type="text"]:focus { box-shadow: var(--sunk), 0 0 0 2px var(--accent); }

  input[type="file"] { position: absolute; width: 1px; height: 1px; opacity: 0; }
</style>
