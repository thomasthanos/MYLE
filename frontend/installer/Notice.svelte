<script lang="ts">
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Logo from "../lib/components/Logo.svelte";
  import WindowButton from "../lib/components/WindowButton.svelte";
  import type { SetupApi, SetupState } from "./api";

  let { info, api }: { info: SetupState; api: SetupApi } = $props();

  const notice = $derived(info.notice);
  const kind = $derived(notice?.kind ?? "warning");
  const title = $derived(notice?.title ?? "Setup is already running");
  const message = $derived(notice?.message ?? "Another instance of MYLE Setup is already open.");
  const actionLabel = $derived(notice?.actionLabel ?? (kind === "warning" ? "Bring to front" : "OK"));

  function close() {
    void api.exit();
  }

  function handleAction() {
    if (api.focusExisting) {
      void api.focusExisting();
    } else {
      void api.exit();
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "Enter") {
      e.preventDefault();
      handleAction();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="notice-window {kind}">
  <header class="titlebar" data-tauri-drag-region>
    <div class="brand">
      <Logo size={16} />
      <span class="name">MYLE</span>
      <span class="badge">Setup</span>
    </div>
    <div class="controls">
      <WindowButton kind="close" label="Close" onclick={close} />
    </div>
  </header>

  <main>
    <span class="icon" aria-hidden="true">
      {#if kind === "error"}
        <CircleAlert size={22} strokeWidth={2.2} />
      {:else if kind === "info"}
        <Info size={22} strokeWidth={2.2} />
      {:else}
        <TriangleAlert size={22} strokeWidth={2.2} />
      {/if}
    </span>

    <div class="words">
      <h2>{title}</h2>
      <p class="selectable">{message}</p>
    </div>
  </main>

  <footer>
    <button type="button" class="btn" onclick={close}>Close</button>
    <button type="button" class="btn primary" onclick={handleAction}>{actionLabel}</button>
  </footer>
</div>

<style>
  .notice-window { --tone: var(--warn); display: flex; flex-direction: column; width: 100%; height: 100dvh; overflow: hidden; border: 1px solid var(--frame-line); border-radius: var(--radius-md); background: var(--shell-fill); user-select: none; }

  .error { --tone: var(--danger); }

  .info { --tone: var(--info); }

  .titlebar { display: flex; flex: none; align-items: center; justify-content: space-between; height: 40px; padding: 0 8px 0 14px; border-bottom: 1px solid var(--frame-line); }

  .brand { display: flex; align-items: center; gap: 9px; font-family: var(--font-titlebar); font-size: 15px; font-weight: 400; font-synthesis: none; pointer-events: none; }

  .badge { padding: 2px 8px; border-radius: var(--radius-xs); background: rgb(255 255 255 / 0.08); color: var(--text-2); font-family: var(--font-sans); font-size: var(--fs-xs); font-weight: 600; }

  main { display: flex; flex: 1; align-items: flex-start; gap: 16px; min-height: 0; padding: 20px 20px 10px; }

  .icon { display: grid; flex: none; place-items: center; width: 44px; height: 44px; border-radius: var(--tile-radius); background: color-mix(in srgb, var(--tone) 14%, var(--well)); box-shadow: var(--sunk); color: var(--tone); }

  .words { flex: 1; min-width: 0; }

  h2 { font-size: var(--fs-xl); line-height: 1.3; }

  p { margin-top: 5px; color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; overflow-wrap: anywhere; }

  footer { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 18px 16px; }
</style>
