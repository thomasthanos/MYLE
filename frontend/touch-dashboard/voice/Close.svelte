<script lang="ts">
  /* One friend, with large buttons: for when a slider is too fine. */
  import Star from "@lucide/svelte/icons/star";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Face from "./Face.svelte";
  import { STEP, VOLUME, louder, type Person, type VoiceActions } from "./model";

  let { person, actions, onclose }: { person: Person; actions: VoiceActions; onclose: () => void } = $props();
</script>

<!-- A tap beside it closes it, as a tap on "Done" does. -->
<div class="over" data-over role="presentation" onclick={(event) => { if (event.target === event.currentTarget) onclose(); }}>
  <section class="glass" aria-label={person.name}>
    <header>
      <Face name={person.name} picture={person.picture} speaking={person.speaking} />
      <h2>{person.name}</h2>
      <strong>{person.silenced ? "silenced" : `${person.volume}%`}</strong>
    </header>
    <div class="row">
      <button class="btn" onclick={() => actions.volume(person.id, louder(person.volume, -STEP))}>−{STEP}</button>
      <button class="btn" onclick={() => actions.volume(person.id, VOLUME.rest)}>{VOLUME.rest}%</button>
      <button class="btn" onclick={() => actions.volume(person.id, louder(person.volume, STEP))}>+{STEP}</button>
    </div>
    <div class="row">
      <button class="btn" class:primary={person.silenced} aria-pressed={person.silenced} onclick={() => actions.silence(person.id, !person.silenced)}>
        {#if person.silenced}<VolumeX size={28} />{:else}<Volume2 size={28} />{/if} {person.silenced ? "Hear" : "Silence"}
      </button>
      <button class="btn" class:primary={person.favourite} aria-pressed={person.favourite} onclick={() => actions.favourite(person.id, !person.favourite)}><Star size={26} fill={person.favourite ? "currentColor" : "none"} /> First</button>
      <button class="btn" onclick={onclose}>Done</button>
    </div>
  </section>
</div>

<style>
  .over { position: absolute; inset: 0; z-index: 1; display: grid; place-items: center; border-radius: var(--radius-lg); background: rgb(8 8 10 / 0.72); }

  section { display: grid; gap: 14px; width: min(100%, 620px); padding: 18px; }

  header { --face: 72px; display: flex; align-items: center; gap: 16px; font-size: var(--fs-2xl); }

  h2 { flex: 1; min-width: 0; overflow: hidden; font-size: var(--fs-xl); text-overflow: ellipsis; white-space: nowrap; }

  strong { font-size: var(--fs-3xl); line-height: 1; white-space: nowrap; }

  .row { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }

  .btn { height: 96px; padding: 0 8px; border-radius: var(--radius-md); font-size: var(--fs-xl); }

  .row:last-child .btn { font-size: var(--fs-lg); }
</style>
