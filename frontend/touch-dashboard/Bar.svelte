<script lang="ts">
  /* The bar below every view: where to go, what is worth knowing, the time, and the way out. */
  import type { Component } from "svelte";
  import Mail from "@lucide/svelte/icons/mail";
  import Minus from "@lucide/svelte/icons/minus";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import Undo from "@lucide/svelte/icons/undo-2";
  import X from "@lucide/svelte/icons/x";
  import type { Level } from "./alarm";
  import type { Message, Standing } from "./voice/model";

  let { views, view, onturn, settings, onsettings, problem, onretry, note, onundo, standing, message, onmessage, time, onputaway, onclose }: {
    /** `level`: how far a card on that page is past its limits. */
    views: { key: string; name: string; icon: Component<{ size?: number }> | number; level?: Level }[];
    /** By its key. */
    view: string;
    onturn: (key: string) => void;
    /** They are in sight. */
    settings: boolean;
    onsettings: () => void;
    problem: string;
    /** There is a way to try it again. */
    onretry?: () => void;
    note: string;
    /** Something was just changed. */
    onundo?: () => void;
    /** Yours on Discord, on the views that do not show it themselves. */
    standing?: Standing;
    /** It has just come. */
    message?: Message | null;
    onmessage: () => void;
    time: string;
    onputaway: () => void;
    onclose: () => void;
  } = $props();
</script>

<footer class={standing?.colour}>
  <nav class:many={views.length > 4}>
    {#each views as { key, name, icon: Icon, level } (key)}
      <button class="btn" class:primary={view === key} aria-pressed={view === key} aria-label={name} data-level={view !== key && level ? level : undefined} onclick={() => onturn(key)}>{#if typeof Icon === "number"}<b>{Icon}</b>{:else}<Icon size={22} />{/if} <span>{name}</span></button>
    {/each}
  </nav>
  {#if problem}
    <p class="problem" role="alert">{problem}</p>
    {#if onretry}<button class="btn" onclick={onretry}>Try again</button>{/if}
  {:else if message}
    {#if standing?.colour}<p class="beside">{standing.word}</p>{/if}
    <button class="btn message" onclick={onmessage}><Mail size={22} /> <span><b>{message.title}</b>{message.words ? `: ${message.words}` : ""}</span></button>
  {:else}
    <p>{#if standing?.colour}<span class="wide">{standing.words}</span><span class="narrow">{standing.word}</span>{:else}{note}{/if}</p>
  {/if}
  {#if onundo}<button class="btn" onclick={onundo}><Undo size={22} /> Undo</button>{/if}
  <time>{time}</time>
  <button class="btn square" class:primary={settings} aria-pressed={settings} aria-label="Settings" onclick={onsettings}><SettingsIcon size={26} /></button>
  <button class="btn square" aria-label="Put the dashboard away" onclick={onputaway}><Minus size={26} /></button>
  <button class="btn square" aria-label="Close the dashboard" onclick={onclose}><X size={26} /></button>
</footer>

<style>
  footer { display: flex; align-items: center; gap: var(--gap); min-width: 0; height: var(--touch); }

  /* Where even the pictures of all pages are too many, they move under the finger. */
  nav { display: flex; flex: 0 1 auto; gap: 8px; min-width: 0; overflow-x: auto; scrollbar-width: none; }

  .btn { flex: none; font-size: var(--fs-md); }

  /* Only the one in view says its name where there are more than fit. */
  .many .btn:not(.primary) { width: 64px; padding: 0; }

  .many .btn:not(.primary) span { display: none; }

  .many .btn span { max-width: 9em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  nav b { min-width: 0.9em; font-size: var(--fs-lg); line-height: 1; text-align: center; }

  [data-level="1"] { color: var(--warn); box-shadow: inset 0 0 0 3px var(--warn); }

  [data-level="2"] { color: var(--danger); box-shadow: inset 0 0 0 3px var(--danger); }

  .square { width: 64px; padding: 0; }

  p { flex: 1; min-width: 0; overflow: hidden; font-size: var(--fs-md); text-overflow: ellipsis; white-space: nowrap; }

  .problem { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; color: var(--danger); font-weight: 700; line-height: 1.25; white-space: normal; }

  .message { flex: 1; justify-content: flex-start; min-width: 0; font-weight: 400; animation: comes 300ms var(--ease-out); }

  .message span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .beside { flex: none; }

  @keyframes comes { 0% { opacity: 0; transform: translateY(12px); } }

  time { flex: none; font-size: var(--fs-lg); font-variant-numeric: tabular-nums; font-weight: 700; }

  /* Muted or deafened, on any view: the words stand in the colour that the whole panel has at home. */
  :is(.muted, .deafened) p { align-self: stretch; padding: 0 16px; border-radius: var(--btn-radius); font-weight: 700; line-height: var(--touch); }

  .muted p { background: var(--voice-muted); color: var(--voice-muted-ink); }

  .deafened p { background: var(--voice-deafened); color: var(--voice-deafened-ink); }

  .narrow { display: none; }

  @media (width < 900px) {
    .problem { -webkit-line-clamp: 3; line-clamp: 3; font-size: var(--fs-xs); line-height: 1.08; }

    nav:not(.many) .btn :global(:is(svg, b)), footer > .btn:not(.square, .message) :global(svg), .wide { display: none; }

    .narrow { display: inline; }
  }

  @media (width < 700px) {
    time, nav .btn span, .beside { display: none; }

    nav .btn { width: var(--touch); padding: 0; }

    nav:not(.many) .btn :global(:is(svg, b)) { display: inline; }

    :is(.muted, .deafened) p { padding: 0 8px; text-align: center; }

    footer { gap: 8px; }

    .square { width: var(--touch); }
  }
</style>
