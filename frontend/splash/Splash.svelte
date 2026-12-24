<script module lang="ts">
  import type { TransitionConfig } from "svelte/transition";

  // Title/detail crossfade. Svelte runs these as CSS animations of transform and opacity, so the compositor plays them.
  const still = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const expoOut = (t: number) => (t === 1 ? 1 : 1 - 2 ** (-10 * t));

  function textIn(_node: Element): TransitionConfig {
    return { delay: still ? 0 : 60, duration: still ? 0 : 380, easing: expoOut, css: (t, u) => `opacity:${t};transform:translateY(${u * 8}px)` };
  }

  function textOut(_node: Element): TransitionConfig {
    return { duration: still ? 0 : 170, css: (t, u) => `opacity:${t};transform:translateY(${-u * 6}px)` };
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { isTauri } from "@tauri-apps/api/core";
  import { afterPaint } from "../lib/startup";
  import {
    checkForUpdate,
    finishStartup,
    formatBytes,
    installUpdate,
    splashShown,
    type DownloadEvent,
    type UpdateAsset,
  } from "../lib/updater";
  import SplashLogo, { type SplashPhase } from "./SplashLogo.svelte";

  /* After an update the previous version was on screen until now: long enough to read "Updated to …". Otherwise the app opens as soon as it can. */
  const JUST_UPDATED_MS = 700;
  /** How long an error stays on screen before the app starts anyway. */
  const ERROR_HOLD_MS = 2200;
  /** How often the byte count and speed are redrawn; faster is unreadable. */
  const META_EVERY_MS = 250;
  /** Window over which the download speed is measured. */
  const SPEED_WINDOW_MS = 500;

  const steps = ["Check", "Update", "Open"] as const;
  type Step = (typeof steps)[number];

  let phase = $state<SplashPhase>("checking");
  let title = $state("Checking for updates…");
  let detail = $state("");
  let progress = $state<number | null>(null); // null = indeterminate
  let percent = $state<number | null>(null);
  let transfer = $state(""); // "5.7 MB of 13.6 MB"
  let rate = $state(""); // "2.1 MB/s · 4s left"
  let version = $state("");

  let updateAttempted = $state(false);
  let failedStep = $state<Step | null>(null);

  const opening = $derived(phase === "restarting" || phase === "starting");
  const currentStep: Step = $derived(
    phase === "error" ? failedStep ?? "Check" : phase === "checking" ? "Check" : opening ? "Open" : "Update",
  );
  const stepIndex = $derived(steps.indexOf(currentStep));

  let updater = { checkForUpdate: () => checkForUpdate("startup"), installUpdate, finishStartup };

  const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

  onMount(() => {
    if (!isTauri()) {
      const demo = new URLSearchParams(location.search).get("demo");
      if (import.meta.env.DEV && demo !== null) {
        void import("./preview").then(({ previewUpdater }) => {
          const preview = previewUpdater(demo);
          updater = preview;
          version = preview.version;
          void run();
        });
      } else {
        detail = "Preview: the updater only runs inside the app";
      }
      return;
    }
    // Rust already showed the static splash. Load the second WebView once this frame is ready.
    afterPaint(() => void splashShown().catch(() => {}));
    void getVersion().then((v) => (version = v));
    void run();
  });

  async function run() {
    const startedAt = performance.now();
    let upToDate = false;
    let justUpdated: string | null = null;
    try {
      const result = await updater.checkForUpdate();
      upToDate = result.status === "upToDate";
      if (result.status === "justUpdated") justUpdated = result.current;
      if (result.status === "available") await applyUpdate(result.current, result.latest, result.asset);
    } catch (err) {
      showError(phase === "checking" ? "Couldn't check for updates" : "Update failed", err);
      await sleep(ERROR_HOLD_MS);
    }

    phase = "starting";
    title = "Starting…";
    detail = justUpdated ? `Updated to v${justUpdated}` : upToDate ? "You're on the latest version" : "";
    progress = 1;
    percent = null;
    transfer = "";
    rate = "";
    // Just updated: the previous version was on screen until now, so only long enough to read the line.
    if (justUpdated) await sleep(Math.max(JUST_UPDATED_MS - (performance.now() - startedAt), 0));
    // A failure here would leave "Starting…" on screen for good: it is shown, and tried twice more.
    for (let attempt = 1; ; attempt++) {
      try {
        await updater.finishStartup();
        return;
      } catch (err) {
        showError("Couldn't open MYLE", err);
        if (attempt === 3) {
          transfer = "Close this window and start MYLE again.";
          return;
        }
        transfer = "Trying again…";
        await sleep(ERROR_HOLD_MS);
      }
    }
  }

  // In a real update the app exits once the installer launches, so this only returns in demo mode.
  async function applyUpdate(current: string, latest: string, asset: UpdateAsset) {
    updateAttempted = true;
    phase = "downloading";
    title = "Downloading update";
    detail = `v${current} → v${latest}`;
    progress = asset.size ? 0 : null;
    percent = asset.size ? 0 : null;
    transfer = asset.size ? `0 B of ${formatBytes(asset.size)}` : "";
    await updater.installUpdate(asset, onDownloadEvent);
  }

  let sample = { at: 0, bytes: 0 };
  let speed = 0; // bytes per second, smoothed
  let lastMeta = 0;

  function onDownloadEvent(e: DownloadEvent) {
    switch (e.event) {
      case "started":
        sample = { at: performance.now(), bytes: 0 };
        speed = 0;
        lastMeta = 0;
        progress = e.data.total ? 0 : null;
        percent = e.data.total ? 0 : null;
        transfer = e.data.total ? "0 B of " + formatBytes(e.data.total) : "";
        break;
      case "progress":
        onProgress(e.data.downloaded, e.data.total);
        break;
      case "verifying":
        phase = "verifying";
        title = "Verifying update…";
        detail = "Checking its SHA-256 checksum";
        clearTransfer();
        break;
      case "installing":
        phase = "installing";
        title = "Installing update…";
        detail = "It opens again by itself when it's done";
        clearTransfer();
        break;
      case "authorizingPublisher":
        phase = "installing";
        title = "Waiting for administrator approval…";
        detail = "Windows needs to trust MYLE’s publisher on this PC.";
        clearTransfer();
        break;
      case "restarting":
        phase = "restarting";
        clearTransfer();
        title = "Restarting…";
        detail = e.data.version ? `Opening v${e.data.version}` : "Opening the new version";
        progress = 1;
        break;
    }
  }

  function onProgress(downloaded: number, total: number | null) {
    const now = performance.now();
    const elapsed = now - sample.at;
    if (elapsed >= SPEED_WINDOW_MS) {
      const current = ((downloaded - sample.bytes) * 1000) / elapsed;
      speed = speed ? speed * 0.65 + current * 0.35 : current;
      sample = { at: now, bytes: downloaded };
    }
    // The backend includes the manifest hint and withdraws it when stale.
    const size = total || null;
    progress = size ? Math.min(downloaded / size, 1) : null;
    total = size;

    // The bar and percentage follow every event; speed and bytes settle at a readable pace.
    percent = progress === null ? null : Math.floor(progress * 100);
    const finished = total !== null && downloaded >= total;
    if (now - lastMeta < META_EVERY_MS && !finished) return;
    lastMeta = now;
    transfer = total ? `${formatBytes(downloaded)} of ${formatBytes(total)}` : formatBytes(downloaded);
    rate =
      speed > 0
        ? [`${formatBytes(speed)}/s`, total && !finished ? timeLeft((total - downloaded) / speed) : ""]
            .filter(Boolean)
            .join(" · ")
        : "";
  }

  function timeLeft(seconds: number): string {
    if (seconds < 60) return `${Math.max(1, Math.ceil(seconds))}s left`;
    return `${Math.ceil(seconds / 60)} min left`;
  }

  function clearTransfer() {
    progress = null;
    percent = null;
    transfer = "";
    rate = "";
  }

  function showError(heading: string, err: unknown) {
    failedStep = currentStep;
    phase = "error";
    title = heading;
    detail = err instanceof Error ? err.message : String(err);
    clearTransfer();
    transfer = "Opening the app anyway…";
  }
</script>

<main class="splash" data-phase={phase} data-tauri-drag-region>
  <div class="ambient" aria-hidden="true"></div>
  <div class="grain" aria-hidden="true"></div>

  <header class="brand">
    <span class="wordmark">MYLE</span>
    {#if version}<span class="version"><span class="dot" aria-hidden="true"></span>v{version}</span>{/if}
  </header>

  <SplashLogo {phase} />

  <section class="status" aria-label="Startup status">
    <div class="summary">
      <div class="message" role="status" aria-atomic="true">
        {#key `${title}\n${detail}`}
          <div class="copy" in:textIn out:textOut>
            <h1>{title}</h1>
            {#if detail}<p class="detail">{detail}</p>{/if}
          </div>
        {/key}
        {#if phase === "error" && transfer}
          <p class="recovery">{transfer}</p>
        {/if}
      </div>
      {#if percent !== null}<span class="percent" aria-hidden="true">{percent}<small>%</small></span>{/if}
    </div>

    {#if phase !== "error"}
      <div
        class="bar"
        class:indeterminate={progress === null}
        class:live={phase === "downloading"}
        class:complete={opening}
        style:--progress={progress ?? 0}
      >
        <div class="track" role="progressbar" aria-label={title} aria-valuenow={opening ? 100 : (percent ?? undefined)}>
          <div class="fill"><i class="wave"></i></div>
          <div class="sweep"></div>
        </div>
        <div class="tip-rail" aria-hidden="true"><i class="tip"></i></div>
      </div>
    {/if}

    {#if phase === "downloading"}
      <div class="transfer">
        <span>{transfer}</span>
        <span>{rate}</span>
      </div>
    {/if}
  </section>

  <ol class="steps" aria-label="Startup stages">
    {#each steps as step, index (step)}
      {@const state = step === failedStep ? "failed"
        : index === stepIndex ? "current"
        : index > stepIndex ? "pending"
        : step === "Update" && !updateAttempted ? "skipped" : "complete"}
      <!-- How far the line into this step has filled; Update → Open follows the update's own progress. -->
      {@const link = index === 0 ? 0
        : index <= stepIndex ? 1
        : index !== 2 || currentStep !== "Update" || phase === "error" ? 0
        : phase === "downloading" ? (progress ?? 0) * 0.7
        : phase === "verifying" ? 0.8 : 0.9}
      <li data-step={state} aria-current={index === stepIndex ? "step" : undefined} style:--link={link}>
        <span class="node" aria-hidden="true">
          <i class="pulse"></i>
          <svg viewBox="0 0 16 16">
            <path class="tick" pathLength="1" d="M4.4 8.4l2.4 2.4 4.9-5.2" />
            <path class="dash" pathLength="1" d="M5.5 8h5" />
            <path class="cross" pathLength="1" d="M5.8 5.8l4.4 4.4M10.2 5.8l-4.4 4.4" />
          </svg>
        </span>
        <span class="label">{step}</span>
        {#if state === "skipped"}<span class="sr-only"> skipped</span>{/if}
        {#if state === "failed" && index !== stepIndex}<span class="sr-only"> failed</span>{/if}
      </li>
    {/each}
  </ol>
</main>

<style>
  /* Registered so phase changes cross-fade the colour instead of snapping. */
  @property --signal {
    syntax: "<color>";
    inherits: true;
    initial-value: #7dd3fc;
  }

  .splash {
    --base: var(--splash-base, #080b12);
    --ink: var(--splash-ink, #eef5ff);
    --muted: var(--splash-muted, #9aa9bf);
    --dim: var(--splash-dim, #5b6880);
    --line: rgb(148 170 210 / 0.12);
    --done: var(--good, #7ee8c0);
    --error: var(--bad, #ff9c74);
    --signal: var(--splash-signal, #7dd3fc); /* checking */
    --glow: var(--splash-glow, 0.85);

    position: relative;
    isolation: isolate;
    overflow: hidden;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto auto;
    width: 100%;
    height: 100dvh;
    min-height: 300px;
    padding: 16px clamp(15px, 6vw, 22px) 14px;
    background: radial-gradient(120% 70% at 50% -10%, var(--splash-top, #111a2c), transparent 62%), var(--base);
    color: var(--ink);
    font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
    font-variant-numeric: tabular-nums;
    transition: --signal 700ms var(--ease-out);
  }

  .splash[data-phase="downloading"] { --signal: var(--info, #6ee7b7); }
  .splash[data-phase="verifying"] { --signal: var(--splash-signal, #c4b5fd); }
  .splash[data-phase="installing"] { --signal: var(--splash-signal, #5eead4); }
  .splash:is([data-phase="restarting"], [data-phase="starting"]) { --signal: var(--good, #b6f7dc); }
  .splash[data-phase="error"] { --signal: var(--error); }

  /* Tauri starts dragging when the pointer targets the drag region itself. */
  .splash > * { pointer-events: none; }

  /* 1px frame with a brighter top edge, above everything. */
  .splash::after {
    position: absolute;
    inset: 0;
    z-index: 3;
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.09), inset 0 0 0 1px rgb(148 170 210 / 0.16);
    pointer-events: none;
    content: "";
  }

  /* ── Atmosphere ── */
  .ambient {
    position: absolute;
    inset: -25% -40%;
    z-index: -2;
    background:
      radial-gradient(34% 30% at 50% 42%, color-mix(in srgb, var(--signal) 26%, transparent), transparent 72%),
      radial-gradient(60% 46% at 50% 44%, color-mix(in srgb, var(--signal) 9%, transparent), transparent 76%);
    opacity: var(--glow);
    transition: opacity 700ms var(--ease-out);
  }

  .splash:is([data-phase="restarting"], [data-phase="starting"]) .ambient { opacity: 1; }
  .splash[data-phase="error"] .ambient { opacity: 0.7; }

  /* Static film grain: rasterised once, never animated. */
  .grain {
    position: absolute;
    inset: 0;
    z-index: -1;
    background: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='140' height='140'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.85' numOctaves='2' stitchTiles='stitch'/%3E%3CfeColorMatrix values='0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 .6 0'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E");
    opacity: 0.045;
  }

  /* ── Header ── */
  .brand {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 26px;
    gap: 8px;
  }

  .wordmark {
    font: 19px/1 var(--font-titlebar);
    letter-spacing: 0.01em;
    text-shadow: 0 0 18px color-mix(in srgb, var(--signal) 28%, transparent);
  }

  .version {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 20px;
    padding: 0 8px 0 7px;
    border-radius: 999px;
    background: rgb(255 255 255 / 0.035);
    box-shadow: inset 0 0 0 1px rgb(255 255 255 / 0.08), inset 0 1px 0 rgb(255 255 255 / 0.06);
    color: var(--muted);
    font-size: 10.5px;
    font-weight: 500;
    letter-spacing: 0.01em;
  }

  .dot {
    position: relative;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--signal);
    box-shadow: 0 0 6px var(--signal);
  }

  .dot::after {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    background: var(--signal);
    opacity: 0;
    content: "";
  }

  /* ── Status ── */
  .status {
    display: grid;
    grid-template-rows: minmax(46px, auto) 4px 16px;
    gap: 7px;
    align-content: start;
    min-width: 0;
  }

  .summary {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }

  /* The outgoing and incoming copy share one cell while they cross-fade. */
  .message {
    display: grid;
    min-width: 0;
  }

  .copy {
    grid-area: 1 / 1;
    min-width: 0;
  }

  .recovery { grid-row: 2; }

  h1 {
    display: block;
    margin: 0;
    background: none;
    color: var(--ink);
    -webkit-text-fill-color: currentColor;
    filter: none;
    font: 640 clamp(16px, 6vw, 19px)/1.25 "Segoe UI Variable Display", "Segoe UI", sans-serif;
    letter-spacing: -0.03em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .detail,
  .recovery {
    margin: 3px 0 0;
    color: var(--muted);
    font-size: 11px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  [data-phase="error"] .status { grid-template-rows: minmax(79px, auto); }
  [data-phase="error"] h1 { color: var(--error); }

  [data-phase="error"] .detail {
    display: -webkit-box;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  .recovery { color: var(--ink); }

  .percent {
    flex: none;
    color: var(--signal);
    font: 650 18px/1.25 "Segoe UI Variable Display", "Segoe UI", sans-serif;
    letter-spacing: -0.02em;
  }

  .percent small {
    margin-left: 1px;
    color: color-mix(in srgb, var(--signal) 60%, var(--muted));
    font-size: 11px;
    font-weight: 600;
  }

  /* ── Progress ── */
  .bar {
    position: relative;
    height: 4px;
  }

  .track {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: 4px;
    background: rgb(148 170 210 / 0.12);
    box-shadow: inset 0 1px 1px rgb(0 0 0 / 0.35);
  }

  .fill {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: inherit;
    background: linear-gradient(90deg, color-mix(in srgb, var(--signal) 45%, #3b5bdb), var(--signal) 85%, color-mix(in srgb, var(--signal) 55%, #fff));
    transform: scaleX(var(--progress));
    transform-origin: left;
    will-change: transform;
  }

  /* Shimmer wave inside the fill; it scales with it, so it always crosses the filled part. */
  .wave {
    position: absolute;
    inset: 0 auto 0 0;
    width: 45%;
    background: linear-gradient(90deg, transparent, rgb(255 255 255 / 0.55), transparent);
    opacity: 0;
  }

  .live .wave { opacity: 1; }

  .sweep {
    position: absolute;
    inset: 0 auto 0 0;
    width: 38%;
    border-radius: inherit;
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--signal) 70%, transparent) 40%, var(--signal) 75%, transparent);
    opacity: 0;
    transform: translateX(-100%);
  }

  .indeterminate .fill { opacity: 0; }
  .indeterminate .sweep { opacity: 1; }

  /* The glowing tip rides a full-width rail, so translateX(%) is a share of the track. */
  .tip-rail {
    position: absolute;
    inset: 0;
    transform: translateX(calc((var(--progress) - 1) * 100%));
    opacity: 0;
    will-change: transform;
  }

  .live .tip-rail { opacity: 1; }

  .tip {
    position: absolute;
    top: 50%;
    right: -9px;
    width: 18px;
    height: 12px;
    margin-top: -6px;
    border-radius: 50%;
    background: radial-gradient(closest-side, #fff, color-mix(in srgb, var(--signal) 85%, transparent) 40%, transparent);
  }

  .transfer {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    color: var(--muted);
    font-size: 10.5px;
    line-height: 16px;
  }

  .transfer span:last-child {
    color: var(--dim);
    text-align: right;
  }

  /* ── Steps ── */
  .steps {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    list-style: none;
    margin: 10px 0 0;
    padding: 12px 0 0;
    border-top: 1px solid var(--line);
  }

  .steps li {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 5px;
    color: var(--dim);
    font-size: 10.5px;
    font-weight: 500;
    line-height: 1.2;
    transition: color 320ms var(--ease-out);
  }

  /* Connector from the previous node: a hairline track and a fill that grows left to right. */
  .steps li + li::before,
  .steps li + li::after {
    position: absolute;
    top: 8.5px;
    right: calc(50% + 13px);
    left: calc(-50% + 13px);
    height: 1px;
    content: "";
  }

  .steps li + li::before { background: rgb(148 170 210 / 0.16); }

  .steps li + li::after {
    background: linear-gradient(90deg, var(--done), var(--signal));
    box-shadow: 0 0 6px color-mix(in srgb, var(--signal) 50%, transparent);
    transform: scaleX(var(--link));
    transform-origin: left;
  }

  .node {
    position: relative;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
  }

  /* Ring and disc are separate layers that only scale and fade. */
  .node::before,
  .node::after,
  .pulse {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    content: "";
  }

  .node::before {
    box-shadow: inset 0 0 0 1.5px #4a5872;
    transform: scale(0.6);
  }

  .node::after {
    background: var(--signal);
    transform: scale(0);
  }

  .pulse {
    box-shadow: 0 0 0 1.5px var(--signal);
    opacity: 0;
  }

  .node svg {
    position: relative;
    z-index: 1;
    width: 12px;
    height: 12px;
    fill: none;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .node path {
    stroke-dasharray: 1;
    stroke-dashoffset: 1;
  }

  .tick { stroke: #062a1e; }
  .dash { stroke: var(--muted); }
  .cross { stroke: #2b0f05; }

  [data-step="current"] { color: var(--ink); }
  [data-step="current"] .node::before { box-shadow: inset 0 0 0 1.5px var(--signal); transform: none; }
  [data-step="current"] .node::after { transform: scale(0.4); box-shadow: 0 0 8px var(--signal); }

  [data-step="complete"] { color: var(--muted); }
  [data-step="complete"] .node::after { background: var(--done); transform: none; }
  [data-step="complete"] .tick { stroke-dashoffset: 0; }

  [data-step="skipped"] .node::before { box-shadow: inset 0 0 0 1px #3c475c; transform: none; }
  [data-step="skipped"] .dash { stroke-dashoffset: 0; }

  [data-step="failed"] { color: var(--error); }
  [data-step="failed"] .node::after { background: var(--error); transform: none; }
  [data-step="failed"] .cross { stroke-dashoffset: 0; }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  @media (max-height: 340px) {
    .splash { padding-top: 12px; }
  }

  /* ── Motion ── */
  @media (prefers-reduced-motion: no-preference) {
    .brand { animation: rise 420ms var(--ease-out) both; }
    .status { animation: rise 460ms var(--ease-out) 110ms both; }
    .steps { animation: rise 460ms var(--ease-out) 170ms both; }
    .ambient { animation: drift 7s var(--ease-in-out) infinite alternate; }

    .splash:not([data-phase="error"], [data-phase="starting"], [data-phase="restarting"]) .dot::after {
      animation: ping 1.8s var(--ease-out) infinite;
    }

    .fill,
    .tip-rail { transition: transform 200ms linear, opacity 240ms var(--ease-out); }
    .complete .fill { transition-duration: 560ms; transition-timing-function: var(--ease-out); }
    .sweep { transition: opacity 240ms var(--ease-out); }
    .indeterminate .sweep { animation: sweep 1.4s var(--ease-in-out) infinite; }
    .live .wave { animation: wave 1.6s var(--ease-in-out) infinite; }
    .complete .wave { opacity: 1; animation: wave 700ms var(--ease-out) both; }
    .tip { animation: flicker 1.2s var(--ease-in-out) infinite alternate; }

    .steps li + li::after { transition: transform 640ms var(--ease-out); }
    .node::before,
    .node::after { transition: transform 420ms var(--ease-out), opacity 300ms var(--ease-out); }
    [data-step="complete"] .node::after { transition-timing-function: cubic-bezier(0.34, 1.56, 0.64, 1); }
    .node path { transition: stroke-dashoffset 380ms var(--ease-out) 140ms; }
    [data-step="current"] .pulse { animation: pulse 1.9s var(--ease-out) infinite; }
    [data-step="failed"] .node { animation: shake 360ms var(--ease-out) both; }
  }

  @keyframes rise {
    from { opacity: 0; transform: translateY(6px); }
  }

  @keyframes drift {
    from { transform: scale(0.96) translateY(4px); }
    to { transform: scale(1.04) translateY(-4px); }
  }

  @keyframes ping {
    from { opacity: 0.6; transform: scale(1); }
    to { opacity: 0; transform: scale(2.8); }
  }

  @keyframes sweep {
    from { transform: translateX(-100%); }
    to { transform: translateX(270%); }
  }

  @keyframes wave {
    from { transform: translateX(-100%); }
    to { transform: translateX(225%); }
  }

  @keyframes flicker {
    from { opacity: 0.7; transform: scale(0.9); }
    to { opacity: 1; transform: scale(1.1); }
  }

  @keyframes pulse {
    from { opacity: 0.6; transform: scale(1); }
    to { opacity: 0; transform: scale(2); }
  }

  @keyframes shake {
    25% { transform: translateX(-2px); }
    50% { transform: translateX(2px); }
    75% { transform: translateX(-1px); }
  }
</style>
