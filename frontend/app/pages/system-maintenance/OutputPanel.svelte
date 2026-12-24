<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Copy from "@lucide/svelte/icons/copy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import SquareStop from "@lucide/svelte/icons/square-stop";
  import Terminal from "@lucide/svelte/icons/terminal";
  import X from "@lucide/svelte/icons/x";
  import { toast } from "../../../lib/toast.svelte";
  import type { MaintenanceCard } from "./api";
  import { maintenanceState as s } from "./state.svelte";
  import { outputText, scanProgress } from "./output";

  let { card }: { card: MaintenanceCard } = $props();

  const buffer = $derived(s.consoles[card.id]);
  const lines = $derived(buffer?.lines ?? []);
  const text = $derived(outputText(lines));
  const progress = $derived.by(() => {
    for (let i = lines.length - 1; i >= 0; i--) {
      const value = scanProgress(lines[i]);
      if (value) return value;
    }
    return null;
  });
  const open = $derived(buffer?.open ?? false);
  const active = $derived(card.actions.find((a) => s.isRunning(a.id)));
  const status = $derived(s.statusOf(card));

  let box = $state<HTMLDivElement>();
  let pinned = $state(true);

  function onScroll() {
    if (!box) return;
    // A little slack: the scroll position rarely lands exactly at the end.
    pinned = box.scrollHeight - box.scrollTop - box.clientHeight < 24;
  }

  // Runs after the new lines are in the DOM.
  $effect(() => {
    void text;
    if (box && pinned) box.scrollTop = box.scrollHeight;
  });

  function jump() {
    pinned = true;
    if (box) box.scrollTop = box.scrollHeight;
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      toast.success("Output copied.");
    } catch {
      toast.error("Could not copy the output.");
    }
  }
</script>

<section class="console" class:expanded={open} aria-label="Output">
  <div class="bar">
    <span class="state {status.state}" role="status" aria-live="polite">
      {#if active}<LoaderCircle size={14} class="spin" />
      {:else if status.state === "completed"}<CircleCheck size={14} />
      {:else if status.state === "ready"}<Terminal size={14} />
      {:else}<CircleAlert size={14} />{/if}
      <span class="label">{status.state === "ready" ? card.title : status.label}</span>
    </span>
    {#if progress && active}<strong class="percent">{progress.percent}%</strong>{/if}
    <span class="buttons">
      {#if active?.cancellable}
        <button class="btn small danger" disabled={s.stopping} onclick={() => s.cancel(card, active)}>
          <SquareStop size={13} />
          {s.stopping ? "Stopping…" : "Stop"}
        </button>
      {:else if !active && lines.length}
        <button class="btn small ghost" onclick={copy}><Copy size={13} /> Copy</button>
      {/if}
      <button class="icon-btn" aria-label={open ? "Hide output" : "Show output"} title={open ? "Hide output" : "Show output"} aria-expanded={open} onclick={() => s.toggleConsole(card.id)}>
        <ChevronDown size={15} class={open ? undefined : "flip"} />
      </button>
      {#if !active}
        <button class="icon-btn" aria-label="Close" title="Close" onclick={() => s.closePanel()}><X size={15} /></button>
      {/if}
    </span>
  </div>
  {#if progress && active}
    <progress max="100" value={progress.percent} aria-label="Progress"></progress>
  {/if}

  <div class="wrap" class:open>
    <div>
      <div class="scroll" bind:this={box} onscroll={onScroll}>
        {#if buffer?.dropped}
          <p class="trimmed">…{buffer.dropped.toLocaleString()} earlier lines hidden</p>
        {/if}
        {#if lines.length}
          <pre class="selectable">{text}</pre>
        {:else if active}
          <p class="idle">Waiting for the first output. Some tools print nothing until they finish.</p>
        {:else}
          <p class="idle">Output appears here once it starts.</p>
        {/if}
      </div>
      {#if !pinned && active}
        <button class="jump btn small" onclick={jump}>Jump to latest</button>
      {/if}
    </div>
  </div>
</section>

<style>
  .console { position: sticky; bottom: 0; z-index: 5; margin-top: 14px; overflow: hidden; border: 1px solid rgb(255 255 255 / 0.1); border-radius: var(--radius-lg); background: var(--float-bg); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.07), var(--elev-3); }

  .bar { display: flex; align-items: center; gap: 10px; min-height: 42px; padding: 5px 7px 5px 13px; }

  .state { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text-2); font-size: 12.5px; font-weight: 560; }
  .state :global(svg) { flex: none; }
  .state.completed { color: var(--good, #6fe0ac); }
  .state.restartRequired, .state.needsAdmin { color: var(--notice, #eec27d); }
  .state.error { color: var(--bad, #ffaaa6); }

  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .percent { color: var(--text-1); font-size: 12.5px; font-variant-numeric: tabular-nums; }

  .buttons { display: flex; align-items: center; gap: 4px; margin-left: auto; }
  .buttons :global(.flip) { transform: rotate(180deg); }

  /* Collapses without needing to know the content height. */
  .wrap { display: grid; grid-template-rows: 0fr; transition: grid-template-rows var(--dur-med) var(--ease-out); }

  .wrap.open { grid-template-rows: 1fr; }

  .wrap > div { position: relative; min-height: 0; overflow: hidden; }

  .scroll { max-height: clamp(90px, 36vh - 144px, 340px); padding: 12px 14px; overflow: auto; background: rgb(5 8 14 / 0.48); box-shadow: inset 0 2px 5px rgb(0 0 0 / 0.22); }

  progress { display: block; width: 100%; height: 3px; overflow: hidden; border: 0; accent-color: var(--accent); }

  progress::-webkit-progress-bar { background: rgb(255 255 255 / 0.07); border-radius: 999px; }

  progress::-webkit-progress-value { background: var(--tone, var(--accent)); border-radius: 999px; }

  pre { margin: 0; color: var(--text-2); font-family: var(--font-mono); font-size: 11.5px; line-height: 1.55; white-space: pre-wrap; word-break: break-word; }

  .idle { color: var(--text-3); font-family: var(--font-mono); font-size: 11.5px; }

  .trimmed { margin-bottom: 6px; color: var(--text-3); font-size: 11px; font-style: italic; }

  .jump { position: absolute; right: 12px; bottom: 10px; }

  :global(:root.solid) .wrap { transition: none; }
</style>
