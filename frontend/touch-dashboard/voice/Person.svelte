<script lang="ts">
  /* A friend: the card as a whole is the slider for how loud they are, and their picture silences them, for you alone. */
  import MicOff from "@lucide/svelte/icons/mic-off";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Slide from "../Slide.svelte";
  import { VOLUME, initial, type Person, type VoiceActions } from "./model";

  let { person, actions }: { person: Person; actions: VoiceActions } = $props();
</script>

<div class="person" class:silenced={person.silenced}>
  <Slide label={`How loud ${person.name} is`} {...VOLUME} bind:value={() => person.volume, (percent) => actions.volume(person.id, percent)}>
    <span class="name">{person.name}</span>
    <strong>{person.silenced ? "silenced" : `${person.volume}%`}</strong>
  </Slide>
  <button class:speaking={person.speaking} aria-pressed={person.silenced} aria-label={person.silenced ? `Hear ${person.name} again` : `Silence ${person.name}, for you alone`}
    onclick={() => actions.silence(person.id, !person.silenced)}>
    <span class="face">{#if person.silenced}<VolumeX size={26} />{:else}{initial(person.name)}{/if}</span>
    {#if person.muted}<span class="off" role="img" aria-label="Their microphone is off"><MicOff size={16} /></span>{/if}
  </button>
</div>

<style>
  .person { --face: min(64px, 100cqh - 16px, 22cqw); position: relative; min-width: 0; min-height: var(--touch); container-type: size; }

  .person :global(.slide) { height: 100%; min-height: 0; padding: 0 18px 0 calc(var(--face) + 34px); font-size: var(--fs-lg); }

  button { position: absolute; inset: 0 auto 0 0; display: grid; place-items: center; width: calc(var(--face) + 28px); min-width: var(--touch); padding: 0; border: 0; background: none; color: var(--text-1); font: inherit; cursor: pointer; }

  .face { display: grid; place-items: center; width: var(--face); aspect-ratio: 1; border-radius: 50%; background: var(--btn-fill); box-shadow: var(--btn-sheen); font-size: var(--fs-xl); font-weight: 700; }

  .speaking .face { box-shadow: 0 0 0 4px var(--ok); }

  .name { overflow: hidden; margin-right: auto; text-overflow: ellipsis; white-space: nowrap; }

  /* Theirs, not yours: small, on their picture, and without a colour. */
  .off { position: absolute; top: calc(50% + var(--face) / 2 - 22px); left: calc(50% + var(--face) / 2 - 20px); display: grid; place-items: center; width: 26px; height: 26px; border-radius: 50%; background: var(--bg-0); color: var(--text-2); }

  strong { flex: none; font-size: var(--fs-xl); }

  @container (width < 270px) {
    .person :global(.slide) { padding: 0 12px 0 calc(var(--face) + 26px); }

    button { width: calc(var(--face) + 22px); }

    strong { font-size: var(--fs-lg); }
  }

  /* Four beside each other in half a view: the picture says who it is. */
  @container (width < 180px) {
    .name { display: none; }

    button { width: calc(var(--face) + 16px); }

    .person :global(.slide) { padding: 0 10px 0 0; }

    strong { margin-left: auto; font-size: var(--fs-md); }
  }

  .silenced .name { color: var(--text-3); }

  .silenced strong { color: var(--text-3); font-size: var(--fs-md); }
</style>
