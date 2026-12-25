<script lang="ts">
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Copy from "@lucide/svelte/icons/copy";
  import SquareStop from "@lucide/svelte/icons/square-stop";
  import Terminal from "@lucide/svelte/icons/terminal";
  import Console from "../../../lib/components/Console.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import type { SpotifyHubAction } from "./api";
  import { spotifyHubState as hub } from "./state.svelte";

  let { action }: { action: SpotifyHubAction } = $props();
  const uid = $props.id();
  const consoleId = `${uid}-spotify-console`;

  const buffer = $derived(hub.consoles[action]);
  const lines = $derived(buffer.lines);
  const active = $derived(hub.activeAction === action);

  async function copy() {
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      toast.success("Output copied.");
    } catch {
      toast.error("Could not copy the output.");
    }
  }

</script>

<div class="console">
  <div class="toolbar">
    <button
      class="toggle"
      aria-expanded={buffer.open}
      aria-controls={consoleId}
      onclick={() => hub.toggleConsole(action)}
    >
      <Terminal size={14} />
      <span>Live output</span>
      {#if lines.length}<span class="count">{lines.length}{buffer.dropped ? "+" : ""}</span>{/if}
      <ChevronDown size={14} class={buffer.open ? "flip" : undefined} />
    </button>

    {#if lines.length}
      <button class="btn small ghost" onclick={copy}><Copy size={13} /> Copy</button>
    {/if}
    {#if active}
      <button class="btn small danger" disabled={hub.stopping || !hub.activeJob} onclick={() => hub.cancel()}>
        <SquareStop size={13} />
        {hub.stopping ? "Stopping…" : "Stop"}
      </button>
    {/if}
  </div>

  <div id={consoleId} class="collapse" class:open={buffer.open} aria-hidden={!buffer.open} inert={!buffer.open}>
    <div class="inner">
      <Console {lines} label="Live output" dropped={buffer.dropped} {active} />
      {#if action === "purgeAll" && active}
        <p class="note">Stop takes effect between two steps. What is already removed does not come back.</p>
      {/if}
    </div>
  </div>
</div>

<style>
  .console { margin-top: 14px; border-top: 1px solid var(--line); }

  .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding-top: 10px; }

  .toggle { display: inline-flex; align-items: center; gap: 8px; margin-right: auto; color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  .toggle:hover { color: var(--text-1); }

  .toggle :global(svg:last-child) { transition: transform var(--dur-med) var(--ease-out); }

  .toggle :global(svg.flip) { transform: rotate(180deg); }

  .count { color: var(--text-3); font-weight: 500; font-variant-numeric: tabular-nums; }

  .collapse { display: grid; grid-template-rows: 0fr; transition: grid-template-rows var(--dur-med) var(--ease-out); }

  .collapse.open { grid-template-rows: 1fr; }

  .inner { min-height: 0; overflow: hidden; }

  .open .inner { padding-top: 10px; }

  .note { margin-top: 7px; color: var(--warn); font-size: var(--fs-sm); }
</style>
