<script lang="ts">
  // The notice a scheduled Game Saves backup leaves at the bottom right of the screen: what happened, a short chime, and a click to open MYLE. It goes by itself after a few seconds, and waits while the pointer is on it.
  import { onMount } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import Gift from "@lucide/svelte/icons/gift";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";
  import { timeLeft } from "../app/pages/steam-helper/model";

  interface NoticeData {
    kind: "backedUp" | "nothingNew" | "failed" | "freeOnSteam" | "questDone" | "questSignedOut";
    games: number;
    failed: string[];
    error: string | null;
    at: number;
    offer: { game: string; endsAt: number | null; more: number } | null;
    title?: string | null;
    questCount?: number;
  }

  /** How long it stays; longer when something went wrong. */
  const STAY_MS = { backedUp: 7000, nothingNew: 6000, failed: 12000, freeOnSteam: 10000, questDone: 9000, questSignedOut: 12000 };

  let notice = $state<NoticeData | null>(null);
  let leaving = $state(false);
  let paused = $state(false);
  let left = $state(1);

  const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

  const view = $derived.by(() => {
    if (!notice) return null;
    if (notice.kind === "questDone") {
      const count = notice.questCount ?? 1;
      return {
        tone: "ok",
        icon: Sparkles,
        title: count > 1 ? `${count} Discord quests finished` : "Discord quest finished",
        text: count > 1
          ? "Claim their rewards from the Discord Quests page or in Discord."
          : `${notice.title ?? "A quest"} is done. Claim its reward from the Discord Quests page or in Discord.`,
      };
    }
    if (notice.kind === "questSignedOut") {
      return {
        tone: "bad",
        icon: TriangleAlert,
        title: "Discord signed MYLE out",
        text: "Auto-Pilot is waiting. Connect your Discord account again to go on.",
      };
    }
    if (notice.kind === "freeOnSteam") {
      const left = timeLeft(notice.offer?.endsAt ?? null, Date.now() / 1000);
      const more = notice.offer?.more ?? 0;
      const parts = [notice.offer?.game ?? "A game", left ? `ends in ${left}` : null, more > 0 ? `+${more} more` : null];
      return { tone: "ok", icon: Gift, title: "Free on Steam", text: parts.filter(Boolean).join(" · ") };
    }
    if (notice.kind === "backedUp") {
      return {
        tone: "ok",
        icon: ArchiveRestore,
        title: "Game saves backed up",
        text: `${plural(notice.games, "game", "games")} copied to your backup folder.`,
      };
    }
    if (notice.kind === "nothingNew") {
      return {
        tone: "calm",
        icon: CheckCheck,
        title: "Your game saves are up to date",
        text: "Nothing new or changed since the last backup.",
      };
    }
    const some = notice.failed.length
      ? `${plural(notice.failed.length, "game", "games")} could not be backed up: ${notice.failed.join(", ")}.`
      : null;
    return {
      tone: "bad",
      icon: TriangleAlert,
      title: notice.games ? `Backed up ${plural(notice.games, "game", "games")}, not all` : "Automatic backup failed",
      text: some ?? notice.error ?? "The backup could not run.",
    };
  });

  const appLabel = $derived(
    notice?.kind === "freeOnSteam"
      ? "MYLE · Steam Game Helper"
      : notice?.kind === "questDone" || notice?.kind === "questSignedOut"
        ? "MYLE · Discord Quests"
        : "MYLE · Game Saves",
  );

  const time = $derived(
    notice ? new Intl.DateTimeFormat(undefined, { timeStyle: "short" }).format(new Date(notice.at * 1000)) : "",
  );

  /** Two soft notes, rising when all went well and falling when not. */
  function chime(kind: NoticeData["kind"]) {
    try {
      const audio = new AudioContext();
      const notes = kind === "failed" || kind === "questSignedOut" ? [659.25, 493.88] : [783.99, 1174.66];
      const start = audio.currentTime + 0.05;
      notes.forEach((frequency, index) => {
        const at = start + index * 0.13;
        for (const [type, ratio, volume] of [
          ["sine", 1, 0.11],
          ["triangle", 2, 0.025],
        ] as const) {
          const tone = audio.createOscillator();
          const gain = audio.createGain();
          tone.type = type;
          tone.frequency.value = frequency * ratio;
          gain.gain.setValueAtTime(0, at);
          gain.gain.linearRampToValueAtTime(volume, at + 0.012);
          gain.gain.exponentialRampToValueAtTime(0.0001, at + 0.75);
          tone.connect(gain).connect(audio.destination);
          tone.start(at);
          tone.stop(at + 0.8);
        }
      });
      setTimeout(() => void audio.close(), 1500);
    } catch {
      // No sound device: the notice is still there to read.
    }
  }

  async function close(open: boolean) {
    if (leaving) return;
    leaving = true;
    await new Promise((resolve) => setTimeout(resolve, 220));
    if (isTauri()) await invoke("notice_done", { open }).catch(() => window.close());
    else leaving = false;
  }

  onMount(() => {
    let frame = 0;
    void (async () => {
      notice = isTauri()
        ? await invoke<NoticeData>("notice_data")
        : {
            kind: (new URLSearchParams(location.search).get("kind") as NoticeData["kind"]) ?? "backedUp",
            games: 3,
            failed: new URLSearchParams(location.search).get("kind") === "failed" ? ["Hades II"] : [],
            error: null,
            at: Date.now() / 1000,
            offer: { game: "PAYDAY 3", endsAt: Date.now() / 1000 + 90_000, more: 2 },
          };
      chime(notice.kind);
      // The time left, paused while the pointer is on the card.
      const total = STAY_MS[notice.kind];
      let remaining = total;
      let last = performance.now();
      const tick = (now: number) => {
        if (!paused) remaining -= now - last;
        last = now;
        left = Math.max(0, remaining / total);
        if (remaining <= 0) void close(false);
        else frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    })();
    return () => cancelAnimationFrame(frame);
  });
</script>

{#if view}
  <div
    class="card {view.tone}"
    class:leaving
    role="button"
    tabindex="-1"
    onclick={() => close(true)}
    onkeydown={(event) => event.key === "Enter" && close(true)}
    onpointerenter={() => (paused = true)}
    onpointerleave={() => (paused = false)}
  >
    <span class="icon"><view.icon size={20} strokeWidth={1.9} /></span>
    <div class="body">
      <div class="head">
        <span class="app">{appLabel}</span>
        <span class="time">{time}</span>
        <!-- The card fills its small window, so what a click does shows in it, not in a tooltip over it. -->
        <span class="open" aria-hidden="true">Open <ChevronRight size={11} strokeWidth={2.4} /></span>
      </div>
      <strong>{view.title}</strong>
      <p>{view.text}</p>
    </div>
    <button
      class="close"
      aria-label="Close"
      onclick={(event) => {
        event.stopPropagation();
        void close(false);
      }}><X size={14} /></button
    >
    <span class="timer" style:transform="scaleX({left})" aria-hidden="true"></span>
  </div>
{/if}

<style>
  :global(body) {
    padding: 10px;
    overflow: hidden;
    user-select: none;
  }

  .card {
    --tone: var(--accent-rgb);
    position: relative;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: 12px;
    height: 92px;
    padding: 13px 12px 13px 14px;
    overflow: hidden;
    border: 1px solid rgb(255 255 255 / 0.09);
    border-radius: 14px;
    background:
      radial-gradient(120% 140% at 0% 0%, rgb(var(--tone) / 0.16), transparent 55%),
      linear-gradient(180deg, rgb(26 31 46 / 0.97), rgb(15 18 28 / 0.97));
    /* Keep the shading inside the card so the WebView does not clip it. */
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.07), inset 0 -8px 18px rgb(0 0 0 / 0.16);
    color: var(--text-1);
    font-family: var(--font-sans);
    cursor: pointer;
    animation: enter 420ms cubic-bezier(0.2, 0.9, 0.25, 1.1) both;
    transition:
      transform 220ms var(--ease-out),
      opacity 220ms var(--ease-out),
      border-color 160ms var(--ease-out);
  }

  .card:hover {
    border-color: rgb(var(--tone) / 0.35);
  }

  .card.leaving {
    transform: translateX(8px);
    opacity: 0;
  }

  .card.ok {
    --tone: 62 207 142;
  }

  .card.bad {
    --tone: 229 72 77;
  }

  @keyframes enter {
    from {
      transform: translateX(8px);
      opacity: 0;
    }
  }

  .icon {
    display: grid;
    place-items: center;
    width: 38px;
    height: 38px;
    border: 1px solid rgb(var(--tone) / 0.28);
    border-radius: 11px;
    background: linear-gradient(145deg, rgb(var(--tone) / 0.26), rgb(var(--tone) / 0.08));
    color: rgb(var(--tone));
    box-shadow: 0 0 18px -4px rgb(var(--tone) / 0.5);
  }

  .card.calm .icon {
    color: rgb(var(--accent-soft-rgb));
  }

  .body {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-3);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
  }

  .time {
    margin-left: auto;
    font-weight: 500;
    font-variant-numeric: tabular-nums;
  }

  .open {
    display: none;
    align-items: center;
    gap: 1px;
    margin-left: auto;
    color: rgb(var(--tone));
    font-weight: 700;
  }

  .card:hover .time {
    display: none;
  }

  .card:hover .open {
    display: inline-flex;
  }

  strong {
    overflow: hidden;
    font-size: 13.5px;
    font-weight: 650;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  p {
    display: -webkit-box;
    margin: 0;
    overflow: hidden;
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.4;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .close {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    margin: -3px -2px 0 0;
    padding: 0;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--text-3);
    cursor: pointer;
    transition:
      background 140ms,
      color 140ms;
  }

  .close:hover {
    background: rgb(255 255 255 / 0.08);
    color: var(--text-1);
  }

  .timer {
    position: absolute;
    right: 0;
    bottom: 0;
    left: 0;
    height: 2px;
    background: linear-gradient(90deg, rgb(var(--tone) / 0.2), rgb(var(--tone) / 0.85));
    transform-origin: left;
  }
</style>
