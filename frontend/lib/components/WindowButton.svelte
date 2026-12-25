<script lang="ts">
  /* Minimize, maximize and close, shared by every title bar. Quiet: only closing has a colour, and only under the pointer. */
  type Kind = "minimize" | "maximize" | "restore" | "close";

  let {
    kind,
    label,
    disabled = false,
    title,
    onclick,
  }: {
    kind: Kind;
    label: string;
    disabled?: boolean;
    title?: string;
    onclick: () => void;
  } = $props();
</script>

<!-- `data-tip`, not `title`: a tip that comes and goes with a state (Setup busy) must go with it. -->
<button class="wb {kind}" aria-label={label} data-tip={title} data-no-tooltip={title ? undefined : ""} {disabled} {onclick}>
  <svg viewBox="0 0 12 12" aria-hidden="true">
    {#if kind === "close"}
      <path d="M2.2 2.2l7.6 7.6m0-7.6L2.2 9.8" />
    {:else if kind === "minimize"}
      <path d="M1.8 6h8.4" />
    {:else if kind === "maximize"}
      <rect x="1.9" y="1.9" width="8.2" height="8.2" rx="1.9" />
    {:else}
      <rect x="1.4" y="3.5" width="7" height="7" rx="1.7" />
      <path d="M4 1.5h4.6a1.9 1.9 0 0 1 1.9 1.9V8" />
    {/if}
  </svg>
</button>

<style>
  .wb { display: grid; flex: none; place-items: center; width: 34px; height: 28px; padding: 0; border: 0; border-radius: var(--radius-sm); background: none; color: var(--text-3); transition: background var(--dur-fast), color var(--dur-fast), scale 140ms var(--ease-out); }

  svg { width: 12px; height: 12px; overflow: visible; fill: none; stroke: currentColor; stroke-width: 1.35; stroke-linecap: round; stroke-linejoin: round; }

  .wb:hover:not(:disabled) { background: var(--hover); color: var(--text-1); }

  .wb:active:not(:disabled) { background: var(--press); scale: 0.95; }

  .close:hover:not(:disabled) { background: var(--stop); color: #fff; }

  .close:active:not(:disabled) { background: var(--stop-press, #a3231a); }

  .wb:disabled { opacity: 0.35; }
</style>
