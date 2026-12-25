<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Copy from "@lucide/svelte/icons/copy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import SquareStop from "@lucide/svelte/icons/square-stop";
  import Terminal from "@lucide/svelte/icons/terminal";
  import X from "@lucide/svelte/icons/x";
  import Console from "../../../lib/components/Console.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import type { MaintenanceCard } from "./api";
  import { maintenanceState as s } from "./state.svelte";
  import { outputText, scanProgress } from "./output";

  let { card }: { card: MaintenanceCard } = $props();

  const buffer = $derived(s.consoles[card.id]);
  const lines = $derived(buffer?.lines ?? []);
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

  async function copy() {
    try {
      await navigator.clipboard.writeText(outputText(lines));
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
    <div class="progress"><ProgressBar thin value={progress.percent / 100} label="Progress" /></div>
  {/if}

  <div class="wrap" class:open>
    <div>
      <Console {lines} format={outputText} label="Output" dropped={buffer?.dropped} active={!!active} waiting="Waiting for the first line. Some tools print nothing until they finish." idle="Output appears here once it starts." />
    </div>
  </div>
</section>

<style>
  .console { position: sticky; bottom: 0; z-index: 5; margin-top: 14px; overflow: hidden; border: 1px solid rgb(255 255 255 / 0.1); border-radius: var(--radius-md); background: var(--float-bg); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.07), var(--elev-3); }

  .bar { display: flex; align-items: center; gap: 10px; min-height: 42px; padding: 5px 7px 5px 13px; }

  .state { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text-2); font-size: var(--fs-md); font-weight: 560; }
  .state :global(svg) { flex: none; }
  .state.completed { color: var(--ok); }
  .state.restartRequired, .state.needsAdmin { color: var(--warn); }
  .state.error { color: var(--danger); }

  .label { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .percent { color: var(--text-1); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .buttons { display: flex; align-items: center; gap: 4px; margin-left: auto; }
  .buttons :global(.flip) { transform: rotate(180deg); }

  /* Collapses without needing to know the content height. */
  .wrap { display: grid; grid-template-rows: 0fr; transition: grid-template-rows var(--dur-med) var(--ease-out); }

  .wrap.open { grid-template-rows: 1fr; }

  .wrap > div { position: relative; min-height: 0; overflow: hidden; }

  .wrap { --console-h: clamp(90px, 36vh - 144px, 340px); --console-radius: 0; }

  .progress { padding: 0 13px 10px; }

  .wrap { transition: none; }
</style>
