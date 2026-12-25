<script lang="ts">
  /* The vault is about to lock itself: how long is left, and a way to keep it open. */
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Timer from "@lucide/svelte/icons/timer";
  import { passwords as p } from "./state.svelte";

  let now = $state(Date.now());
  const left = $derived(p.lockingAt === null ? 0 : Math.max(0, Math.ceil((p.lockingAt - now) / 1000)));

  $effect(() => {
    if (p.lockingAt === null) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 250);
    return () => clearInterval(timer);
  });
</script>

{#if p.lockingAt !== null && p.status === "unlocked"}
  <div class="notice" role="status" transition:fly={{ y: 14, duration: 220, easing: cubicOut }}>
    <Timer size={16} aria-hidden="true" />
    <span>The vault locks in <strong>{left}</strong> {left === 1 ? "second" : "seconds"}.</span>
    <button type="button" class="btn small primary" onclick={p.stay}>Stay open</button>
  </div>
{/if}

<style>
  .notice { position: absolute; bottom: 14px; left: 50%; z-index: 30; display: flex; align-items: center; gap: 12px; padding: 9px 10px 9px 16px; border: 1px solid color-mix(in srgb, var(--warn) 35%, var(--frame-line)); border-radius: 999px; background: var(--float-bg); box-shadow: var(--elev-3); translate: -50% 0; font-size: var(--fs-md); white-space: nowrap; }

  .notice > :global(svg) { flex: none; color: var(--warn); }

  strong { display: inline-block; min-width: 2ch; text-align: right; font-variant-numeric: tabular-nums; }
</style>
