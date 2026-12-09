<script lang="ts">
  // The live card for the quest that is running: what it is doing, how far it
  // has come, how long is left, and the two controls that matter.
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Gift from "@lucide/svelte/icons/gift";
  import Info from "@lucide/svelte/icons/info";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Square from "@lucide/svelte/icons/square";
  import { discordQuests } from "./state.svelte";
  import { artworkOf, formatClock, formatEta, liveProgress, methodLabel, progressLabel } from "./model";
  import type { Component } from "svelte";
  import type { QuestMethod } from "./api";

  let { now }: { now: number } = $props();

  const session = $derived(discordQuests.session);
  const quest = $derived(session?.quest ?? null);
  const paused = $derived(session?.state === "paused");
  const live = $derived(liveProgress(quest, session, discordQuests.lastProgressAt, now));
  const percent = $derived(Math.round(live.fraction * 100));
  const shown = $derived(quest ? { ...quest, progressSeconds: Math.round(live.seconds) } : null);
  const elapsed = $derived(session?.startedAt ? Math.max(0, now - session.startedAt) : 0);
  const image = $derived(quest ? artworkOf(quest) : null);
  const badge = $derived(methodLabel(session?.method ?? null));
  const showSubtitle = $derived(
    !!quest?.questName &&
      quest.questName.trim().toLowerCase() !== quest.gameName.trim().toLowerCase(),
  );
  const initials = $derived(
    quest ? quest.gameName.replace(/[^A-Za-z0-9 ]/g, "").trim().slice(0, 2).toUpperCase() || "DQ" : "DQ",
  );
  const nextInQueue = $derived(session?.queue[0]?.gameName ?? null);
  const waitingForDiscord = $derived(
    session?.method === "gameProcess" && !paused && live.seconds <= 0 && elapsed >= 90,
  );
  const METHOD_ICONS: Record<QuestMethod, Component> = {
    pcVideo: Clapperboard,
    mobileVideo: Smartphone,
    gameProcess: Gamepad2,
    discordActivity: Sparkles,
    unsupported: RadioTower,
  };
  const Icon = $derived(METHOD_ICONS[(session?.method ?? "pcVideo") as QuestMethod]);
  const tone = $derived(session?.method ?? "pcVideo");
</script>

