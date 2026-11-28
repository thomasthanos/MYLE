<script lang="ts">
  // One quest, as a card: Discord's own wide artwork as a banner, the game's
  // icon and name under it, the reward, how far it has got, how long is left,
  // and the one button that makes sense for it.
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Clapperboard from "@lucide/svelte/icons/clapperboard";
  import Clock from "@lucide/svelte/icons/clock";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import Gift from "@lucide/svelte/icons/gift";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pause from "@lucide/svelte/icons/pause";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import { discordQuests } from "./state.svelte";
  import {
    actionEnabled,
    actionLabel,
    actionNote,
    artworkOf,
    expiryLabel,
    formatClock,
    liveProgress,
    progressLabel,
    taskGroup,
    taskLabel,
    type TaskGroup,
  } from "./model";
  import type { Component } from "svelte";
  import type { Quest } from "./api";

  let { quest, now }: { quest: Quest; now: number } = $props();

  const ICONS: Record<TaskGroup, Component> = {
    pcVideo: Clapperboard,
    mobileVideo: Smartphone,
    play: Gamepad2,
    stream: RadioTower,
    activity: Sparkles,
    other: CircleAlert,
  };

  const action = $derived(discordQuests.actionFor(quest));
  const session = $derived(discordQuests.session);
  const busy = $derived(discordQuests.busyQuest === quest.id);
  const banner = $derived(artworkOf(quest));
  const icon = $derived(quest.iconUrl && /^https?:\/\//i.test(quest.iconUrl) ? quest.iconUrl : null);
  const group = $derived(taskGroup(quest.task));
  const Icon = $derived(ICONS[group]);
  const live = $derived(liveProgress(quest, session, discordQuests.lastProgressAt, now));
  const ratio = $derived(live.fraction);
  const percent = $derived(Math.round(ratio * 100));
  const shown = $derived({ ...quest, progressSeconds: Math.round(live.seconds) });
  const settled = $derived(quest.status === "completed" || quest.status === "expired");
  const urgent = $derived(quest.expiresAt !== null && quest.expiresAt - now < 86_400 && quest.status !== "completed");
  const initials = $derived(quest.gameName.replace(/[^A-Za-z0-9 ]/g, "").trim().slice(0, 2).toUpperCase() || "DQ");
  const disabled = $derived(
    !actionEnabled(action) ||
      busy ||
      (discordQuests.running && action !== "running" && action !== "paused" && action !== "claim"),
  );
  /** How long this quest has been running, which is the only clock MYLE owns. */
  const elapsed = $derived(
    (action === "running" || action === "paused") && session?.startedAt
      ? Math.max(0, now - session.startedAt)
      : 0,
  );
  const counted = $derived(quest.progressSeconds > 0);
  const note = $derived(actionNote(action));
  const showGameSubtitle = $derived(
    !!quest.questName && quest.questName.trim().toLowerCase() !== quest.gameName.trim().toLowerCase(),
  );

  function run() {
    // An activity quest can only be launched by Discord itself; the button takes
    // the user to the quest there and the page keeps watching its progress.
    // Discord keeps the reward behind a captcha: only a person can answer it,
    // so the card sends the user straight to its Quests page instead.
    if (action === "activity" || action === "achievement" || action === "claim") {
      discordQuests.openDiscord(quest);
      return;
    }
    void discordQuests.runAction(quest);
  }
</script>

<article class="card" class:active={action === "running"} class:paused={action === "paused"} class:ready={quest.status === "readyToClaim"} class:settled class:pointed={discordQuests.highlightId === quest.id}>
  <div class="banner">
    {#if banner}
      <img src={banner} alt="" decoding="async" referrerpolicy="no-referrer" />
    {:else if icon}
      <img class="wide" src={icon} alt="" decoding="async" referrerpolicy="no-referrer" />
      <span class="fallback" aria-hidden="true">{initials}</span>
    {:else}
      <span class="fallback" aria-hidden="true">{initials}</span>
    {/if}
    <span class="task {group}"><Icon size={11} strokeWidth={2} />{taskLabel(quest.task)}</span>
    {#if action === "running" || action === "paused"}
      <span class="live" class:paused={action === "paused"}>
        {#if action === "paused"}<Pause size={10} /> Paused{:else}<span class="live-dot"></span> Running{/if}
      </span>
    {:else if percent > 0}
      <span class="percent-chip">{percent}%</span>
    {/if}
  </div>

  <div class="body">
    <div class="head">
      <span class="icon">
        {#if icon}
          <img src={icon} alt="" decoding="async" referrerpolicy="no-referrer" />
        {:else}
          <span class="icon-fallback">{initials}</span>
        {/if}
      </span>
      <span class="titles">
        <span class="quest-name" title={quest.questName || quest.gameName}>{quest.questName || quest.gameName}</span>
        {#if showGameSubtitle}
          <span class="game" title={quest.gameName}>{quest.gameName}</span>
        {/if}
      </span>
    </div>

    {#if quest.reward.name || quest.expiresAt !== null}
      <div class="meta">
        {#if quest.reward.name}
          <span class="reward" title={quest.reward.name}><Gift size={11} strokeWidth={2} />{quest.reward.name}</span>
        {/if}
        <span class="expiry" class:soon={urgent}><Clock size={11} strokeWidth={2} />{expiryLabel(quest.expiresAt, now)}</span>
      </div>
    {/if}

    {#if quest.targetSeconds > 0}
      <div class="progress">
        <div
          class="track"
          class:ready={quest.status === "readyToClaim"}
          role="progressbar"
          aria-label={progressLabel(quest)}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
        >
          <span style:width={`${percent}%`}></span>
        </div>
        <div class="progress-line">
          <span class="numbers">{progressLabel(shown)}</span>
          {#if action === "running" || action === "paused"}
            <span class="live-clock">
              {formatClock(elapsed)} {action === "paused" ? "paused" : "running"}
            </span>
          {/if}
        </div>
        {#if (action === "running" || action === "paused") && !counted}
          <span class="waiting">Discord has not counted any of it yet</span>
        {/if}
      </div>
    {:else}
      <p class="numbers muted">Discord counts this one itself.</p>
    {/if}

    {#if note}
      <p class="note">{note}</p>
    {/if}

    <div class="foot">
      {#if quest.executable}
        <span class="exe" title="The program Discord watches for">{quest.executable}</span>
      {:else}
        <span class="exe empty">&nbsp;</span>
      {/if}
      <div class="actions">
        <button
          class="btn small action"
          class:primary={action === "enroll" || action === "start"}
          class:go={action === "start"}
          disabled={disabled}
          onclick={run}
        >
          {#if busy}<LoaderCircle size={12} class="spin" />{/if}
          {actionLabel(action)}
        </button>
      </div>
    </div>
  </div>
</article>

<style>
  .card {
    --tone: var(--accent-rgb);
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    overflow: hidden;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-lg);
    background: var(--bg-solid-panel);
    box-shadow: var(--panel-depth);
    transition: border-color var(--dur-fast), transform var(--dur-med) var(--ease-out), box-shadow var(--dur-med) var(--ease-out);
  }

  .card:hover {
    transform: translateY(-2px);
    border-color: rgb(var(--accent-rgb) / 0.32);
    box-shadow: var(--panel-edge), var(--elev-2);
  }

  .card:hover .banner img {
    transform: scale(1.04);
  }

  .card.active,
  .card.paused {
    border-color: rgb(var(--accent-rgb) / 0.55);
    box-shadow: var(--panel-edge), 0 0 0 1px rgb(var(--accent-rgb) / 0.22), var(--elev-2);
  }

  .card.ready {
    --tone: 62 207 142;
    border-color: rgb(62 207 142 / 0.36);
    box-shadow: var(--panel-depth), 0 0 22px -12px rgb(62 207 142 / 0.28);
  }

  .card.settled {
    opacity: 0.78;
  }

  /* The quest the user was just sent to in Discord: it pulses when they return. */
  .card.pointed {
    border-color: rgb(var(--accent-rgb) / 0.7);
    animation: point 1.6s ease-in-out 3;
  }

  @keyframes point {
    50% {
      box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.45), var(--elev-2);
    }
  }

  /* The banner is the card: Discord's own wide artwork, cropped to 16:9. */
  .banner {
    position: relative;
    display: grid;
    place-items: center;
    aspect-ratio: 16 / 9;
    overflow: hidden;
    background:
      radial-gradient(120% 130% at 12% 0%, rgb(var(--tone) / 0.22), transparent 62%),
      var(--bg-solid-panel);
  }

  .banner img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: transform var(--dur-med) var(--ease-out);
  }

  /* No wide artwork: the game's icon, blown up and dimmed behind its initials. */
  .banner img.wide {
    filter: blur(18px) saturate(1.2);
    opacity: 0.55;
    transform: scale(1.25);
  }

  .banner::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, rgb(8 10 16 / 0.1) 35%, rgb(8 10 16 / 0.72));
    pointer-events: none;
  }

  .fallback {
    position: relative;
    z-index: 1;
    font-family: var(--font-titlebar);
    font-size: 34px;
    letter-spacing: 0.06em;
    color: rgb(255 255 255 / 0.2);
  }

  .task {
    position: absolute;
    top: 9px;
    left: 9px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border: 1px solid rgb(255 255 255 / 0.14);
    border-radius: 999px;
    background: rgb(10 12 18 / 0.72);
    color: #dbe4ff;
    font-size: 10px;
    font-weight: 600;
    backdrop-filter: blur(6px);
  }

  .task.mobileVideo {
    color: #c8f0d5;
    border-color: rgb(62 207 142 / 0.32);
  }

  .task.play,
  .task.stream {
    color: #ffd9a8;
    border-color: rgb(245 180 84 / 0.3);
  }

  .task.activity {
    color: #d8c9ff;
    border-color: rgb(150 120 255 / 0.32);
  }

  .task.other {
    color: #ffb4b0;
    border-color: rgb(229 72 77 / 0.32);
  }

  .live {
    position: absolute;
    top: 9px;
    right: 9px;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    border: 1px solid rgb(var(--accent-rgb) / 0.4);
    border-radius: 999px;
    background: rgb(10 12 18 / 0.78);
    color: rgb(var(--accent-soft-rgb));
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }

  .live.paused {
    border-color: rgb(245 180 84 / 0.4);
    color: #ffd9a8;
  }

  .live-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: rgb(var(--accent-rgb));
    box-shadow: 0 0 8px rgb(var(--accent-rgb) / 0.7);
    animation: pulse 1s ease-in-out infinite alternate;
  }

  .percent-chip {
    position: absolute;
    right: 9px;
    bottom: 9px;
    z-index: 2;
    padding: 2px 7px;
    border: 1px solid rgb(255 255 255 / 0.12);
    border-radius: 999px;
    background: rgb(10 12 18 / 0.7);
    color: var(--text-2);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
  }

  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 8px;
    padding: 11px 12px 12px;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
  }

  .icon {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    flex: none;
    overflow: hidden;
    border: 1px solid rgb(255 255 255 / 0.1);
    border-radius: 11px;
    background: linear-gradient(160deg, #2a3040, #1a1d26);
  }

  .icon img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .icon-fallback {
    color: rgb(255 255 255 / 0.34);
    font-family: var(--font-titlebar);
    font-size: 16px;
  }

  .titles {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .quest-name {
    overflow: hidden;
    color: var(--text-1);
    font-size: 13px;
    font-weight: 650;
    line-height: 1.25;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .game {
    overflow: hidden;
    color: var(--text-3);
    font-size: 10.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .reward,
  .expiry {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    color: var(--text-3);
    font-size: 10.5px;
    white-space: nowrap;
  }

  .reward {
    overflow: hidden;
    color: rgb(126 226 176 / 0.92);
    text-overflow: ellipsis;
  }

  .reward :global(svg),
  .expiry :global(svg) {
    flex: none;
  }

  .expiry.soon {
    color: #ffd9a8;
  }

  .progress {
    display: grid;
    gap: 5px;
  }

  .track {
    position: relative;
    height: 5px;
    overflow: hidden;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.34);
    box-shadow: inset 0 1px 2px rgb(0 0 0 / 0.4);
  }

  .track span {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: inherit;
    background: var(--accent-grad);
    box-shadow: 0 0 8px -1px var(--accent-glow);
    transition: width 900ms linear;
  }

  .track.ready span {
    background: linear-gradient(135deg, #6fd6a8, #4fbf95);
    box-shadow: 0 0 8px -1px rgb(62 207 142 / 0.5);
  }

  .progress-line {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }

  .numbers {
    color: var(--text-3);
    font-size: 10.5px;
    font-variant-numeric: tabular-nums;
  }

  .numbers.muted {
    font-style: italic;
  }

  .live-clock,
  .waiting {
    color: rgb(var(--accent-soft-rgb) / 0.85);
    font-family: var(--font-mono);
    font-size: 10px;
    font-variant-numeric: tabular-nums;
  }

  .waiting {
    color: var(--text-3);
    font-family: inherit;
  }

  .card.paused .live-clock {
    color: #ffd9a8;
  }

  .note {
    color: var(--text-3);
    font-size: 10.25px;
    line-height: 1.4;
  }

  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-top: auto;
    padding-top: 2px;
  }

  .exe {
    overflow: hidden;
    min-width: 0;
    color: rgb(255 255 255 / 0.24);
    font-family: var(--font-mono);
    font-size: 9.5px;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .exe.empty {
    flex: 1;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }

  .action {
    min-width: 78px;
  }

  @keyframes pulse {
    to {
      opacity: 0.35;
    }
  }

  :global(:root.solid) .card:hover {
    transform: none;
  }

  @media (prefers-reduced-motion: reduce) {
    .card:hover,
    .card:hover .banner img {
      transform: none;
    }

    .live-dot {
      animation: none;
    }
  }
</style>
