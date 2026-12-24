<script lang="ts">
  import { flip } from "svelte/animate";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Check from "@lucide/svelte/icons/check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import RingClose from "./RingClose.svelte";
  import { portal } from "../portal";
  import { toast } from "../toast.svelte";

  const icons = { success: Check, error: TriangleAlert, info: Info };
</script>

<!-- On <body>, above dialogs: a notice about something done inside a dialog (a key refused, a password copied) shows over its backdrop, not dimmed behind it. The cards are small ones of the corner notice's kind (notice/Notice.svelte). -->
<div class="toaster" aria-live="polite" {@attach portal}>
  {#each toast.visible as t (t.id)}
    {@const Icon = icons[t.kind]}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (only holds the card while it is being read) -->
    <div
      class="toast {t.kind}"
      role={t.kind === "error" ? "alert" : "status"}
      onpointerenter={() => toast.hold(t.id)}
      onpointerleave={() => toast.release(t.id)}
      onfocusin={() => toast.hold(t.id)}
      onfocusout={(event) => !event.currentTarget.contains(event.relatedTarget as Node | null) && toast.release(t.id)}
      in:fly={{ x: 28, duration: 260, easing: cubicOut }}
      out:fly={{ x: 28, duration: 180 }}
      animate:flip={{ duration: 200, easing: cubicOut }}
    >
      <div class="picture" aria-hidden="true">
        <Icon size={22} strokeWidth={1.9} />
        {#if t.count > 1}<b class="count"><span>{t.count > 99 ? "99+" : t.count}</span></b>{/if}
      </div>

      <div class="body">
        <p class="message selectable">{t.title}</p>
        {#if t.count > 1}<span class="sr-only">{t.count} times</span>{/if}
        {#if t.detail}<p class="detail selectable">{t.detail}</p>{/if}
        {#if t.action}
          {@const action = t.action}
          <button
            type="button"
            class="action"
            onclick={() => {
              toast.dismiss(t.id);
              action.run();
            }}
          >
            {action.label}
          </button>
        {/if}
      </div>

      {#key `${t.count}-${t.life}`}
        <RingClose label="Dismiss notification" life={t.life} paused={t.held} onclick={() => toast.dismiss(t.id)} />
      {/key}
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
    gap: 8px;
    width: min(380px, calc(100vw - var(--toast-edge) * 2 - 28px));
    pointer-events: none;
  }

  .toast { --tone: var(--info, var(--accent-2)); display: flex; align-items: flex-start; gap: 12px; width: fit-content; min-width: min(270px, 100%); max-width: 100%; padding: 8px; border: 1px solid var(--frame-line); border-radius: 18px; background: linear-gradient(180deg, color-mix(in srgb, var(--toast-bg) 94%, white), var(--toast-bg)); background-origin: border-box; box-shadow: inset 0 1px 0 var(--edge), 0 2px 5px rgb(0 0 0 / 0.5), 0 14px 30px -6px rgb(0 0 0 / 0.65); color: var(--text-1); pointer-events: auto; }
  .toast.success { --tone: var(--ok); }
  .toast.error { --tone: var(--danger); }

  .picture { position: relative; flex: none; align-self: stretch; display: grid; place-items: center; width: 48px; min-height: 48px; border-radius: 11px; background: radial-gradient(circle at 50% 45%, color-mix(in srgb, var(--tone) 18%, transparent), transparent 72%), var(--well); box-shadow: var(--sunk); color: var(--tone); }
  /* How often it was said: the same raised key as the sidebar's counts. */
  .count { position: absolute; right: -4px; bottom: -3px; display: grid; place-items: center; min-width: 20px; height: 18px; padding: 0 5px; border-radius: 6px; background: var(--btn-fill-hover); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.12), 0 0 0 2px var(--toast-bg); color: var(--text-1); }
  .count span { display: block; font: 700 11px/1 "Segoe UI Variable Text", "Segoe UI", sans-serif; font-variant-numeric: proportional-nums; text-box: trim-both cap alphabetic; }

  .body { flex: 1; align-self: center; min-width: 0; max-block-size: min(12rem, 32vh); padding-block: 3px; overflow-y: auto; overscroll-behavior-y: contain; }
  .message, .detail { overflow-wrap: anywhere; white-space: pre-line; }
  .message { font-size: 14px; font-weight: 700; line-height: 1.32; text-wrap: pretty; }
  .detail { margin-top: 2px; color: var(--text-2); font-size: 12.5px; line-height: 1.38; }

  .action { display: block; max-width: 100%; min-height: 28px; margin-top: 8px; padding: 3px 13px; border: 1px solid var(--btn-border); border-radius: 9px; background: var(--btn-fill-hover); box-shadow: var(--btn-sheen); color: var(--text-1); font: inherit; font-size: 12.5px; font-weight: 700; overflow-wrap: anywhere; cursor: pointer; transition: background 140ms, color 140ms; }
  .action:hover { background: var(--btn-primary); color: var(--btn-primary-text); }
  .action:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }

  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
</style>
