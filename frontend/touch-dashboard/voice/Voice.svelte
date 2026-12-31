<script lang="ts">
  /* Discord's place: who is there and how loud, and you. Muted or deafened, all of it says so. How much of it shows depends on the room it has. */
  import HeadphoneOff from "@lucide/svelte/icons/headphone-off";
  import Headphones from "@lucide/svelte/icons/headphones";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Person from "./Person.svelte";
  import { initial, standing, type Voice, type VoiceActions } from "./model";

  let { voice, actions }: { voice: Voice; actions: VoiceActions } = $props();

  const me = $derived(voice.me);
  const now = $derived(standing(me));
</script>

<section class={`glass ${now.colour}`} aria-label="Voice">
  <header>
    <h2>{voice.channel}</h2>
    <span>{voice.server}</span>
    {#if voice.sample}<span class="sample">Example</span>{/if}
    {#if now.words}<strong role="status">{#if me.deafened}<HeadphoneOff size={26} />{:else}<MicOff size={26} />{/if} {now.words}</strong>{/if}
    {#if voice.ping !== null}<span class="ping">{voice.ping} ms</span>{/if}
  </header>
  <div class="people">
    {#each voice.people as person (person.id)}<Person {person} {actions} />{/each}
  </div>
  <div class="you" class:speaking={me.speaking}>
    <span class="face" aria-hidden="true">{initial(me.name)}</span>
    <div class="who">
      <b class="name">{me.name}</b>
      <b class="channel">{voice.channel}</b>
      <span class="state">{me.speaking ? "Speaking" : "Quiet"}</span>
      <span class="standing">{now.words}</span>
    </div>
    <button class="btn" class:primary={me.muted} aria-pressed={me.muted} disabled={me.muted && me.byServer} onclick={() => actions.mute(!me.muted)}>
      {#if me.muted}<MicOff size={32} />{:else}<Mic size={32} />{/if}<span>{me.muted ? "Unmute" : "Mute"}</span>
    </button>
    <button class="btn" class:primary={me.deafened} aria-pressed={me.deafened} disabled={me.deafened && me.byServer} onclick={() => actions.deafen(!me.deafened)}>
      {#if me.deafened}<HeadphoneOff size={32} />{:else}<Headphones size={32} />{/if}<span>{me.deafened ? "Undeafen" : "Deafen"}</span>
    </button>
  </div>
</section>

<style>
  section { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; gap: 12px; height: 100%; padding: 14px; overflow: hidden; }

  header { display: flex; align-items: center; gap: 10px; min-width: 0; min-height: 34px; padding: 0 6px; color: var(--text-2); font-size: var(--fs-md); white-space: nowrap; }

  h2 { overflow: hidden; color: var(--text-1); font-size: var(--fs-xl); text-overflow: ellipsis; }

  header strong { display: flex; align-items: center; gap: 10px; margin-inline: auto; font-size: var(--fs-xl); letter-spacing: 0.02em; }

  .sample { padding: 0 10px; border: 1px solid currentColor; border-radius: 999px; font-size: var(--fs-xs); }

  .ping { margin-left: auto; font-variant-numeric: tabular-nums; }

  strong + .ping { margin-left: 0; }

  .people { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: minmax(var(--touch), 220px); gap: 10px; min-height: 0; }

  .you { display: flex; align-items: center; gap: 14px; min-height: 0; height: 104px; }

  .face { display: grid; flex: none; place-items: center; height: 100%; aspect-ratio: 1; margin: 4px; border-radius: 50%; background: var(--btn-fill); box-shadow: var(--btn-sheen); font-size: var(--fs-3xl); font-weight: 700; max-height: 96px; }

  .speaking .face { box-shadow: 0 0 0 5px var(--ok); }

  .who { display: grid; flex: 0 0 auto; max-width: 45%; margin-right: auto; }

  .who b { overflow: hidden; font-size: var(--fs-xl); text-overflow: ellipsis; white-space: nowrap; }

  .state, .standing { color: var(--text-2); font-size: var(--fs-md); }

  .channel, .standing { display: none; }

  .speaking .state { color: var(--ok); font-weight: 700; }

  .btn { flex: 0 1 158px; flex-direction: column; gap: 4px; min-width: 84px; height: 100%; padding: 0; border-radius: var(--radius-md); font-size: var(--fs-lg); }

  /* You are not heard, or hear nothing: the whole panel says so. One pulse as it changes, and then it stands still. */
  .muted { --paint: var(--voice-muted); --ink: var(--voice-muted-ink); }

  .deafened { --paint: var(--voice-deafened); --ink: var(--voice-deafened-ink); }

  .muted,
  .deafened { border-color: transparent; background: var(--paint); color: var(--ink); animation: changed 400ms var(--ease-out); }

  :is(.muted, .deafened) :is(header, h2, .who, .state) { color: var(--ink); }

  :is(.muted, .deafened) :global(.surface) { background: rgb(18 18 20 / 0.82); color: var(--text-1); }

  /* The buttons on it in black and white, in every state they have, whatever the theme. */
  :is(.muted, .deafened) .you { --btn-fill: rgb(18 18 20 / 0.82); --btn-fill-hover: rgb(18 18 20 / 0.72); --btn-fill-press: rgb(18 18 20 / 0.9); --btn-primary: #f6f6f7; --btn-primary-hover: #ffffff; --btn-primary-press: #d8d8dc; --btn-primary-text: #18181a; }

  :is(.muted, .deafened) :is(.face, .btn:not(.primary)) { color: #f3f3f4; }

  @keyframes changed { 0% { filter: brightness(1.5); } }

  /* More than four, and no room for four lines of them: beside each other, only with their pictures. */
  @container (height < 460px) {
    .people:has(> :global(:nth-child(5))) { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  }

  @container (width < 640px) {
    :is(.muted, .deafened) header > span { display: none; }
  }

  /* Half as high: what the first line says goes beside your picture, and the friends have two lines. */
  @container (height < 340px) {
    section { grid-template-rows: minmax(0, 1fr) auto; gap: 10px; padding: 12px; }

    header { display: none; }

    .people { grid-auto-rows: minmax(var(--touch), 1fr); gap: 8px; }

    .you { height: 92px; }

    .channel { display: block; }

    .name, :is(.muted, .deafened) .state { display: none; }

    :is(.muted, .deafened) .standing { display: block; color: var(--ink); font-size: var(--fs-md); font-weight: 700; }
  }

  /* One cell high: only you. */
  @container (height < 180px) {
    section { grid-template-rows: minmax(0, 1fr); padding: 10px 12px; }

    .people { display: none; }

    .you { height: 100%; }
  }
</style>
