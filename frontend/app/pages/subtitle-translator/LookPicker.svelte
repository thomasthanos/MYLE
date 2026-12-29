<script lang="ts">
  /* The four looks of the Greek lines, each with letters that wear it. */
  import { LOOKS, type Look } from "./model";

  let { look, disabled = false, onpick }: { look: Look; disabled?: boolean; onpick: (look: Look) => void } = $props();
</script>

<div class="looks" role="radiogroup" aria-label="Style of the subtitles">
  {#each LOOKS as item (item.kind)}
    <button type="button" role="radio" aria-checked={look.kind === item.kind} title={item.about} {disabled} onclick={() => onpick({ ...look, kind: item.kind, colour: look.kind === item.kind ? look.colour : item.colour })}>
      <span class="sample {item.kind}" lang="el" aria-hidden="true" style:--rim={look.kind === item.kind ? look.colour : item.colour}><span>Αα</span></span>
      {item.name}
    </button>
  {/each}
</div>

<style>
  .looks { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 6px; }

  button { display: grid; justify-items: center; gap: 5px; min-width: 0; padding: 7px 4px 8px; border: 1px solid transparent; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  button:hover:not(:disabled) { color: var(--text-1); }

  button[aria-checked="true"] { border-color: var(--accent); color: var(--text-1); }

  button:disabled { opacity: 0.55; }

  /* On something like a picture, so that dark outlines can be seen too. */
  .sample { display: grid; place-items: center; width: 100%; max-width: 104px; height: 36px; border-radius: 7px; background: linear-gradient(160deg, #6f86a8, #a78fa0); }

  .sample span { color: #fff; font: 800 20px/1 "Arial Rounded MT Bold", "Segoe UI", sans-serif; paint-order: stroke fill; }

  .anime span { filter: drop-shadow(1.5px 0 0 var(--rim)) drop-shadow(-1.5px 0 0 var(--rim)) drop-shadow(0 1.5px 0 var(--rim)) drop-shadow(0 -1.5px 0 var(--rim)); -webkit-text-stroke: 3px #161233; }

  .box span { padding: 5px 11px; border: 1px solid var(--rim); border-radius: 8px; background: rgb(13 12 28 / 0.8); font-size: 14px; font-weight: 700; }

  .manga span { color: #141414; font-weight: 900; -webkit-text-stroke: 5px #fff; }

  .clean span { font-family: "Segoe UI", sans-serif; font-weight: 600; -webkit-text-stroke: 2.5px #101010; }
</style>
