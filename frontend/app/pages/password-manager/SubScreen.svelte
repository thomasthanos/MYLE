<script lang="ts">
  /* A screen of the vault beside its logins: its name, the way back, and what it holds in one column. */
  import type { Snippet } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import { passwords as p } from "./state.svelte";

  interface Props {
    title: string;
    subtitle?: string;
    actions?: Snippet;
    children: Snippet;
  }

  let { title, subtitle, actions, children }: Props = $props();
  let heading = $state<HTMLElement>();

  const back = () => p.show({ kind: "none" });
  $effect(() => heading?.focus({ preventScroll: true }));
</script>

<svelte:window onkeydown={(event) => {
  if (event.key === "Escape" && !event.defaultPrevented && !document.querySelector("[data-dialog], [role='alertdialog'], .popover > .panel")) void back();
}} />

<section class="screen">
  <header>
    <button class="icon-btn" title="Back to your logins (Esc)" aria-label="Back to your logins" onclick={back}><ArrowLeft size={18} /></button>
    <div class="titles">
      <h2 bind:this={heading} tabindex="-1">{title}</h2>
      {#if subtitle}<p>{subtitle}</p>{/if}
    </div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </header>
  <div class="content">{@render children()}</div>
</section>

<style>
  .screen { display: flex; flex: 1 1 auto; flex-direction: column; gap: 16px; min-width: 0; min-height: 0; }

  /* The way back stands over the column it belongs to. */
  header { display: flex; align-items: center; gap: 12px; width: min(100%, 1040px); min-width: 0; margin-inline: auto; }

  .icon-btn { width: var(--field-h); height: var(--field-h); background: var(--btn-fill); box-shadow: var(--btn-sheen); }

  .titles { flex: 1; min-width: 0; }

  h2 { outline: none; font-size: var(--fs-xl); line-height: 1.3; }

  header p { color: var(--text-3); font-size: var(--fs-sm); }

  .actions { display: flex; flex: none; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }

  .content { display: grid; flex: 1; align-content: start; gap: 14px; min-height: 0; margin-right: -12px; padding: 2px 12px 12px 0; overflow-y: auto; }

  .content > :global(*) { width: min(100%, 1040px); margin-inline: auto; }

  :global(html.mobile) .icon-btn { width: 44px; height: 44px; }

  @media (max-width: 600px) {
    header { flex-wrap: wrap; }
    .actions { width: 100%; justify-content: flex-start; }
  }
</style>
