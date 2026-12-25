<script lang="ts">
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import type { Component } from "svelte";
  import Badge from "../../../lib/components/Badge.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import type { SpotifyHubAction } from "./api";
  import LiveConsole from "./LiveConsole.svelte";
  import { spotifyHubState as hub, type HubCardStatus } from "./state.svelte";

  let {
    action,
    title,
    description,
    detail,
    danger = false,
    icon: Icon,
  }: {
    action: SpotifyHubAction;
    title: string;
    description: string;
    detail: string;
    danger?: boolean;
    icon: Component<{ size?: number; strokeWidth?: number }>;
  } = $props();

  const TONES: Partial<Record<HubCardStatus, "good" | "warn" | "bad">> = { Completed: "good", Partial: "warn", Error: "bad" };

  const status = $derived(hub.statusOf(action));
  const active = $derived(hub.activeAction === action);
  const progress = $derived(hub.progressOf(action));
  const stage = $derived(hub.stageLabel(action) ?? "Preparing");
  const state = $derived(hub.snapshot);
  const hasConsole = $derived(hub.consoles[action].lines.length > 0 || active);
  const unavailable = $derived(!state || (action === "restoreSpotify" && !state.spicetify.installed));

  const label = $derived(
    action === "installSpicetify"
      ? hub.installLabel()
      : action === "restoreSpotify"
        ? "Restore Spotify"
        : hub.previewingPurge
          ? "Preparing the preview…"
          : "Review and uninstall",
  );
  const current = $derived(action === "installSpicetify" && label === "Up to date");

  function run() {
    if (action === "installSpicetify") void hub.install();
    else if (action === "restoreSpotify") void hub.restore();
    else void hub.previewPurge();
  }
</script>

<article class="card surface" class:active class:failed={status === "Error"}>
  <div class="main">
    <span class="icon" class:danger aria-hidden="true"><Icon size={21} strokeWidth={1.7} /></span>
    <div class="copy">
      <h2>
        {title}
        {#if current}<Badge tone="good">Up to date</Badge>{:else if TONES[status]}<Badge tone={TONES[status]}>{status}</Badge>{/if}
      </h2>
      <p>{description}</p>
      <p class="detail">{detail}</p>
    </div>
    {#if !active && !current}
      <button
        class="btn"
        class:primary={action === "installSpicetify"}
        disabled={hub.loading || hub.locked || unavailable || hub.previewingPurge || (action === "installSpicetify" && hub.checkingUpdates)}
        onclick={run}
      >
        {label}
        <ArrowRight size={14} />
      </button>
    {/if}
  </div>
  {#if active}
    <div class="progress">
      <p aria-live="polite"><span>{stage}…</span>{#if progress !== null}<strong>{Math.round(progress * 100)}%</strong>{/if}</p>
      <ProgressBar value={progress} label={stage} />
    </div>
  {/if}
  {#if hasConsole}<LiveConsole {action} />{/if}
</article>

<style>
  .card { min-width: 0; padding: 16px 18px; transition: border-color var(--dur-fast); }

  .active { border-color: rgb(var(--accent-rgb) / 0.4); }

  .failed { border-color: color-mix(in srgb, var(--danger) 40%, transparent); }

  .main { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 16px; }

  .icon { display: grid; flex: none; place-items: center; width: 46px; height: 46px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); }

  .danger { color: var(--danger); }

  .copy { flex: 1 1 320px; min-width: 0; }

  h2 { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px; font-size: var(--fs-lg); }

  .copy p { margin-top: 3px; color: var(--text-2); font-size: var(--fs-md); line-height: 1.45; }

  .copy .detail { margin-top: 1px; color: var(--text-3); font-size: var(--fs-sm); }

  .progress { display: grid; gap: 7px; margin-top: 14px; }

  .progress p { display: flex; justify-content: space-between; gap: 10px; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .progress strong { color: var(--text-1); }
</style>