{#if quest}
  <section class="hud surface {tone}" class:paused aria-live="polite">
    <div class="art">
      {#if image}
        <img src={image} alt="" decoding="async" referrerpolicy="no-referrer" />
      {:else}
        <span class="art-fallback" aria-hidden="true">{initials}</span>
      {/if}
      <span class="rim" aria-hidden="true"></span>
    </div>

    <div class="info">
      <div class="top-row">
        <div class="title-group">
          <strong class="game">{quest.gameName}</strong>
          {#if showSubtitle}<span class="quest-name">{quest.questName}</span>{/if}
        </div>
        <div class="pills">
          {#if quest.reward.name}
            <span class="reward-pill" title={quest.reward.name}>
              <Gift size={11} strokeWidth={2} />{quest.reward.name}
            </span>
          {/if}
          {#if badge}
            <span class="badge">
              {#if !paused}<span class="pulse-dot" aria-hidden="true"></span>{/if}
              <Icon size={11} strokeWidth={2} />{badge}
            </span>
          {/if}
        </div>
      </div>

      <div class="bar-row">
        <div
          class="track"
          class:paused
          role="progressbar"
          aria-label={progressLabel(quest)}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
        >
          <span class="fill" style:width={`${percent}%`}></span>
        </div>
        <span class="percent">{percent}%</span>
      </div>

      <div class="meta">
        <span class="eta">{formatEta(live.etaSeconds)}</span>
        <span class="dot-sep" aria-hidden="true">·</span>
        <span class="numbers">{shown ? progressLabel(shown) : ""}</span>
        <span class="dot-sep" aria-hidden="true">·</span>
        <span class="clock"><span class="clock-time">{formatClock(elapsed)}</span> elapsed</span>
        {#if session && session.queue.length > 0}
          <span class="dot-sep" aria-hidden="true">·</span>
          <span class="queued" title={nextInQueue ? `Up next: ${nextInQueue}` : undefined}>
            <ListChecks size={11} />{session.queue.length} waiting
          </span>
        {/if}
        {#if session && session.completed > 0}
          <span class="dot-sep" aria-hidden="true">·</span>
          <span class="done-pill">{session.completed} finished</span>
        {/if}
        {#if paused}
          <span class="dot-sep" aria-hidden="true">·</span>
          <span class="paused-note">Paused</span>
        {:else if waitingForDiscord}
          <span class="dot-sep" aria-hidden="true">·</span>
          <span class="waiting-note">Waiting for Discord to count</span>
        {/if}
        <span
          class="burst-tip"
          title={live.extrapolated
            ? `Estimating live from Discord's last update (${formatClock(elapsed)} in).`
            : "Discord updates progress in bursts, so the bar may pause briefly then jump."}
        >
          <Info size={11} strokeWidth={2} />
        </span>
      </div>
    </div>

    <div class="controls">
      <button class="btn small ctrl-btn" onclick={() => discordQuests.pause(!paused)} disabled={!session}>
        {#if paused}<Play size={13} />Resume{:else}<Pause size={13} />Pause{/if}
      </button>
      <button class="btn small danger ctrl-btn" onclick={() => discordQuests.stop()}>
        <Square size={12} />Stop
      </button>
    </div>
  </section>
{/if}

<style>
  .hud {
    --tone: var(--accent-rgb);
    position: relative;
    display: grid;
    grid-template-columns: 128px minmax(0, 1fr) auto;
    gap: 16px;
    align-items: center;
    margin-bottom: 14px;
    padding: 12px 14px 12px 12px;
    overflow: hidden;
    border-color: rgb(var(--tone) / 0.3);
    box-shadow: var(--panel-edge), 0 0 24px -12px rgb(var(--tone) / 0.22);
    background:
      radial-gradient(110% 160% at 0% 0%, rgb(var(--tone) / 0.12), transparent 54%),
      var(--surface-fill);
  }

  .hud.mobileVideo {
    --tone: 62 207 142;
  }

  .hud.gameProcess {
    --tone: 245 180 84;
  }

  .hud.discordActivity {
    --tone: 150 120 255;
  }

  .hud.paused {
    --tone: 245 180 84;
  }

  .art {
    position: relative;
    display: grid;
    place-items: center;
    width: 128px;
    height: 72px;
    overflow: hidden;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: 10px;
    background:
      radial-gradient(120% 130% at 15% 0%, rgb(var(--tone) / 0.22), transparent 65%),
      var(--bg-solid-panel);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.06);
  }

  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .art-fallback {
    color: rgb(255 255 255 / 0.26);
    font-family: var(--font-titlebar);
    font-size: 24px;
    letter-spacing: 0.06em;
  }

  .rim {
    position: absolute;
    top: 0;
    left: 10%;
    width: 80%;
    height: 1px;
    background: linear-gradient(90deg, transparent, rgb(var(--tone) / 0.8), transparent);
  }

  .info {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .top-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }

  .title-group {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }

  .pills {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  .badge {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 8px;
    border: 1px solid rgb(var(--tone) / 0.34);
    border-radius: 999px;
    background: rgb(var(--tone) / 0.1);
    color: rgb(var(--tone));
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.02em;
    white-space: nowrap;
  }

  .pulse-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: rgb(var(--tone));
    box-shadow: 0 0 8px rgb(var(--tone) / 0.8);
    animation: hud-pulse 1.1s ease-in-out infinite alternate;
  }

  .clock {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
  }

  .clock-time {
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }

  .queued {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }

  .reward-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 180px;
    overflow: hidden;
    padding: 2px 8px;
    border: 1px solid rgb(62 207 142 / 0.28);
    border-radius: 999px;
    background: rgb(62 207 142 / 0.08);
    color: rgb(126 226 176 / 0.95);
    font-size: 10px;
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .reward-pill :global(svg) {
    flex: none;
  }

  .game {
    overflow: hidden;
    color: var(--text-1);
    font-size: 15px;
    font-weight: 650;
    letter-spacing: -0.01em;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .quest-name {
    overflow: hidden;
    color: var(--text-3);
    font-size: 11.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .bar-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .track {
    position: relative;
    flex: 1;
    height: 7px;
    overflow: hidden;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.34);
    box-shadow: inset 0 1px 2px rgb(0 0 0 / 0.45);
  }

  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    min-width: 6px;
    border-radius: inherit;
    background: linear-gradient(135deg, rgb(var(--tone)), rgb(var(--tone) / 0.72));
    box-shadow: 0 0 12px -2px rgb(var(--tone) / 0.7);
    transition: width 900ms linear;
    overflow: hidden;
  }

  .track:not(.paused) .fill::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgb(255 255 255 / 0.24), transparent);
    transform: translateX(-100%);
    animation: hud-sheen 2.4s ease-in-out infinite;
  }

  .track.paused .fill {
    background: linear-gradient(135deg, #f5b454, #cf8f3c);
  }

  .percent {
    min-width: 34px;
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 11px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    text-align: right;
  }

  .meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    color: var(--text-3);
    font-size: 10.5px;
  }

  .eta {
    color: rgb(var(--tone));
    font-weight: 600;
  }

  .done-pill {
    color: rgb(126 226 176 / 0.92);
    font-weight: 500;
  }

  .paused-note,
  .waiting-note {
    color: #ffd9a8;
  }

  .burst-tip {
    display: inline-flex;
    align-items: center;
    color: var(--text-3);
    opacity: 0.7;
    cursor: help;
  }

  .burst-tip:hover {
    opacity: 1;
    color: var(--text-2);
  }

  .dot-sep {
    color: rgb(255 255 255 / 0.18);
  }

  .controls {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ctrl-btn {
    min-width: 84px;
    justify-content: center;
  }

  @keyframes hud-pulse {
    to {
      opacity: 0.35;
    }
  }

  @keyframes hud-sheen {
    0% {
      transform: translateX(-100%);
    }
    60%,
    100% {
      transform: translateX(100%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .pulse-dot,
    .track:not(.paused) .fill::after {
      animation: none;
    }
  }

  @media (max-width: 720px) {
    .hud {
      grid-template-columns: 84px minmax(0, 1fr);
    }

    .controls {
      grid-column: 1 / -1;
      flex-direction: row;
      justify-content: flex-end;
    }
  }
</style>
