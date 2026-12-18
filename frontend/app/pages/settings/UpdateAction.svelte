<!--
From Uiverse.io by themrsami - https://uiverse.io/themrsami/horrible-fish-20
MIT License, Copyright (c) themrsami (themrsami)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->
<script lang="ts">
  import Bell from "@lucide/svelte/icons/bell";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { settingsUpdater } from "../../../lib/updater-state.svelte";

  let { version }: { version: string } = $props();

  const update = $derived(settingsUpdater.view);
  const actionable = $derived(
    !settingsUpdater.busy && (update.state === "idle" || update.state === "upToDate" || update.state === "error" || update.state === "available"),
  );
  const action = $derived(update.state === "available" ? "Install update" : update.state === "error" ? "Check again" : "Check for updates");

  const detail = $derived.by(() => {
    switch (update.state) {
      case "idle": return settingsUpdater.busy ? "Checking…" : "Automatic checks active";
      case "checking": return "Checking…";
      case "upToDate": return "Up to date";
      case "available": return `v${update.latest} available`;
      case "downloading": return update.detail ? `Downloading… ${update.detail}` : "Downloading…";
      case "verifying": return "Verifying…";
      case "authorizingPublisher": return "Waiting for administrator approval…";
      case "installing": return "Installing…";
      case "restarting": return "Restarting…";
      case "error": return update.message;
    }
  });

  function run() {
    if (update.state === "available") void settingsUpdater.install(update.latest, update.asset);
    else void settingsUpdater.check();
  }
</script>

<div class="updates-panel" aria-live="polite">
  <button type="button" class="update-action" disabled={!actionable} onclick={run}>
    <span class="face">
      <span class="bell" aria-hidden="true">
        {#if settingsUpdater.busy}<LoaderCircle size={18} class="spin" />{:else}<Bell size={18} />{/if}
        {#if update.state === "available"}<span class="badge"><span>1</span></span>{/if}
      </span>
      <span class="copy">
        <strong>MYLE <span class="version">{version ? `v${version}` : "dev preview"}</span></strong>
        <small>{detail}</small>
      </span>
      {#if actionable}
        <span class="action-label">
          {action}
          <span class="dots" aria-hidden="true"><span></span><span></span><span></span></span>
        </span>
      {/if}
    </span>
    {#if update.state === "downloading"}
      <span class="progress" class:indeterminate={update.progress === null} aria-hidden="true">
        <span style:transform={update.progress === null ? undefined : `scaleX(${update.progress})`}></span>
      </span>
    {/if}
  </button>
</div>

<style>
  .updates-panel {
    --update-ink: var(--text-2);
    --update-tile: linear-gradient(
      155deg, color-mix(in srgb, var(--text-1) 15%, var(--bar-fill)), var(--bar-fill)
    );
    min-width: 0;
  }

  :global(:root.dark) .updates-panel {
    --update-ink: rgb(var(--accent-soft-rgb));
    --update-border: var(--btn-control-border);
    --update-tile: linear-gradient(
      155deg, color-mix(in srgb, var(--accent) 20%, var(--bar-fill)), var(--bar-fill)
    );
  }

  .update-action {
    display: block;
    width: 100%;
    min-width: 0;
    padding: 10px 12px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-md);
    background: var(--surface-fill);
    box-shadow: var(--surface-depth);
    text-align: start;
    transition: border-color 300ms, box-shadow 300ms, background 300ms;
  }

  .update-action:disabled { cursor: default; }
  .update-action:not(:disabled) { border-color: var(--update-border, var(--glass-border)); }
  .update-action:focus-visible { outline-color: var(--update-ink); }
  .update-action:not(:disabled):hover {
    border-color: color-mix(in srgb, var(--update-ink) 36%, var(--glass-border));
    background: linear-gradient(rgb(255 255 255 / 0.035), rgb(255 255 255 / 0.035)), var(--surface-fill);
  }

  .face { display: flex; flex-wrap: wrap; align-items: center; gap: 9px 11px; min-width: 0; }
  .bell {
    position: relative;
    display: grid;
    place-items: center;
    flex: none;
    width: 36px;
    height: 36px;
    border: 1px solid var(--glass-border);
    border-radius: 8px;
    background: var(--update-tile);
    box-shadow: var(--surface-depth);
    color: var(--update-ink);
    transition: transform 300ms, box-shadow 300ms;
  }

  .copy { display: grid; gap: 2px; flex: 1 1 110px; min-width: 0; overflow-wrap: anywhere; }
  .copy strong { color: var(--text-1); font-size: 13px; font-weight: 700; line-height: 1.25; }
  .version { margin-inline-start: 3px; color: var(--text-2); font-family: var(--font-mono); font-size: 10px; font-weight: 500; }
  .copy small { color: var(--text-3); font-size: 11px; line-height: 1.35; }

  .action-label { display: inline-flex; align-items: center; gap: 8px; margin-inline-start: auto; color: var(--update-ink); font-size: 12px; font-weight: 600; }
  .dots { display: flex; flex: none; align-items: center; gap: 3px; }
  .dots span { width: 4px; height: 4px; border-radius: 50%; background: currentColor; transition: transform 300ms; }
  .dots span:nth-child(2) { opacity: 0.55; }
  .dots span:nth-child(3) { opacity: 0.32; }

  .badge {
    position: absolute;
    inset-block-start: -5px;
    inset-inline-end: -5px;
    display: grid;
    place-items: center;
    width: 15px;
    height: 15px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--update-ink) 37%, var(--bar-fill));
    color: var(--text-1);
    font-size: 9px;
    font-weight: 700;
  }

  .badge::before {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background: var(--update-ink);
    opacity: 0.5;
    animation: ping 1s cubic-bezier(0, 0, 0.2, 1) infinite;
  }

  .badge span { position: relative; }
  .update-action:not(:disabled):is(:hover, :focus-visible) .bell {
    transform: scale(1.1);
    box-shadow: var(--surface-depth), 0 2px 8px color-mix(in srgb, var(--update-ink) 18%, transparent);
  }
  .update-action:not(:disabled):is(:hover, :focus-visible) .dots span { transform: scale(1.5); }
  .update-action:not(:disabled):is(:hover, :focus-visible) .dots span:nth-child(2) { transition-delay: 100ms; }
  .update-action:not(:disabled):is(:hover, :focus-visible) .dots span:nth-child(3) { transition-delay: 200ms; }

  .progress { position: relative; display: block; height: 3px; margin-top: 8px; overflow: hidden; border-radius: 999px; background: var(--input-fill); }
  .progress span { position: absolute; inset: 0; border-radius: inherit; background: var(--update-ink); transform-origin: left; transition: transform 160ms linear; }
  .progress.indeterminate span { width: 34%; animation: sweep 1.2s var(--ease-in-out) infinite; }

  @keyframes ping { 75%, 100% { transform: scale(2); opacity: 0; } }
  @keyframes sweep { from { transform: translateX(-100%); } to { transform: translateX(300%); } }

  @media (prefers-reduced-motion: reduce) {
    .badge::before { animation: none; opacity: 0; }
    .progress.indeterminate span { animation: none; }
    .update-action:not(:disabled):is(:hover, :focus-visible) .bell,
    .update-action:not(:disabled):is(:hover, :focus-visible) .dots span { transform: none; }
  }
</style>
