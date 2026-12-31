<script lang="ts">
  /* Discord's place: who is there and how loud, and you. Muted or deafened, all of it says so. How much of it shows depends on the room it has. */
  import type { Snippet } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import HeadphoneOff from "@lucide/svelte/icons/headphone-off";
  import Headphones from "@lucide/svelte/icons/headphones";
  import LogOut from "@lucide/svelte/icons/log-out";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import Face from "./Face.svelte";
  import Hold from "./Hold.svelte";
  import Person from "./Person.svelte";
  import { missing, standing, type Shown, type VoiceActions } from "./model";

  let { shown, actions, onopen, onleave, children }: {
    shown: Shown;
    actions: VoiceActions;
    /** The larger buttons for one friend. */
    onopen: (person: string) => void;
    /** With it, there is a button that takes you out of the channel. */
    onleave?: () => void;
    /** What stands in the place of the friends while there are none. */
    children: Snippet;
  } = $props();

  /** More than this, and the list moves up and down. */
  const IN_SIGHT = 8;
  const voice = $derived(shown.voice);
  const now = $derived(standing(shown));
  const lacks = $derived(missing(shown));
  const scrolls = $derived((voice?.people.length ?? 0) > IN_SIGHT);

  /** Who is on the list and not to be seen. */
  const away = new SvelteMap<string, boolean>();
  const elsewhere = $derived(scrolls ? voice!.people.filter((person) => person.speaking && away.get(person.id)).map((person) => person.name) : []);
  function watch(element: HTMLElement) {
    const id = element.dataset.person!;
    const seen = new IntersectionObserver(([entry]) => away.set(id, !entry!.isIntersecting), { root: element.parentElement, threshold: 0.4 });
    seen.observe(element);
    return () => {
      seen.disconnect();
      away.delete(id);
    };
  }
</script>

