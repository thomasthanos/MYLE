<script lang="ts">
  /* Debug builds only, a view of its own for the trials on the real screen: something to tap and to drag, what the touches did, typing and opening a file, and who is in the made-up channel. */
  import { tick } from "svelte";
  import { errorMessage } from "../lib/errors";
  import { dashboard, type Trial } from "./api";
  import Choice from "./Choice.svelte";
  import Slide from "./Slide.svelte";
  import type { SampleVoice } from "./voice/sample.svelte";

  let { trial, editing, onPanel, sample, onproblem }: {
    trial: Trial;
    editing: boolean;
    onPanel: boolean;
    sample: SampleVoice;
    onproblem: (text: string) => void;
  } = $props();

  let field: HTMLInputElement;
  let text = $state("");
  let file = $state("");
  let taps = $state(0);
  let volume = $state(100);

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

<section aria-label="Trial">
  <div class="controls">
    <button class="btn tap" onclick={() => taps++}><strong>{taps}</strong> {taps === 1 ? "tap" : "taps"}</button>
    <Slide label="Drag me" min={0} max={200} rest={100} bind:value={volume} />
  </div>
  <dl class="glass">
    {#each numbers as { label, value, bad } (label)}
      <div class:bad><dt>{label}</dt><dd>{value}</dd></div>
    {/each}
  </dl>
  <div class="glass row">
    <span>Made-up channel</span>
    <Choice label="Made-up channel" value={sample.voice?.people.length ?? 0} options={[{ value: 4, label: "4 friends" }, { value: 8, label: "8 friends" }, { value: 0, label: "No Discord" }]} onchoose={(people) => sample.fill(people)} />
  </div>
  <div class="glass row">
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
  section { display: grid; grid-template-rows: minmax(0, 1fr) auto auto auto; gap: var(--gap); height: 100%; }

  .controls { display: grid; grid-template-columns: 1fr 2fr; gap: var(--gap); min-height: 0; }

  .controls :global(.slide) { height: 100%; }

  .tap { flex-direction: column; gap: 0; height: 100%; font-size: var(--fs-lg); }

  .tap strong { font-size: var(--fs-3xl); line-height: 1; }

  dl { display: grid; grid-template-columns: repeat(4, 1fr); gap: var(--gap); margin: 0; padding: 12px 16px; }

  dt { overflow: hidden; color: var(--text-3); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  dd { margin: 0; font-size: var(--fs-xl); font-weight: 700; line-height: 1.2; }

  .bad dd { color: var(--danger); }

  .row { display: flex; align-items: center; gap: var(--gap); min-width: 0; padding: 12px 16px; font-size: var(--fs-md); }

  .row > :global(.choice) { flex: 1; }

  .btn { flex: none; font-size: var(--fs-md); }

  label.btn { max-width: 240px; overflow: hidden; text-overflow: ellipsis; }

  input[type="text"] { flex: 1; min-width: 0; height: var(--field-h); padding: 0 16px; border: 0; border-radius: var(--radius-sm); outline: none; background: var(--input-fill); box-shadow: var(--sunk); color: var(--text-1); font: inherit; font-size: var(--fs-md); }

  input[type="text"]:focus { box-shadow: var(--sunk), 0 0 0 2px var(--accent); }

  input[type="file"] { position: absolute; width: 1px; height: 1px; opacity: 0; }
</style>
