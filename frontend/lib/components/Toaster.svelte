<script lang="ts">
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Info from "@lucide/svelte/icons/info";
  import X from "@lucide/svelte/icons/x";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";

  const icons = { success: CircleCheck, error: CircleAlert, info: Info };
</script>

<!-- On <body>, above dialogs: a notice about something done inside a dialog (a key refused, a password copied) shows over its backdrop, not dimmed behind it. -->
<div class="toaster" aria-live="polite" {@attach portal}>
  {#each toast.visible as t (t.id)}
    {@const Icon = icons[t.kind]}
    <div
      class="toast {t.kind}"
      role={t.kind === "error" ? "alert" : "status"}
      transition:fly={{ y: 16, duration: 220, easing: cubicOut }}
    >
      <div class="icon-badge" aria-hidden="true">
        <Icon size={16} strokeWidth={2.2} />
      </div>

      <div class="toast-body">
        <div class="toast-heading">
          <p class="message selectable">{t.title}</p>
          {#if t.count > 1}<span class="count">×{t.count}</span>{/if}
        </div>
        {#if t.detail}<p class="detail selectable">{t.detail}</p>{/if}
      </div>

      {#if t.action}
        {@const action = t.action}
        <button
          type="button"
          class="btn small primary action"
          onclick={() => {
            toast.dismiss(t.id);
            action.run();
          }}
        >
          {action.label}
        </button>
      {/if}

      <button
        type="button"
        class="icon-btn close"
        aria-label="Dismiss notification"
        title="Dismiss"
        onclick={() => toast.dismiss(t.id)}
      >
        <X size={14} strokeWidth={2} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toaster {
    --toast-edge: calc(var(--modal-inset, 0px) + var(--gap, 10px));
    position: fixed;
    bottom: calc(var(--toast-edge) + 12px);
    inset-inline-end: calc(var(--toast-edge) + 14px);
    z-index: 120;
    display: flex;
    flex-direction: column-reverse;
    align-items: flex-end;
    gap: 7px;
    width: min(420px, calc(100vw - var(--toast-edge) * 2 - 28px));
    pointer-events: none;
  }

  .toast {
    --tone: var(--accent);
    display: flex;
    align-items: center;
    gap: 8px;
    width: fit-content;
    max-width: 100%;
    padding: 6px 7px;
    border: 1px solid color-mix(in srgb, var(--text-1) 16%, var(--toast-bg));
    border-block-end-color: color-mix(in srgb, var(--toast-bg) 35%, black);
    border-radius: 10px;
    background: linear-gradient(
      180deg,
      color-mix(in srgb, var(--toast-bg) 90%, var(--text-1)),
      var(--toast-bg) 46%,
      color-mix(in srgb, var(--toast-bg) 86%, black)
    );
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.18),
      inset 0 -2px 0 rgb(0 0 0 / 0.30),
      0 2px 4px rgb(0 0 0 / 0.54),
      0 10px 20px -8px rgb(0 0 0 / 0.68);
    pointer-events: auto;
  }

  .toast.success { --tone: var(--ok); }
  .toast.error { --tone: var(--danger); }

  .icon-badge {
    display: grid;
    place-items: center;
    flex: none;
    width: 26px;
    height: 26px;
    border-radius: 6px;
    background: linear-gradient(
      180deg,
      color-mix(in srgb, var(--tone) 28%, var(--toast-bg)),
      color-mix(in srgb, var(--tone) 10%, var(--toast-bg))
    );
    box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.14), inset 0 -1px 0 rgb(0 0 0 / 0.35), 0 1px 3px rgb(0 0 0 / 0.4);
    color: color-mix(in srgb, var(--tone) 65%, var(--text-1));
  }

  .toast-body {
    flex: 1 1 auto;
    min-width: 0;
    max-block-size: min(9rem, 24vh);
    overflow-y: auto;
    overscroll-behavior-y: contain;
    padding-block: 1px;
  }

  .toast-heading {
    display: flex;
    align-items: flex-start;
    gap: 6px;
  }

  .message, .detail {
    min-width: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }

  .message {
    flex: 1;
    color: var(--text-1);
    font-size: 13px;
    font-weight: 600;
    line-height: 1.35;
  }

  .detail {
    margin-top: 2px;
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.4;
  }

  .count {
    flex: none;
    padding: 1px 5px;
    border: 1px solid var(--glass-border);
    border-radius: 5px;
    color: var(--text-2);
    font-size: 10px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .action {
    flex: none;
    max-width: 38%;
    height: auto;
    min-height: 24px;
    padding: 2px 7px;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .close {
    width: 24px;
    height: 24px;
    border-radius: 6px;
  }
</style>
