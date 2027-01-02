<script lang="ts">
  /* What plays on this PC: its picture, its name, and three buttons. The larger its place, the larger the picture. */
  import Music from "@lucide/svelte/icons/music-2";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import type { Playing, Press } from "./player.svelte";

  let { playing, picture, onpress }: {
    /** `null`: nothing. `undefined`: nothing is known yet. */
    playing: Playing | null | undefined;
    picture: string | null;
    onpress: (what: Press) => void;
  } = $props();

  /** One that cannot be drawn. */
  let broken = $state.raw<string | null>(null);
</script>

<section class="glass" class:nothing={!playing} aria-label="What plays">
  {#if playing}
    <span class="cover" class:rests={!playing.plays}>{#if picture && picture !== broken}<img src={picture} alt="" draggable="false" onerror={() => { broken = picture; }} />{:else}<Music />{/if}</span>
    <p><b>{playing.title}</b> <span class="by">{playing.by}</span> <small>{playing.from}</small></p>
    <div class="buttons">
      <button class="btn" aria-label="The one before" disabled={!playing.can.previous} onclick={() => onpress("previous")}><SkipBack size={26} fill="currentColor" /></button>
      <button class="btn" aria-label={playing.plays ? "Pause" : "Play"} disabled={!playing.can.play} onclick={() => onpress(playing.plays ? "pause" : "play")}>{#if playing.plays}<Pause size={28} fill="currentColor" />{:else}<Play size={28} fill="currentColor" />{/if}</button>
      <button class="btn" aria-label="The next one" disabled={!playing.can.next} onclick={() => onpress("next")}><SkipForward size={26} fill="currentColor" /></button>
    </div>
  {:else if playing === null}
    <Music size={26} /> <span>Nothing plays</span>
  {/if}
</section>

<style>
  section {
    --cover: calc(100cqb - var(--touch) - 20px);
    display: grid;
    grid-template: "cover words" minmax(0, 1fr) "buttons buttons" auto / auto minmax(0, 1fr);
    gap: 4px 10px;
    height: 100%;
    padding: 8px 10px;
    overflow: hidden;
    border-radius: var(--radius-md);
  }

  .nothing { display: flex; align-items: center; justify-content: center; color: var(--text-2); font-size: var(--fs-md); }

  .cover { display: grid; grid-area: cover; place-items: center; align-self: center; width: var(--cover); height: var(--cover); overflow: hidden; border-radius: 8px; background: var(--well); color: var(--text-3); transition: opacity var(--dur-fast); }

  .cover :global(svg) { width: 50%; height: 50%; }

  .rests { opacity: 0.55; }

  /* A film is wider than it is high, and a record is not. */
  img { width: 100%; height: 100%; object-fit: cover; }

  p { display: grid; grid-area: words; align-content: center; min-width: 0; line-height: 1.2; }

  b, .by, small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  b { font-size: clamp(16px, 15cqb, var(--fs-md)); }

  .by { color: var(--text-2); font-size: clamp(16px, 13.5cqb, var(--fs-sm)); }

  small { display: none; color: var(--text-3); font-size: var(--fs-sm); }

  .buttons { display: grid; grid-area: buttons; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }

  .btn { min-width: 0; padding: 0; }

  /* Hardly higher than its buttons: who sings it has no room. */
  @container (height < 113px) {
    .by { display: none; }
  }

  @container (width >= 360px) {
    section { --cover: calc(100cqb - 16px); grid-template: "cover words" minmax(0, 1fr) "cover buttons" auto / auto minmax(0, 1fr); gap: 4px 14px; }
  }

  /* One below the other, as on a phone. */
  @container (height >= 180px) {
    section { --cover: min(100cqi - 24px, 100cqb - var(--touch) - 1.2 * (var(--fs-md) + var(--fs-sm)) - 42px); grid-template: "cover" minmax(0, 1fr) "words" auto "buttons" auto / minmax(0, 1fr); gap: 8px; padding: 12px; }

    .cover { justify-self: center; }

    p { text-align: center; }

    b { font-size: var(--fs-md); }

    .by { font-size: var(--fs-sm); }
  }

  @container (height >= 360px) {
    section { --cover: min(100cqi - 32px, 100cqb - 1.2 * (var(--touch) + var(--fs-xl) + var(--fs-lg)) - 60px); gap: 14px; padding: 16px; }

    b { font-size: var(--fs-xl); }

    .by { font-size: var(--fs-lg); }

    .btn { height: calc(1.2 * var(--touch)); }
  }

  /* Wider than it is high: the picture is beside it, and leaves the three buttons their room. */
  @container (width >= 360px) and (height >= 180px) and (aspect-ratio >= 1.4) {
    section { --cover: min(100cqb - 28px, 44cqi, 100cqi - 3 * var(--touch) - 66px); grid-template: "cover words" auto "cover buttons" auto / auto minmax(0, 1fr); align-content: center; gap: 14px 18px; padding: 14px; }

    p { gap: 6px; text-align: start; }

    b { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; font-size: clamp(var(--fs-lg), 6cqi, var(--fs-2xl)); white-space: normal; overflow-wrap: anywhere; }

    .by { font-size: var(--fs-lg); }

    small { display: block; }

    .btn { height: calc(1.2 * var(--touch)); }
  }
</style>
