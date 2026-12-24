<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import { portal } from "../../../lib/portal";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { creativeState } from "./state.svelte";

  const app = $derived(creativeState.pendingInstall);

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      creativeState.cancelPendingInstall();
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if app}
  <div class="backdrop" transition:fade={{ duration: 140 }} role="presentation" {@attach portal}>
    <div
      class="dialog surface"
      {@attach dialogFocus}
      transition:scale={{ duration: 160, start: 0.96 }}
      role="dialog"
      aria-modal="true"
      aria-labelledby="av-title"
      tabindex="-1"
    >
      <header>
        <div class="title-area">
          <span class="header-icon"><ShieldAlert size={22} /></span>
          <div>
            <h2 id="av-title">Turn off your antivirus first</h2>
            <p>Before installing {app.name}</p>
          </div>
        </div>
        <button class="icon-btn" title="Close" aria-label="Close" onclick={() => creativeState.cancelPendingInstall()}>
          <X size={15} />
        </button>
      </header>

      <div class="body">
        <div class="warn">
          <TriangleAlert size={18} />
          <p>
            Windows Security or your antivirus often flags and removes parts of this setup while it
            installs — a false alarm that makes the installation fail or leaves it half-finished.
          </p>
        </div>
        <p class="steps">
          Turn off real-time protection (or add this folder as an exclusion) <strong>before</strong>
          you continue, then turn it back on once the setup is done.
        </p>
      </div>

      <footer>
        <button type="button" class="btn" onclick={() => creativeState.cancelPendingInstall()}>Cancel</button>
        <button type="button" class="btn primary" onclick={() => creativeState.confirmPendingInstall()}>
          I turned it off — continue
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 95;
    display: grid;
    place-items: center;
    padding: 20px;
    background: var(--scrim);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    width: min(460px, 96vw);
    border-radius: var(--radius-xl);
    overflow: hidden;
    background: var(--bg-solid-panel);
    box-shadow: 0 16px 40px rgb(0 0 0 / 0.5);
    border: 1px solid var(--glass-border);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 20px;
    border-bottom: 1px solid var(--glass-border);
    background: var(--bar-fill);
  }
  .title-area {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .header-icon {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: rgb(var(--notice-rgb, 255 190 90) / 0.12);
    color: rgb(var(--notice-rgb, 255 200 90));
  }
  h2 {
    font-size: 16px;
    font-weight: 600;
    margin: 0;
  }
  header p {
    margin: 2px 0 0 0;
    font-size: 12px;
    color: var(--text-3);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 18px 20px;
  }
  .warn {
    display: flex;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    border: 1px solid rgb(var(--notice-rgb, 255 190 90) / 0.3);
    background: rgb(var(--notice-rgb, 255 190 90) / 0.08);
    color: rgb(var(--notice-rgb, 255 210 140));
  }
  .warn p {
    margin: 0;
    font-size: 13px;
    line-height: 1.5;
  }
  .warn :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .steps {
    margin: 0;
    font-size: 13px;
    line-height: 1.55;
    color: var(--text-2);
  }
  .steps strong {
    color: var(--text-1);
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 14px 20px;
    border-top: 1px solid var(--glass-border);
    background: var(--bar-fill);
  }
</style>
