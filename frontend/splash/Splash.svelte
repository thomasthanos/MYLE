<script lang="ts">
  /* The start-up window. MYLE's icon is there from the first frame (splash.html); this adds a thin line with how far the start has come, or, while an update comes down, a ring around the icon. Rust decides when the main window takes over (backend/src/opening.rs). */
  import { onMount } from "svelte";
  import { fade } from "svelte/transition";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import UpdateProgress from "../lib/components/UpdateProgress.svelte";
  import { afterPaint } from "../lib/startup";
  import { detail, fraction, headline, isWorking } from "../lib/update-text";
  import { updater } from "../lib/updater.svelte";

  /** By stage of the start: how much of the line it fills, and what it is doing. */
  const STAGES = [
    { share: 0.06, doing: "Opening the window…" },
    { share: 0.22, doing: "Opening the window…" },
    { share: 0.5, doing: "Loading the page…" },
    { share: 0.8, doing: "Getting your settings…" },
    { share: 1, doing: "Almost there…" },
  ];
  /** A start that takes longer than this says what it is doing. */
  const PATIENCE_MS = 2000;
  /** From here the line creeps towards the next stage, so it never stands still. */
  const CREEP_AFTER_MS = 420;

  let stage = $state(0);
  let late = $state(false);
  let creeping = $state(false);
  /** "Open MYLE now": the download goes on behind the window. */
  let opening = $state(false);

  const update = $derived(updater.state);
  const updating = $derived(!opening && (update.step === "downloading" || isWorking(update.step)));
  const canOpen = $derived(update.step === "downloading" || update.step === "verifying");
  const now = $derived(STAGES[stage]);
  const next = $derived(STAGES[Math.min(stage + 1, STAGES.length - 1)]);
  const share = $derived(creeping ? now.share + (next.share - now.share) * 0.8 : now.share);
  const doing = $derived(update.justUpdated ? `Updated to ${update.current}` : late ? now.doing : "");

  $effect(() => {
    void stage;
    creeping = false;
    const timer = setTimeout(() => (creeping = true), CREEP_AFTER_MS);
    return () => clearTimeout(timer);
  });

  // The icon makes room for the words under the ring.
  $effect(() => {
    const icon = document.getElementById("startup-icon");
    if (icon) icon.style.transform = updating ? "translateY(-34px) scale(0.94)" : "";
  });

  onMount(() => {
    const timer = setTimeout(() => (late = true), PATIENCE_MS);
    const reach = (value: number) => (stage = Math.max(stage, Math.min(value, STAGES.length - 1)));
    if (isTauri()) {
      const stop = listen<number>("startup-stage", ({ payload }) => reach(payload));
      void updater.start().catch(() => {});
      // Now that this is on screen, the main window can load behind it.
      afterPaint(() => void invoke<number>("splash_shown").then(reach, () => {}));
      return () => {
        clearTimeout(timer);
        void stop.then((off) => off());
      };
    }
    const demo = new URLSearchParams(location.search).get("demo");
    if (import.meta.env.DEV && demo !== null) void import("./preview").then(({ preview }) => preview(demo, reach));
    return () => clearTimeout(timer);
  });

  function openNow() {
    opening = true;
    void updater.openNow();
  }
</script>

<main data-tauri-drag-region>
  {#if updating}
    <div class="ring" transition:fade={{ duration: 260 }}>
      <UpdateProgress ring={168} label={headline(update)} value={update.step === "downloading" ? fraction(updater.progress) : null} />
    </div>
    <div class="words" role="status" in:fade={{ duration: 260, delay: 120 }}>
      <h1>{headline(update)}</h1>
      <p>{detail(update, updater.progress)}</p>
    </div>
    {#if canOpen}
      <!-- svelte-ignore a11y_autofocus (the only thing to press) -->
      <button class="btn small" autofocus in:fade={{ duration: 260, delay: 200 }} onclick={openNow}>Open MYLE now</button>
    {/if}
  {:else}
    <span class="sheen" aria-hidden="true"><i></i></span>
    <div class="line" class:creeping role="progressbar" aria-label="Starting MYLE" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(now.share * 100)}>
      <i style:transform="scaleX({share})"></i>
    </div>
    <p class="doing" role="status">{doing}</p>
  {/if}
</main>

<style>
  main { position: fixed; inset: 0; }

  main > :not(button) { pointer-events: none; }

  .ring { position: absolute; top: 48px; left: calc(50% - 84px); }

  .words { position: absolute; top: 236px; inset-inline: 16px; text-align: center; }

  h1 { margin: 0; background: none; color: var(--text-1); font-size: var(--fs-xl); font-weight: 700; line-height: 1.3; -webkit-text-fill-color: currentColor; filter: none; text-shadow: none; }

  .words p { min-height: 34px; margin: 5px 0 0; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; line-height: 1.4; text-wrap: balance; }

  button { position: absolute; bottom: 26px; left: 50%; transform: translateX(-50%); }

  .line { position: absolute; top: 262px; left: calc(50% - 66px); width: 132px; height: 3px; overflow: hidden; border-radius: 3px; background: var(--line); }

  .line i { position: absolute; inset: 0; border-radius: inherit; background: rgb(var(--accent-soft-rgb)); transform-origin: left; transition: transform 400ms var(--ease-out); }

  .line.creeping i { transition: transform 5s cubic-bezier(0.1, 0.6, 0.3, 1); }

  .doing { position: absolute; top: 280px; inset-inline: 16px; margin: 0; color: var(--text-3); font-size: var(--fs-sm); text-align: center; }

  /* A light that passes over the icon: its tile, 15 to 1009 of 1024 px with corners of 178. */
  .sheen { position: absolute; top: 109.7px; left: calc(50% - 56.3px); width: 112.6px; height: 112.6px; overflow: hidden; border-radius: 20px; }

  .sheen i { position: absolute; inset: -20% auto -20% 0; width: 46%; background: linear-gradient(100deg, transparent 20%, rgb(255 255 255 / 0.2) 48%, rgb(255 255 255 / 0.06) 58%, transparent 80%); opacity: 0; transform: translateX(-120%) skewX(-12deg); }

  @media (prefers-reduced-motion: no-preference) {
    .sheen i { animation: sheen 2.6s var(--ease-in-out) 260ms infinite; }
  }

  @media (prefers-reduced-motion: reduce) {
    .line i, .line.creeping i { transition: none; }
  }

  @keyframes sheen {
    0% { opacity: 0; transform: translateX(-120%) skewX(-12deg); }
    8% { opacity: 1; }
    42% { opacity: 1; transform: translateX(260%) skewX(-12deg); }
    43%, 100% { opacity: 0; transform: translateX(260%) skewX(-12deg); }
  }
</style>
