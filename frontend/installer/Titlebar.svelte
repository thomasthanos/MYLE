<script lang="ts">
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import Logo from "../lib/components/Logo.svelte";
  import WindowButton from "../lib/components/WindowButton.svelte";

  let {
    label,
    busy = false,
    onclose,
  }: { label: string; busy?: boolean; onclose: () => void } = $props();

  const win = isTauri() ? getCurrentWindow() : null;
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="brand">
    <Logo size={18} />
    <span class="name">MYLE</span>
    <span class="badge">{label}</span>
  </div>
  <div class="controls">
    <WindowButton kind="minimize" label="Minimize" onclick={() => win?.minimize()} />
    <WindowButton
      kind="close"
      label="Close"
      disabled={busy}
      title={busy ? "Setup is working, please wait" : undefined}
      onclick={onclose}
    />
  </div>
</header>

<style>
  .titlebar { position: relative; z-index: 2; display: flex; align-items: stretch; justify-content: space-between; height: 42px; padding-left: 16px; box-shadow: inset 0 -1px 0 var(--frame-line); }

  .brand { display: flex; align-items: center; gap: 9px; font-family: var(--font-titlebar); font-size: 16px; font-weight: 400; font-synthesis: none; line-height: 1.4; pointer-events: none; }

  .name { flex: none; }

  .badge { padding: 2px 8px; border-radius: var(--radius-xs); background: rgb(255 255 255 / 0.08); color: var(--text-2); font-family: var(--font-sans); font-size: var(--fs-xs); font-weight: 600; }

  .controls { display: flex; align-items: center; gap: 2px; padding-right: 11px; }
</style>
