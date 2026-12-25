<script lang="ts">
  import { untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Radar from "@lucide/svelte/icons/radar";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import { formatSize } from "./api";
  import { stopCleanAudio } from "./clean-sound";
  import { cleanerState, type CelebrationSummary } from "./state.svelte";

  let { summary, onclose, onscan }: {
    summary: CelebrationSummary | null;
    onclose: () => void;
    onscan: () => void;
  } = $props();

  let heading = $state<HTMLHeadingElement>();
  const titleId = $props.id();
  const progress = $derived(cleanerState.progress);
  const percent = $derived(Math.round(cleanerState.barPercent * 100));
  const title = $derived(!summary ? "Cleaning" : summary.freed === 0 ? "Nothing was freed" : "All clean");
  const detail = $derived(cleanerState.settling ? "Looking at what is left" : progress?.current || "Finishing");

  function attachToPanel(node: HTMLElement) {
    // Mount beside the shell scroller so the overlay stays inside its visible frame at any scroll position.
    const panel = node.closest("main");
    if (!panel) return;
    panel.append(node);
    return () => node.remove();
  }

  $effect(() => {
    const result = summary;
    if (result) untrack(() => cleanerState.presentResult(result));
    return stopCleanAudio;
  });

  $effect(() => {
    // Announce the new heading when the cleanup starts and again when the result appears.
    if (title) heading?.focus({ preventScroll: true });
  });

  function onKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    event.preventDefault();
    if (summary) onclose();
  }
</script>

