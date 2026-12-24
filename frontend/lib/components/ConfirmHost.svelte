<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { confirmState } from "../confirm.svelte";
  import { dialogFocus } from "../dialog-focus";
  import { portal } from "../portal";

  let confirmButton = $state<HTMLButtonElement>();
  let cancelButton = $state<HTMLButtonElement>();

  $effect(() => {
    const current = confirmState.current;
    if (!current) return;
    const initial = current.danger ? cancelButton : confirmButton;
    const frame = requestAnimationFrame(() => initial?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  onMount(() => {
    function onKeydown(event: KeyboardEvent) {
      if (!confirmState.current || event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      confirmState.answer(false);
    }
    // A confirmation can sit on top of a dialog that also handles Escape.
    window.addEventListener("keydown", onKeydown, true);
    return () => window.removeEventListener("keydown", onKeydown, true);
  });
</script>

{#if confirmState.current}
  {@const c = confirmState.current}
  <div class="backdrop" transition:fade={{ duration: 150 }} {@attach portal}>
    <div
      class="dialog glass glass--3"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="confirm-title"
      aria-describedby="confirm-message"
      tabindex="-1"
      {@attach dialogFocus}
      transition:scale={{ start: 0.96, duration: 180, easing: cubicOut }}
    >
      <div class="head">
        {#if c.danger}<span class="warn"><TriangleAlert size={20} /></span>{/if}
        <h2 id="confirm-title">{c.title}</h2>
      </div>
      <p class="message selectable" id="confirm-message">{c.message}</p>
      <div class="actions">
        <button bind:this={cancelButton} class="btn" onclick={() => confirmState.answer(false)}>{c.cancelLabel ?? "Cancel"}</button>
        <button bind:this={confirmButton} class="btn primary" class:danger={c.danger} onclick={() => confirmState.answer(true)}>
          {c.confirmLabel ?? "OK"}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 130;
    display: grid;
    place-items: center;
    padding: 24px;
    background: var(--scrim);
  }

  .dialog {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    width: min(460px, 100%);
    max-height: calc(var(--modal-viewport-height) - 48px);
    padding: 22px 22px 18px;
    border-radius: var(--radius-xl);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .warn {
    display: grid;
    color: var(--notice, #ffb454);
  }

  h2 {
    font-size: 17px;
    overflow-wrap: anywhere;
  }

  .message {
    margin-top: 10px;
    color: var(--text-2);
    max-height: min(52vh, 420px);
    overflow-y: auto;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 20px;
  }

  .actions .btn { max-width: 100%; height: auto; min-height: 32px; white-space: normal; overflow-wrap: anywhere; }
</style>
