<script lang="ts">
  /* A friend: the card as a whole is the slider for how loud they are. Their picture silences them, for you alone, and a tap on the rest opens larger buttons. */
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Star from "@lucide/svelte/icons/star";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Slide from "../Slide.svelte";
  import Face from "./Face.svelte";
  import { VOLUME, type Person, type VoiceActions } from "./model";

  let { person, actions, scrolls = false, onopen }: { person: Person; actions: VoiceActions; /** One of so many that the list moves up and down. */ scrolls?: boolean; onopen: () => void } = $props();

  let picture: HTMLButtonElement;
  const silence = () => actions.silence(person.id, !person.silenced);
  /** A finger may drag from the picture as well, so it is the card that is touched, also there. */
  const tapped = (x: number) => (x < picture.getBoundingClientRect().right ? silence() : onopen());
</script>

<div class="person" class:silenced={person.silenced}>
  <Slide label={`How loud ${person.name} is`} {...VOLUME} {scrolls} ontap={tapped} bind:value={() => person.volume, (percent) => actions.volume(person.id, percent)}>
    <span class="name">{person.name}{#if person.favourite}<Star size={16} fill="currentColor" />{/if}</span>
    <strong>{person.failed ? "not changed" : person.silenced ? "silenced" : `${person.volume}%`}</strong>
  </Slide>
  <button bind:this={picture} aria-pressed={person.silenced} aria-label={person.silenced ? `Hear ${person.name} again` : `Silence ${person.name}, for you alone`} onclick={silence}>
    {#if person.silenced}<span class="gone"><VolumeX /></span>{:else}<Face name={person.name} picture={person.picture} speaking={person.speaking} />{/if}
    {#if person.muted || person.deafened}<span class="off" role="img" aria-label="Their microphone is off"><MicOff /></span>{/if}
  </button>
</div>

<style>
  .person { --face: min(64px, 100cqh - 16px, 22cqw); position: relative; min-width: 0; min-height: var(--touch); container-type: size; }

  .person :global(.slide) { height: 100%; min-height: 0; padding: 0 18px 0 calc(var(--face) + 34px); font-size: var(--fs-lg); }

  button { position: absolute; inset: 0 auto 0 0; display: grid; place-items: center; width: calc(var(--face) + 28px); min-width: var(--touch); padding: 0; border: 0; background: none; color: var(--text-1); font: inherit; pointer-events: none; }

  .gone { display: grid; place-items: center; width: var(--face); aspect-ratio: 1; border-radius: 50%; background: var(--btn-fill); box-shadow: var(--btn-sheen); }

  .name { overflow: hidden; margin-right: auto; text-overflow: ellipsis; white-space: nowrap; }

  .name :global(svg) { margin-left: 6px; vertical-align: -1px; }

  /* Theirs, not yours: small, on their picture, and without a colour. */
  .off { --badge: max(18px, calc(var(--face) * 0.4)); position: absolute; top: calc(50% + var(--face) / 2 - var(--badge) * 0.8); left: calc(50% + var(--face) / 2 - var(--badge) * 0.75); display: grid; place-items: center; width: var(--badge); height: var(--badge); border-radius: 50%; background: var(--bg-0); color: var(--text-2); }

  .gone :global(svg) { width: 45%; height: 45%; }

  .off :global(svg) { width: 62%; height: 62%; }

  strong { flex: none; font-size: var(--fs-xl); }

  .silenced .name { color: var(--text-3); }

  .silenced strong { color: var(--text-3); font-size: var(--fs-md); }

  @container (width < 330px) {
    .person :global(.slide) { padding: 0 12px 0 calc(var(--face) + 26px); }

    button { width: calc(var(--face) + 22px); }

    strong { font-size: var(--fs-lg); }

    .silenced strong { display: none; }
  }

  /* A name is worth more than its size. */
  @container (width < 250px) {
    button, .person :global(.slide) { --face: min(64px, 100cqh - 16px, 19cqw); }

    .person :global(.slide) { font-size: var(--fs-md); }
  }

  /* Four beside each other in half a view: the picture says who it is. */
  @container (width < 180px) {
    button, .person :global(.slide) { --face: min(40px, 100cqh - 16px, 34cqw); }

    .name { display: none; }

    button { width: calc(var(--face) + 16px); }

    .person :global(.slide) { padding: 0 10px 0 0; }

    strong { margin-left: auto; font-size: var(--fs-md); }
  }
</style>
