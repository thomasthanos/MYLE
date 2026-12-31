<script lang="ts">
  /* All of Discord's voice in one view: where you can go, who is with you, and who writes to you. Where there is no room for three beside each other, the channels and the messages share a place. */
  import { innerHeight, innerWidth } from "svelte/reactivity/window";
  import Choice from "../Choice.svelte";
  import type { Shows } from "../options";
  import type { Channels } from "./channels.svelte";
  import Inbox from "./Inbox.svelte";
  import type { Messages } from "./messages.svelte";
  import type { Shown, VoiceActions } from "./model";
  import Places from "./Places.svelte";
  import Voice from "./Voice.svelte";

  let { shown, actions, channels, messages, shows, onshow, onopen }: {
    shown: Shown;
    actions: VoiceActions;
    channels: Channels;
    messages: Messages;
    shows: Shows;
    onshow: (shows: Shows) => void;
    onopen: (person: string) => void;
  } = $props();

  const NARROW = 960;
  const upright = $derived((innerHeight.current ?? 0) > (innerWidth.current ?? 0));
  const shares = $derived(!upright && (innerWidth.current ?? 0) < NARROW);
  let side = $state<"channels" | "messages">("channels");
</script>

{#if !shown.voice}
  <div class="alone"><Voice {shown} {actions} {onopen}>{""}</Voice></div>
{:else}
<div class="view" class:upright class:shares>
  <div class="places">
    {#if shares}<Choice label="Beside your friends" value={side} options={[{ value: "channels", label: "Channels" }, { value: "messages", label: "Messages" }]} onchoose={(next) => { side = next; }} />{/if}
    {#if !shares || side === "channels"}<Places {channels} voice={shown.voice} />{:else}{@render inbox()}{/if}
  </div>
  <div class="voice">
    <Voice {shown} {actions} {onopen} onleave={channels.leave}><p class="none">Tap a channel to join it.</p></Voice>
  </div>
  {#if !shares}<div>{@render inbox()}</div>{/if}
</div>
{/if}
{#snippet inbox()}<Inbox inbox={messages.inbox} {shows} {onshow} onask={messages.ask} />{/snippet}

<style>
  .view { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 2fr) minmax(0, 1fr); gap: var(--gap); height: 100%; }

  .view > div { display: grid; min-width: 0; min-height: 0; }

  .voice, .alone { container-type: size; }

  .alone { height: 100%; }

  .shares { grid-template-columns: minmax(0, 36fr) minmax(0, 64fr); }

  .shares .places { grid-template-rows: auto minmax(0, 1fr); gap: 8px; }

  .shares .places > :global(.choice .btn) { min-width: 0; padding: 0 6px; }

  .upright { grid-template: minmax(0, 55fr) minmax(0, 45fr) / repeat(2, minmax(0, 1fr)); }

  .upright .voice { grid-area: 1 / 1 / auto / span 2; }

  .none { display: grid; place-items: center; height: 100%; color: var(--text-2); font-size: var(--fs-lg); }
</style>
