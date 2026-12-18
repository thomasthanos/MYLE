<script module lang="ts">
  export type SplashPhase = "checking" | "downloading" | "verifying" | "installing" | "restarting" | "starting" | "error";
  type VisualPhase = SplashPhase | "awaiting-choice" | "removing" | "removed";
</script>

<script lang="ts">
  import CoderScene from "./CoderScene.svelte";

  let { phase }: { phase: VisualPhase } = $props();
  const settled = $derived(phase === "restarting" || phase === "starting" || phase === "removed");
  /** Work is moving bytes or files: the fast ring joins the slow one. */
  const busy = $derived(phase === "downloading" || phase === "removing" || phase === "installing");

  /** Icon size in px; the ring, glass and burst are laid out around it. */
  const SIZE = 118;
</script>

<!--
  Everything here moves through transform and opacity only, so the compositor keeps it at 60fps
  while the main window's page loads behind the splash. Colour comes from the parent's --signal.
-->
<div class="visual" data-phase={phase} class:settled class:busy aria-hidden="true" style:--mark="{SIZE}px">
  <div class="orbital">
    <div class="halo"></div>

    <!-- Hairline track + two conic sweeps (slow always, fast while busy), cross-faded rather than re-timed so the angle never jumps. -->
    <div class="track"></div>
    <div class="ring slow"></div>
    <div class="ring fast"></div>

    <div class="float">
      <div class="mark">
        <CoderScene size={SIZE} paused={settled || phase === "error"} />
        <div class="glass"><i></i></div>
      </div>
    </div>

    {#if phase === "verifying"}<div class="scan"></div>{/if}
    {#if phase === "installing" || phase === "removing"}<div class="ripple"></div>{/if}
    {#if settled}
      <div class="burst"></div>
      <div class="burst late"></div>
    {/if}
  </div>
</div>

<style>
  .visual {
    position: relative;
    display: grid;
    place-items: center;
    min-height: 0;
    isolation: isolate;
  }

  .orbital {
    position: relative;
    display: grid;
    place-items: center;
    width: 158px;
    height: 158px;
  }

  .orbital > *, .float { grid-area: 1 / 1; }

  .halo,
  .track,
  .ring,
  .ripple,
  .burst {
    position: absolute;
    border-radius: 50%;
    pointer-events: none;
  }

  /* Light pooled behind the icon; breathes with the float. */
  .halo {
    inset: -30px;
    background: radial-gradient(closest-side, color-mix(in srgb, var(--signal) 30%, transparent), color-mix(in srgb, var(--signal) 8%, transparent) 55%, transparent);
    opacity: 0.8;
    transition: opacity 600ms var(--ease-out);
  }

  .settled .halo { opacity: 1; }
  [data-phase="error"] .halo { opacity: 0.55; }

  .track {
    inset: 0;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--signal) 16%, transparent);
    transition: box-shadow 600ms var(--ease-out);
  }

  .settled .track { box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--signal) 55%, transparent); }

  /* A conic sweep cut to a 1.5px ring by a radial mask. The layer rotates as a whole. */
  .ring {
    inset: -0.5px;
    background: conic-gradient(
      from 0deg,
      transparent 0 52%,
      color-mix(in srgb, var(--signal) 20%, transparent) 70%,
      var(--signal) 94%,
      #fff 98.5%,
      transparent 99%
    );
    -webkit-mask: radial-gradient(closest-side, transparent calc(100% - 2px), #000 calc(100% - 1.5px));
    mask: radial-gradient(closest-side, transparent calc(100% - 2px), #000 calc(100% - 1.5px));
    transition: opacity 500ms var(--ease-out);
    will-change: transform;
  }

  .ring.fast { opacity: 0; inset: 6px; }
  .busy .ring.fast { opacity: 0.75; }
  .settled .ring,
  [data-phase="error"] .ring { opacity: 0; }

  .float { position: relative; }

  .mark {
    position: relative;
    width: var(--mark);
    height: var(--mark);
    filter: drop-shadow(0 14px 22px rgb(0 0 0 / 0.55));
  }

  /* Glass light sweep, clipped to the icon's tile (64..960 of 1024, radius 220). */
  .glass {
    position: absolute;
    inset: calc(var(--mark) * 64 / 1024);
    overflow: hidden;
    border-radius: calc(var(--mark) * 220 / 1024);
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.14), inset 0 0 0 1px rgb(255 255 255 / 0.05);
    pointer-events: none;
  }

  .glass i {
    position: absolute;
    inset: -20% auto -20% 0;
    width: 46%;
    background: linear-gradient(100deg, transparent 20%, rgb(255 255 255 / 0.16) 48%, rgb(255 255 255 / 0.05) 58%, transparent 80%);
    transform: translateX(-120%) skewX(-12deg);
    opacity: 0;
  }

  .scan {
    position: absolute;
    top: 50%;
    width: 78%;
    height: 2px;
    border-radius: 2px;
    background: linear-gradient(90deg, transparent, var(--signal), transparent);
    box-shadow: 0 0 14px color-mix(in srgb, var(--signal) 75%, transparent);
  }

  .ripple,
  .burst {
    inset: 0;
    box-shadow: inset 0 0 0 1.5px var(--signal), 0 0 18px -4px var(--signal);
    opacity: 0;
  }

  @media (max-height: 340px) {
    .orbital { scale: 0.76; }
  }

  @media (prefers-reduced-motion: no-preference) {
    .orbital { animation: enter 620ms var(--ease-out) both; }
    .halo { animation: illuminate 700ms var(--ease-out) both, breathe 4.8s var(--ease-in-out) 700ms infinite alternate; }
    .ring.slow { animation: spin 3.6s linear infinite; }
    .ring.fast { animation: spin 1.35s linear infinite reverse; }
    .float { animation: float 5.6s var(--ease-in-out) 600ms infinite alternate; }
    .glass i { animation: sheen 5.2s var(--ease-in-out) 900ms infinite; }

    [data-phase="verifying"] .scan { animation: scan 900ms var(--ease-in-out) infinite; }
    .ripple { animation: ripple 1.7s var(--ease-out) infinite; }

    /* Completion: two rings burst out, the icon lifts once and settles. */
    .burst { animation: burst 820ms var(--ease-out) both; }
    .burst.late { animation-delay: 160ms; }
    .settled .mark { animation: ready 520ms var(--ease-out) both; }
    .settled .glass i { animation: sheen 900ms var(--ease-out) 80ms both; }
  }

  @keyframes enter {
    from { opacity: 0; transform: scale(0.88); }
  }

  @keyframes illuminate {
    from { opacity: 0; transform: scale(0.7); }
  }

  @keyframes breathe {
    from { transform: scale(0.95); }
    to { transform: scale(1.05); }
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  @keyframes float {
    from { transform: translateY(2px); }
    to { transform: translateY(-3px); }
  }

  @keyframes sheen {
    0% { opacity: 0; transform: translateX(-120%) skewX(-12deg); }
    8% { opacity: 1; }
    30% { opacity: 1; transform: translateX(260%) skewX(-12deg); }
    31%, 100% { opacity: 0; transform: translateX(260%) skewX(-12deg); }
  }

  @keyframes scan {
    0% { opacity: 0; transform: translateY(-54px); }
    24%, 76% { opacity: 0.9; }
    100% { opacity: 0; transform: translateY(54px); }
  }

  @keyframes ripple {
    from { opacity: 0.6; transform: scale(0.92); }
    to { opacity: 0; transform: scale(1.28); }
  }

  @keyframes burst {
    from { opacity: 0.9; transform: scale(0.86); }
    to { opacity: 0; transform: scale(1.42); }
  }

  @keyframes ready {
    45% { transform: translateY(-4px) scale(1.06); }
  }
</style>
