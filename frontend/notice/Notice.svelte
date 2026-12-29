<script lang="ts">
  // The notice MYLE leaves at the bottom right of the screen: a picture of what it is about, a line or two, and a button to its page. It goes by itself (the ring around × runs out), and waits while the pointer is on it.
  import { onMount } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import Captions from "@lucide/svelte/icons/captions";
  import Gift from "@lucide/svelte/icons/gift";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Logo from "../lib/components/Logo.svelte";
  import RingClose from "../lib/components/RingClose.svelte";
  import { chime } from "./chime";
  import { sample } from "./samples";
  import { noticeView, type NoticeData } from "./view";

  const ICONS = { backedUp: ArchiveRestore, nothingNew: CheckCheck, failed: TriangleAlert, freeOnSteam: Gift, questDone: Sparkles, questSignedOut: TriangleAlert, videoReady: Captions };
  const LEAVE_MS = 240;

  let notice = $state.raw<NoticeData | null>(null);
  let leaving = $state(false);
  let paused = $state(false);
  let coverFailed = $state(false);

  const view = $derived(notice && noticeView(notice, Date.now() / 1000));
  const Icon = $derived(notice && ICONS[notice.kind]);
  const cover = $derived(notice?.kind === "freeOnSteam" && !coverFailed ? notice.offer?.cover : null);
  const time = $derived(notice ? new Intl.DateTimeFormat(undefined, { timeStyle: "short" }).format(new Date(notice.at * 1000)) : "");

  async function close(open: boolean) {
    if (leaving) return;
    leaving = true;
    await new Promise((resolve) => setTimeout(resolve, LEAVE_MS));
    if (isTauri()) await invoke("notice_done", { open }).catch(() => window.close());
    else leaving = false;
  }

  onMount(() => {
    let frame = 0;
    void (async () => {
      const data = isTauri() ? await invoke<NoticeData>("notice_data") : sample(new URLSearchParams(location.search));
      document.documentElement.classList.toggle("dark", data.navy === true);
      notice = data;
      const { stay, tone } = noticeView(data, Date.now() / 1000);
      chime(tone === "bad");
      let remaining = stay * 1000;
      let last = performance.now();
      const tick = (now: number) => {
        if (!paused) remaining -= now - last;
        last = now;
        if (remaining <= 0) void close(false);
        else frame = requestAnimationFrame(tick);
      };
      frame = requestAnimationFrame(tick);
    })();
    return () => cancelAnimationFrame(frame);
  });
</script>

{#if view}
  <div class="card {view.tone}" class:leaving role="alert" onpointerenter={() => (paused = true)} onpointerleave={() => (paused = false)}>
    <div class="picture" class:wide={cover}>
      {#if cover}
        <img src={cover} alt="" onerror={() => (coverFailed = true)} />
      {:else}
        <Icon size={38} strokeWidth={1.6} />
      {/if}
      {#if view.count}<b class="count"><span>{view.count > 99 ? "99+" : view.count}</span></b>{/if}
    </div>

    <div class="body">
      <div class="from"><Logo size={20} /><span>{view.page}</span><time>{time}</time></div>
      <strong>{view.title}</strong>
      <p>{view.text}</p>
      <!-- Its ::before covers the card, so a click anywhere opens the page. -->
      <button class="open" type="button" onclick={() => close(true)}>{view.action}</button>
    </div>

    <div class="close"><RingClose label="Close" life={view.stay * 1000} {paused} onclick={() => close(false)} /></div>
  </div>
{/if}

<style>
  /* The room around the card is its shadow's; `notice.rs` sizes the window for both. */
  :global(body) { padding: 20px; overflow: hidden; user-select: none; }

  .card { --tone: var(--text-2); position: relative; display: flex; gap: 14px; width: 400px; height: 144px; padding: 10px; border: 1px solid var(--frame-line); border-radius: 22px; background: var(--bg-solid-panel); background-origin: border-box; box-shadow: inset 0 1px 0 var(--edge), 0 2px 5px rgb(0 0 0 / 0.45), 0 6px 14px rgb(0 0 0 / 0.4); color: var(--text-1); font-family: var(--font-sans); animation: enter 380ms var(--ease-out) both; transition: transform 240ms ease-in, opacity 240ms ease-in; }
  .card.good { --tone: var(--ok); }
  .card.bad { --tone: var(--danger); }
  .card.leaving { transform: translateX(28px); opacity: 0; }
  /* Not from 0: Chromium holds a page's first paint back for half a second while nothing in it can be seen, and this would be over before it. */
  @keyframes enter { from { transform: translateX(36px); opacity: 0.01; } }

  .picture { position: relative; flex: none; display: grid; place-items: center; width: 98px; border-radius: 14px; background: radial-gradient(circle at 50% 45%, color-mix(in srgb, var(--tone) 16%, transparent), transparent 68%), var(--well); box-shadow: var(--sunk); color: var(--tone); }
  .picture > :global(svg) { animation: arrive 460ms 120ms var(--ease-out) both; }
  @keyframes arrive { from { transform: scale(0.7); opacity: 0; } }
  .picture.wide { width: 146px; }
  .picture img { width: 100%; height: 100%; border-radius: inherit; object-fit: cover; }
  /* The same raised key as the sidebar's counts, its digits trimmed so they stand in the real middle. */
  .count { position: absolute; right: 7px; bottom: 7px; display: grid; place-items: center; min-width: 24px; height: 22px; padding: 0 6px; border-radius: 8px; background: var(--btn-fill-hover); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.12), 0 1px 3px rgb(0 0 0 / 0.55); color: var(--text-1); }
  .count span { display: block; font: 700 13px/1 "Segoe UI Variable Text", "Segoe UI", sans-serif; font-variant-numeric: proportional-nums; text-box: trim-both cap alphabetic; }

  .body { flex: 1; display: flex; flex-direction: column; align-items: flex-start; min-width: 0; padding: 2px 2px 1px 0; }
  .from { display: flex; align-items: center; gap: 6px; max-width: calc(100% - 32px); height: 22px; margin-bottom: 4px; color: var(--text-3); font-size: 12px; font-weight: 600; white-space: nowrap; }
  .from span { overflow: hidden; text-overflow: ellipsis; }
  time { flex: none; font-weight: 500; }
  time::before { content: "·"; margin-right: 6px; }
  strong { max-width: 100%; overflow: hidden; font-size: 16px; font-weight: 700; line-height: 1.25; white-space: nowrap; text-overflow: ellipsis; }
  p { display: -webkit-box; margin: 2px 0 0; overflow: hidden; color: var(--text-2); font-size: 12.5px; line-height: 1.32; white-space: pre-line; overflow-wrap: anywhere; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; }

  .open { height: 28px; margin-top: auto; padding: 0 13px; border: 1px solid var(--btn-border); border-radius: 9px; background: var(--btn-fill); box-shadow: var(--btn-sheen); color: var(--text-1); font: inherit; font-size: 12.5px; font-weight: 700; cursor: pointer; transition: background 140ms, color 140ms; }
  .open::before { content: ""; position: absolute; inset: 0; border-radius: 22px; }
  .open:hover { background: var(--btn-primary); color: var(--btn-primary-text); }
  .open:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .close { position: absolute; top: 10px; right: 10px; }

  @media (prefers-reduced-motion: reduce) { .card, .picture > :global(svg) { animation: none; } }
</style>
