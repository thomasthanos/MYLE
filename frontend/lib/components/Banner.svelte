<script lang="ts">
  /* A message that stays on the page: what is wrong or worth knowing, and what to do about it. */
  import type { Snippet } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";

  interface Props {
    tone?: "info" | "good" | "warn" | "bad";
    title?: string;
    children?: Snippet;
    /** Buttons, at the right. */
    actions?: Snippet;
    /** With one, it can be put away. */
    ondismiss?: () => void;
  }

  let { tone = "info", title, children, actions, ondismiss }: Props = $props();
  const Icon = $derived({ info: Info, good: CircleCheck, warn: TriangleAlert, bad: CircleAlert }[tone]);
</script>

<div class="banner {tone}" role={tone === "bad" ? "alert" : "status"}>
  <span class="icon" aria-hidden="true"><Icon size={16} strokeWidth={2} /></span>
  <div class="text">
    {#if title}<strong>{title}</strong>{/if}
    {#if children}<div class="more">{@render children()}</div>{/if}
  </div>
  {#if actions}<div class="actions">{@render actions()}</div>{/if}
  {#if ondismiss}<button type="button" class="icon-btn" title="Dismiss" aria-label="Dismiss" onclick={ondismiss}><X size={15} /></button>{/if}
</div>

<style>
  .banner { --tone: var(--info); display: flex; align-items: center; gap: 12px; min-width: 0; padding: 10px 12px 10px 14px; border: 1px solid color-mix(in srgb, var(--tone) 32%, transparent); border-radius: var(--radius-md); background: color-mix(in srgb, var(--tone) 8%, var(--bg-1)); font-size: var(--fs-md); line-height: 1.45; }

  .good { --tone: var(--ok); }
  .warn { --tone: var(--warn); }
  .bad { --tone: var(--danger); }

  .icon { display: grid; flex: none; color: var(--tone); }

  .text { flex: 1; min-width: 0; overflow-wrap: anywhere; text-align: left; }

  strong { display: block; color: var(--text-1); font-weight: 700; }

  .more { color: var(--text-2); }

  .actions { display: flex; flex: none; flex-wrap: wrap; gap: 8px; }

  @media (max-width: 560px) {
    .banner { flex-wrap: wrap; }
    .text { flex-basis: calc(100% - 40px); }
    .actions { margin-left: 28px; }
  }
</style>