<div class="layer" {@attach attachToPanel}>
  <dialog open class="glass glass--3" aria-labelledby={titleId} onkeydown={onKeydown}>
    <div class="body">
      <header>
        <h2 id={titleId} bind:this={heading} tabindex="-1">{title}</h2>
        <button class="icon-btn" type="button" aria-label="Cleanup sound" aria-pressed={cleanerState.soundEnabled} title={cleanerState.soundEnabled ? "Sound is on" : "Sound is off"} onclick={() => cleanerState.toggleSound()}>
          {#if cleanerState.soundEnabled}<Volume2 size={16} />{:else}<VolumeX size={16} />{/if}
        </button>
      </header>

      <div class="instrument" class:completed={!!summary} class:success={(summary?.freed ?? 0) > 0}>
        <div class="readout">
          <div class="radar" aria-hidden="true">
            <span class="meter" style:--cleaner-reading="{summary ? 100 : percent}%"></span>
            {#if !summary}<span class="sweep"></span>{/if}
            <span class="radar-icon">
              {#if summary?.freed}<Check size={24} strokeWidth={1.7} />
              {:else if summary}<HardDrive size={21} strokeWidth={1.6} />
              {:else}<Radar size={22} strokeWidth={1.5} />{/if}
            </span>
          </div>
          <div class="readout-content">
            {#if summary}
              <span class="readout-label">Space freed</span>
              <strong class="reading">{formatSize(summary.freed)}</strong>
            {:else}
              <p class="readout-label" role="status">{detail}</p>
              <div class="progress">
                <strong class="reading" role="progressbar" aria-label="Cleanup progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>{percent}%</strong>
                {#if progress}<span class="step">Step {progress.step} of {progress.total}</span>{/if}
              </div>
            {/if}
          </div>
        </div>

        {#if summary && (summary.remaining > 0 || summary.skipped > 0)}
          <dl class="totals">
            {#if summary.remaining > 0}
              <div><dt>Still there</dt><dd>{formatSize(summary.remaining)}</dd></div>
            {/if}
            {#if summary.skipped > 0}
              <div><dt>{summary.skipped === 1 ? "File left" : "Files left"}</dt><dd>{summary.skipped.toLocaleString("en-US")}</dd></div>
            {/if}
          </dl>
        {/if}
      </div>

      {#if summary}
        {#if summary.systemNote}
          <p class="notice"><ShieldCheck size={14} /> {summary.systemNote}</p>
        {/if}

        {#if summary.items.length}
          <Disclosure title="What was freed">
            <ul>
              {#each summary.items as item (item.id)}
                <li>
                  <div class="category-result"><span>{item.title}</span><strong>{formatSize(item.freed)}</strong></div>
                  {#if item.remaining || item.inUse || item.otherSkipped || item.systemFoldersSkipped}
                    <div class="category-notes">
                      {#if item.remaining > 0}<span>{formatSize(item.remaining)} still there</span>{/if}
                      {#if item.closeFirst.length}
                        <span class="in-use"><LockKeyhole size={13} /> Close {item.closeFirst.join(", ")} and clean again</span>
                      {:else if item.inUse > 0}
                        <span class="in-use"><LockKeyhole size={13} />
                          {item.inUse.toLocaleString()} {item.inUse === 1 ? "file" : "files"} in use{item.inUseBytes > 0 && item.inUseBytes !== item.remaining ? ` (${formatSize(item.inUseBytes)})` : ""}
                        </span>
                      {/if}
                      {#if item.otherSkipped > 0}
                        <span>{item.otherSkipped.toLocaleString()} {item.otherSkipped === 1 ? "other item" : "other items"} could not be removed</span>
                      {:else if item.remaining > item.inUseBytes && !item.systemFoldersSkipped}
                        <span>Windows did not say why the rest stayed</span>
                      {/if}
                      {#if item.systemFoldersSkipped}<span>Without the system folders</span>{/if}
                    </div>
                  {/if}
                </li>
              {/each}
            </ul>
          </Disclosure>
        {/if}
      {/if}
    </div>

    {#if summary}
      <div class="actions">
        <button class="btn" type="button" onclick={onscan}>Scan again</button>
        <button class="btn primary" type="button" onclick={onclose}>Done</button>
      </div>
    {/if}
  </dialog>
</div>

<style>
  @property --cleaner-reading {
    syntax: "<percentage>";
    inherits: false;
    initial-value: 0%;
  }

  .layer { position: fixed; z-index: 3; inset: 0; display: grid; place-items: center; grid-template-rows: minmax(0, 1fr); padding: 20px; background: var(--scrim); }

  :global(main) > .layer { position: absolute; border-radius: inherit; }

  dialog { position: relative; display: flex; flex-direction: column; width: min(100%, 460px); max-width: none; max-height: 100%; margin: 0; padding: 0; overflow: hidden; color: var(--text-1); font-size: var(--fs-md); animation: appear 140ms var(--ease-out) both; }

  .body { display: grid; grid-auto-rows: max-content; gap: 12px; min-height: 0; padding: 14px 20px 18px; overflow: auto; overscroll-behavior: contain; }

  header { display: flex; align-items: center; gap: 9px; margin-right: -8px; }

  h2 { flex: 1; font-size: var(--fs-xl); overflow-wrap: anywhere; }

  h2:focus { outline: none; }

  .instrument { --signal: var(--accent-rgb); overflow: hidden; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .completed { --signal: 170 170 178; }

  .success { --signal: 116 209 154; }

  .readout { position: relative; isolation: isolate; display: flex; align-items: center; gap: 18px; min-width: 0; padding: 14px 18px; overflow: hidden; background: radial-gradient(ellipse at left center, rgb(var(--signal) / 0.09), transparent 73%); }

  .readout::before {
    content: "";
    position: absolute;
    z-index: -1;
    inset: 0;
    background: radial-gradient(circle, rgb(var(--signal) / 0.25) 1px, transparent 1.2px) 0 0 / 9px 9px;
    mask-image: linear-gradient(90deg, #000, transparent 85%);
    opacity: 0.5;
  }
  .readout::after {
    content: "";
    position: absolute;
    z-index: -1;
    inset: 0;
    background: linear-gradient(105deg, transparent 28%, rgb(var(--signal) / 0.21) 50%, transparent 66%);
    opacity: 0;
  }
  .instrument:not(.completed) .readout::after { animation: scan-pass 3.5s linear infinite; }
  .success .readout::after {
    animation: signal-pass 820ms var(--ease-out) both;
  }
  .radar {
    position: relative;
    isolation: isolate;
    display: grid;
    place-items: center;
    flex: none;
    width: 74px;
    height: 74px;
    border-radius: 50%;
    color: rgb(var(--signal));
    background: repeating-radial-gradient(circle closest-side, transparent 0 31%, rgb(var(--signal) / 0.15) 33% 35%, transparent 37% 45%);
  }
  .meter, .sweep {
    position: absolute;
    inset: 0;
    border-radius: 50%;
  }
  .meter {
    padding: 2.5px;
    background: conic-gradient(rgb(var(--signal)) var(--cleaner-reading), rgb(var(--signal) / 0.22) 0);
    mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0);
    mask-composite: exclude;
    transition: --cleaner-reading 360ms var(--ease-out);
  }
  .sweep {
    inset: 9%;
    background: conic-gradient(transparent 72%, rgb(var(--signal) / 0.44) 100%);
    animation: sweep 1.7s linear infinite;
  }
  .radar-icon {
    z-index: 1;
    display: grid;
    place-items: center;
    width: 56%;
    height: 56%;
    border: 1px solid rgb(var(--signal) / 0.29);
    border-radius: 50%;
    background: color-mix(in srgb, rgb(var(--signal)) 10%, var(--well));
  }
  .radar-icon :global(svg) { width: 65%; height: 65%; }
  .success .radar::after {
    content: "";
    position: absolute;
    inset: 9%;
    border: 1px solid rgb(var(--signal) / 0.72);
    border-radius: 50%;
    animation: ripple 680ms var(--ease-out) both;
  }
  .success .radar-icon :global(svg) { animation: settle 320ms var(--ease-out) both; }
  .readout-content { min-width: 0; }

  .readout-label { display: block; color: var(--text-2); overflow-wrap: anywhere; }

  .reading { display: block; font-size: 32px; line-height: 1.1; font-variant-numeric: tabular-nums; }

  .progress { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 10px; }

  .step,
  dt,
  .notice,
  .category-notes { color: var(--text-3); font-size: var(--fs-sm); }

  .step { font-variant-numeric: tabular-nums; }

  .totals { display: flex; flex-wrap: wrap; margin: 0; border-top: 1px solid var(--line); }

  .totals > div { flex: 1 1 106px; display: flex; flex-wrap: wrap; align-items: baseline; justify-content: space-between; gap: 0 8px; padding: 8px 18px; }

  .totals > div + div { border-inline-start: 1px solid var(--line); }

  dd,
  li strong { flex: none; margin: 0; font-weight: 700; font-variant-numeric: tabular-nums; }

  .notice { display: flex; align-items: flex-start; gap: 9px; }

  .notice :global(svg) { flex: none; margin-top: 1px; color: var(--warn); }

  ul { margin: 0; padding: 0 8px 0 29px; list-style: none; }

  li { padding: 7px 0; }

  li + li { border-top: 1px solid var(--line); }

  .category-result { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; }

  .category-result span { min-width: 0; overflow-wrap: anywhere; }

  .category-notes { display: flex; flex-wrap: wrap; gap: 2px 12px; }

  .in-use { display: inline-flex; align-items: center; gap: 5px; color: var(--warn); }

  .in-use :global(svg) { flex: none; }

  .actions { display: flex; flex-wrap: wrap; justify-content: end; gap: 8px; padding: 12px 20px 16px; border-top: 1px solid var(--line); }

  @keyframes appear { from { opacity: 0; transform: translateY(3px); } }
  @keyframes sweep { to { transform: rotate(1turn); } }
  @keyframes ripple { from { opacity: 0.85; transform: scale(0.75); } to { opacity: 0; transform: scale(1.9); } }
  @keyframes scan-pass {
    0% { opacity: 0; transform: translateX(-90%); }
    20% { opacity: 0.46; }
    72%, 100% { opacity: 0; transform: translateX(85%); }
  }
  @keyframes signal-pass { from { opacity: 0.8; transform: translateX(-80%); } to { opacity: 0; transform: translateX(80%); } }
  @keyframes settle { from { opacity: 0.5; transform: scale(0.78); } }
  @media (prefers-reduced-motion: reduce) {
    dialog, .sweep, .success .radar-icon :global(svg) { animation: none; }
    .sweep, .readout::after, .success .radar::after { display: none; }
    .instrument, .meter { transition: none; }
  }
</style>

