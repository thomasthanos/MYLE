<script lang="ts">
  // A login's 2FA code, counting down to the next one. The key stays in the app; only the code comes here, asked again when it runs out.
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import Eye from "@lucide/svelte/icons/eye";
  import { onDestroy, onMount } from "svelte";
  import { errorMessage } from "../../../lib/errors";
  import { CONFIRM_FIRST, passwordsApi as api, type TotpCode } from "./api";
  import { passwords as p } from "./state.svelte";

  interface Props {
    id: string;
    /** Where the code comes from, and how it is copied: the user's own entry, unless said. */
    read?: () => Promise<TotpCode>;
    oncopy?: () => unknown;
    copied?: boolean;
  }
  let { id, read = () => api.totp(id), oncopy = () => p.copy(id, "totp"), copied = p.copied === `${id}:totp` }: Props = $props();

  let current = $state<TotpCode | null>(null);
  let failed = $state(false);
  /** A guarded login: its codes show once the user confirmed it is them, for a minute. */
  let asks = $state(false);
  /** Seconds left, counted here between the app's answers. */
  let left = $state(0);
  let timer: ReturnType<typeof setInterval> | undefined;

  async function load() {
    try {
      current = await read();
      left = current.remaining;
      failed = asks = false;
    } catch (error) {
      current = null;
      asks = errorMessage(error) === CONFIRM_FIRST;
      failed = !asks;
    }
  }
  const ask = async () => { if (await p.confirmIt(id).catch(() => false)) await load(); };

  onMount(() => {
    void load();
    timer = setInterval(() => {
      if (!current) return;
      left -= 1;
      if (left <= 0) void load();
    }, 1000);
  });
  onDestroy(() => clearInterval(timer));

  /** "123 456", or "1234 5678" for eight digits. */
  const shown = $derived(current ? current.code.replace(/^(\d{3,4})(\d{3,4})$/, "$1 $2") : "··· ···");
  const fraction = $derived(current ? Math.max(0, left) / current.period : 1);
  const soon = $derived(left <= 5);
</script>

<div class="row">
  <dt>2FA code</dt>
  <dd class="code" class:soon aria-live="polite">
    {#if failed}<span class="failed">Could not make the code</span>{:else if asks}••• •••{:else}{shown}{/if}
  </dd>
  {#if asks}
    <button class="icon-btn" title="Show" aria-label="Show 2FA code" onclick={ask}><Eye size={14} /></button>
  {:else}
  <span class="ring" class:soon title="{Math.max(0, left)} seconds left" aria-hidden="true">
    <svg viewBox="0 0 20 20"><circle class="track" cx="10" cy="10" r="8" /><circle class="left" cx="10" cy="10" r="8" style:stroke-dashoffset={50.27 * (1 - fraction)} /></svg>
    <small>{Math.max(0, left)}</small>
  </span>
  {/if}
  <button class="icon-btn last" class:done={copied} title="Copy" aria-label="Copy 2FA code" disabled={!current && !asks} onclick={oncopy}>
    {#if copied}<Check size={14} />{:else}<Copy size={14} />{/if}
  </button>
</div>

<style>
  .icon-btn.done { color: var(--ok); }

  /* Lays out like the entry's other rows (EntryView's .row). */
  .row { display: grid; grid-template-columns: var(--entry-label-width, 96px) minmax(0, 1fr) repeat(3, auto); align-items: center; gap: 4px; min-height: var(--entry-row, 42px); padding: 4px 4px 4px 12px; border-radius: var(--radius-sm); }

  .row:hover { background: rgb(255 255 255 / 0.035); }

  .row > .last { grid-column: -2; }

  .ring { margin-right: 6px; }

  dt { color: var(--text-3); font-size: var(--entry-label, 12px); }

  dd { margin: 0; }

  .code { color: rgb(var(--accent-soft-rgb)); font-family: var(--font-mono); font-size: calc(var(--entry-value, 13px) + 4px); font-variant-numeric: tabular-nums; letter-spacing: 0.08em; transition: color var(--dur-med); }

  .code.soon { color: var(--warn); }

  .icon-btn { width: var(--entry-action, 30px); height: var(--entry-action, 30px); }
  .icon-btn :global(svg) { width: 18px; height: 18px; }

  .failed { color: var(--text-3); font-family: var(--font-sans); font-size: var(--fs-sm); letter-spacing: 0; }

  .ring { position: relative; display: grid; place-items: center; width: 26px; height: 26px; }

  .ring svg { position: absolute; inset: 0; transform: rotate(-90deg); }

  circle { fill: none; stroke-width: 2.2; }

  .track { stroke: rgb(255 255 255 / 0.09); }

  .left { stroke: rgb(var(--accent-rgb)); stroke-dasharray: 50.27; stroke-linecap: round; transition: stroke-dashoffset 1s linear, stroke var(--dur-med); }

  .ring.soon .left { stroke: var(--warn); }

  .ring small { color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }

  /* A narrow panel: the label above the code, as in the other rows. */
  @container entry (max-width: 420px) {
    .row {
      grid-template-columns: minmax(0, 1fr) repeat(3, auto);
      padding-top: 6px;
      padding-bottom: 6px;
    }

    dt {
      grid-column: 1 / -1;
    }
  }

  @media (max-height: 700px) {
    .row {
      min-height: 36px;
    }
  }
</style>
