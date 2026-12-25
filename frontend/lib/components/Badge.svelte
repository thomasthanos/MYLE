<script lang="ts">
  /* A word about the thing beside it. Not a button, and it does not look like one. */
  import type { Component, Snippet } from "svelte";

  interface Props {
    tone?: "plain" | "good" | "warn" | "bad" | "info";
    icon?: Component<{ size?: number }>;
    title?: string;
    /** Versions and names of files. */
    mono?: boolean;
    children: Snippet;
  }

  let { tone = "plain", icon: Icon, title, mono = false, children }: Props = $props();
</script>

<span class="badge {tone}" class:mono data-tip={title}>
  {#if Icon}<Icon size={12} />{/if}
  <span>{@render children()}</span>
</span>

<style>
  .badge { --tone: var(--text-2); display: inline-flex; flex: none; align-items: center; gap: 5px; min-width: 0; max-width: 100%; height: 20px; padding: 0 7px; border-radius: var(--radius-xs); background: color-mix(in srgb, var(--tone) 11%, transparent); color: var(--tone); font-size: var(--fs-xs); font-weight: 600; font-variant-numeric: tabular-nums; line-height: 1; }

  .badge > span { overflow: hidden; line-height: 1.4; text-overflow: ellipsis; white-space: nowrap; }

  .badge :global(svg) { flex: none; }

  .mono { font-family: var(--font-mono); font-weight: 500; }

  .good { --tone: var(--ok); }
  .warn { --tone: var(--warn); }
  .bad { --tone: var(--danger); }
  .info { --tone: var(--info); }
</style>
