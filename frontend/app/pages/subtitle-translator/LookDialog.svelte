<script lang="ts">
  /* How the Greek lines look, seen on the video itself. */
  import Palette from "@lucide/svelte/icons/palette";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Slider from "../../../lib/components/Slider.svelte";
  import LookPicker from "./LookPicker.svelte";
  import StillPicture from "./StillPicture.svelte";
  import { COLOURS, type Look } from "./model";

  let { look, picture, loading, finished, locked, onchange, onall, onclose }: {
    look: Look; picture: string | null; loading: boolean;
    /** Episodes with Greek subtitles, which can take the look as well. */
    finished: number;
    locked: boolean;
    onchange: (look: Look) => void; onall: () => void; onclose: () => void;
  } = $props();
  /** Letters with an outline alone take no colour from here. */
  const coloured = $derived(look.kind !== "clean");
</script>

<Dialog title="Style of the subtitles" icon={Palette} width={680} {onclose}>
  <StillPicture {picture} {loading} />
  <LookPicker {look} onpick={onchange} />
  <div class="parts">
    <div class="part" class:off={!coloured}>
      <span class="label">{look.kind === "box" ? "Edge of the box" : "Colour of the rim"}</span>
      <div class="colours">
        {#each COLOURS as colour (colour)}
          <button type="button" style:background={colour} aria-label={"Colour " + colour} aria-pressed={look.colour.toLowerCase() === colour} disabled={!coloured} onclick={() => onchange({ ...look, colour })}></button>
        {/each}
        <label title="Any other colour"><input type="color" value={look.colour} disabled={!coloured} aria-label="Any other colour" onchange={(event) => onchange({ ...look, colour: event.currentTarget.value })} /></label>
      </div>
    </div>
    <Slider label="Size" min={60} max={160} step={5} value={look.size} show={(value) => `${value}%`} oninput={(size) => onchange({ ...look, size })} />
    <Slider label="Height above the bottom" min={2} max={40} step={1} value={look.height} show={(value) => `${value}%`} oninput={(height) => onchange({ ...look, height })} />
  </div>
  <label class="option">
    <span><strong>Fansubs keep their own look</strong><small>Subtitles somebody has styled already stay as they are. Signs and songs always do.</small></span>
    <input type="checkbox" class="switch" checked={look.keepOwn} onchange={(event) => onchange({ ...look, keepOwn: event.currentTarget.checked })} />
  </label>
  {#snippet actions()}
    {#if finished > 1}<button type="button" class="btn" disabled={locked} onclick={onall}>Use it for all {finished} finished episodes</button>{/if}
    <button type="button" class="btn primary" onclick={onclose}>Done</button>
  {/snippet}
</Dialog>

<style>
  .parts { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 14px 22px; }

  .part { display: grid; align-content: start; gap: 8px; }

  .off { opacity: 0.5; }

  .label { color: var(--text-2); font-size: var(--fs-sm); }

  .colours { display: flex; flex-wrap: wrap; gap: 6px; }

  .colours button,
  .colours label { width: 24px; height: 24px; overflow: hidden; border: 1px solid var(--btn-border); border-radius: 50%; }

  .colours button[aria-pressed="true"] { outline: 2px solid var(--accent); outline-offset: 2px; }

  /* Every colour at once: that is what it opens. */
  .colours label { background: conic-gradient(#e0693a, #d9a21b, #2f9e6e, #2f8fc4, #8b5cc7, #d4537e, #e0693a); }

  .colours input { width: 100%; height: 100%; opacity: 0; cursor: pointer; }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 16px; }

  .option strong,
  .option small { display: block; }

  .option strong { color: var(--text-1); font-size: var(--fs-md); }

  .option small { color: var(--text-3); font-size: var(--fs-sm); }
</style>