{#if !voice}
  <section class="glass without" aria-label="Discord">
    <div class="lacks">
      <p>{lacks.words} <small>{lacks.note}</small></p>
      {#if lacks.button}<button class="btn primary" onclick={actions.connect}>{lacks.button}</button>{/if}
    </div>
    <div class="instead">{@render children()}</div>
  </section>
{:else}
  <section class={`glass ${now.colour}`} class:faded={shown.faded} class:talking={shown.talking} class:leaves={onleave} aria-label="Voice">
    <header>
      {#if shown.rival}<strong class="rival" role="alert">The old Touch controls Discord. Close it first.</strong>{:else}
      <h2>{voice.channel ?? "No voice channel"}</h2>
      {#if voice.server}<span class="server">{voice.server}</span>{/if}
      {#if now.words}<strong role="status">{#if voice.me.deafened}<HeadphoneOff size={26} />{:else}<MicOff size={26} />{/if} {now.words}</strong>{/if}
      <span class="end">{voice.refused ? "Discord did not take that" : elsewhere.length ? `Speaking: ${elsewhere.join(", ")}` : voice.ping !== null ? `${voice.ping} ms` : ""}</span>
      {/if}
      {#if onleave && voice.channel}<Hold icon={LogOut} label={voice.leaving ? "Leaving…" : "Hold to leave"} onhold={onleave} />{/if}
    </header>
    {#if voice.people.length}
      <div class="people" class:many={scrolls} data-scrolls={scrolls || undefined}>
        {#each voice.people as person (person.id)}
          {#if scrolls}<div class="one" data-person={person.id} {@attach watch}><Person {person} {actions} {scrolls} onopen={() => onopen(person.id)} /></div>
          {:else}<Person {person} {actions} onopen={() => onopen(person.id)} />{/if}
        {/each}
      </div>
    {:else}
      <div class="instead">{#if voice.channel}<p>Nobody else is here.</p>{:else}{@render children()}{/if}</div>
    {/if}
    <div class="you" class:speaking={voice.me.speaking && !voice.refused}>
      <Face name={voice.me.name} picture={voice.me.picture} speaking={voice.me.speaking} />
      <div class="who">
        <b class="name">{voice.me.name}</b>
        <b class="channel">{voice.channel ?? "No channel"}</b>
        <span class="state">{voice.refused ? "Not changed" : voice.me.speaking ? "Speaking" : "Quiet"}</span>
        <span class="standing">{shown.talking ? "TALKING" : now.word}</span>
      </div>
      <button class="btn" class:primary={voice.me.muted} aria-pressed={voice.me.muted} disabled={voice.me.muted && voice.me.byServer} onclick={() => actions.mute(!voice.me.muted)}>
        {#if voice.me.muted}<MicOff size={32} />{:else}<Mic size={32} />{/if}<span>{!voice.me.muted ? "Mute" : voice.me.byServer ? "Muted" : "Unmute"}</span>
      </button>
      <button class="btn" class:primary={voice.me.deafened} aria-pressed={voice.me.deafened} disabled={voice.me.deafened && voice.me.byServer} onclick={() => actions.deafen(!voice.me.deafened)}>
        {#if voice.me.deafened}<HeadphoneOff size={32} />{:else}<Headphones size={32} />{/if}<span>{!voice.me.deafened ? "Deafen" : voice.me.byServer ? "Deafened" : "Undeafen"}</span>
      </button>
    </div>
  </section>
{/if}

<style>
  section { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; gap: 12px; height: 100%; padding: 14px; overflow: hidden; }

  /* Something is missing: what it is, a button that does it, and the graphs below. */
  .without { grid-template-rows: auto minmax(0, 1fr); padding: 14px 18px; }

  .lacks { display: flex; align-items: center; gap: 14px; min-height: var(--touch); }

  .lacks p { flex: 1; min-width: 0; font-size: var(--fs-lg); font-weight: 700; line-height: 1.25; }

  .lacks small { display: block; color: var(--text-2); font-size: var(--fs-sm); font-weight: 400; }

  .lacks .btn { flex: none; height: 64px; padding: 0 24px; font-size: var(--fs-lg); }

  .instead { min-height: 0; container-type: size; }

  .instead p { display: grid; place-items: center; height: 100%; color: var(--text-2); font-size: var(--fs-lg); }

  /* Discord starts again: as it was, and not to be used. */
  .faded { opacity: 0.55; pointer-events: none; }

  header { display: flex; align-items: center; gap: 10px; min-width: 0; min-height: 34px; padding: 0 6px; color: var(--text-2); font-size: var(--fs-md); white-space: nowrap; }

  h2 { overflow: hidden; color: var(--text-1); font-size: var(--fs-xl); text-overflow: ellipsis; }

  header strong { display: flex; align-items: center; gap: 10px; margin-inline: auto; font-size: var(--fs-xl); letter-spacing: 0.02em; }

  header .rival { font-size: var(--fs-lg); letter-spacing: 0; }

  .server { overflow: hidden; text-overflow: ellipsis; }

  .end { flex: none; overflow: hidden; max-width: 50%; margin-left: auto; font-variant-numeric: tabular-nums; text-overflow: ellipsis; }

  strong + .end { margin-left: 0; }

  .people { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: minmax(var(--touch), 220px); gap: 10px; min-height: 0; }

  .many { overflow-y: auto; overscroll-behavior: contain; }

  .one { display: grid; }

  .you { --face: min(96px, 100cqh - 8px); --ring: 5px; display: flex; align-items: center; gap: 14px; min-height: 0; height: 104px; padding-left: 4px; font-size: var(--fs-3xl); }

  .who { display: grid; flex: 0 0 auto; max-width: 45%; margin-right: auto; }

  .who b { overflow: hidden; font-size: var(--fs-xl); text-overflow: ellipsis; white-space: nowrap; }

  .state, .standing { color: var(--text-2); font-size: var(--fs-md); }

  .channel, .standing { display: none; }

  .speaking .state { color: var(--ok); font-weight: 700; }

  .you .btn { flex: 0 1 158px; flex-direction: column; gap: 4px; min-width: 84px; height: 100%; padding: 0; border-radius: var(--radius-md); font-size: var(--fs-lg); }

  /* You are not heard, or hear nothing: the whole panel says so. One pulse as it changes, and then it stands still. */
  .muted { --paint: var(--voice-muted); --ink: var(--voice-muted-ink); }

  .deafened { --paint: var(--voice-deafened); --ink: var(--voice-deafened-ink); }

  .muted,
  .deafened { border-color: transparent; background: var(--paint); color: var(--ink); animation: changed 400ms var(--ease-out); }

  :is(.muted, .deafened) :is(header, h2, .who, .state, .instead p) { color: var(--ink); }

  :is(.muted, .deafened) :global(.surface) { background: rgb(18 18 20 / 0.82); color: var(--text-1); }

  :is(.muted, .deafened) .instead:not(:has(p)) { padding: 10px 14px; border-radius: var(--radius-md); background: rgb(18 18 20 / 0.82); color: var(--text-1); }

  /* The buttons on it in black and white, in every state they have, whatever the theme. */
  :is(.muted, .deafened) .you { --btn-fill: rgb(18 18 20 / 0.82); --btn-fill-hover: rgb(18 18 20 / 0.72); --btn-fill-press: rgb(18 18 20 / 0.9); --btn-primary: #f6f6f7; --btn-primary-hover: #ffffff; --btn-primary-press: #d8d8dc; --btn-primary-text: #18181a; --text-1: #f3f3f4; }

  /* The server's doing, so there is nothing to press. */
  :is(.muted, .deafened) .you .btn:disabled { opacity: 1; border: 2px solid var(--ink); background: none; box-shadow: none; color: var(--ink); }

  /* And it matters: somebody waits for an answer. */
  .talking header strong { padding: 4px 18px; border-radius: 999px; background: var(--ink); color: #f6f6f7; animation: changed 400ms var(--ease-out); }

  .deafened.talking header strong { color: #b72b25; }

  @keyframes changed { 0% { filter: brightness(1.5); } }

  /* More than four, and no room for four lines of them: beside each other, only with their pictures. */
  @container (height < 460px) {
    .people:has(> :global(:nth-child(5))) { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  }

  @container (width < 640px) {
    :is(.muted, .deafened) header > span, .talking h2 { display: none; }
  }

  /* With the button that takes you out, there is less room beside the name. */
  @container (width < 1000px) {
    .leaves header > span { display: none; }

    .leaves header > :global(.btn) { margin-left: auto; padding: 0 14px; }

    .leaves:is(.muted, .deafened) h2, .leaves:is(.muted, .deafened) header :global(svg) { display: none; }

    .leaves header strong { margin-inline: 0; font-size: var(--fs-lg); }

    .leaves.talking header strong { padding: 4px 14px; }
  }

  /* Half as high: what the first line says goes beside your picture, and the friends have two lines. */
  @container (height < 340px) {
    section:not(.without) { grid-template-rows: minmax(0, 1fr) auto; gap: 10px; padding: 12px; }

    header { display: none; }

    .people { grid-auto-rows: minmax(var(--touch), 1fr); gap: 8px; }

    .you { height: 92px; }

    .channel { display: block; }

    .name, :is(.muted, .deafened) .state { display: none; }

    :is(.muted, .deafened) .standing { display: block; color: var(--ink); font-size: var(--fs-md); font-weight: 700; }
  }

  /* One cell high: only you. */
  @container (height < 180px) {
    section, section:not(.without) { grid-template-rows: minmax(0, 1fr); padding: 10px 12px; }

    .people, .instead { display: none; }

    .you { height: 100%; }
  }
</style>
