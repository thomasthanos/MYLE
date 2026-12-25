<script lang="ts" module>
  export interface HeroStat {
    label: string;
    value: string;
    title?: string;
    /** Words, not a number. */
    small?: boolean;
    /** Still being worked out. */
    pending?: boolean;
  }
</script>

<script lang="ts">
  /* The top of a cleaner: what it found, and at the right what to do about it. The same place in Cleanup and in Software Health. */
  import type { Snippet } from "svelte";

  interface Props {
    label: string;
    stats: HeroStat[];
    /** While something runs: how far it is, 0…1. */
    progress?: number | null;
    actions: Snippet;
    status: Snippet;
    /** At the right of the status. */
    corner?: Snippet;
    element?: HTMLElement;
  }

  let { label, stats, progress = null, actions, status, corner, element = $bindable() }: Props = $props();
</script>

<section class="hero surface" aria-label={label} tabindex="-1" bind:this={element}>
  <div class="stats">
    {#each stats as stat, index (index)}
      <div class="stat"><span class="label">{stat.label}</span><strong class="value" class:small={stat.small} class:shimmer={stat.pending} title={stat.title}>{stat.value}</strong></div>
    {/each}
  </div>
  <div class="actions">{@render actions()}</div>
  <div class="foot">
    {#if progress !== null}
      <span class="progress" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress * 100)}><i style:scale="{Math.max(0.01, progress)} 1"></i></span>
    {/if}
    <p class="status" role="status">{@render status()}</p>
    {@render corner?.()}
  </div>
</section>

<style>
  .hero { display: flex; flex: none; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 18px; margin-bottom: 12px; padding: 14px 18px 8px; }

  .hero:focus { outline: none; }

  .stats { display: flex; flex-wrap: wrap; gap: 9px 34px; }

  .stat { display: grid; gap: 2px; }

  .label { color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .value { min-width: 60px; font-size: var(--fs-xl); font-weight: 700; line-height: 1.25; font-variant-numeric: tabular-nums; }

  .value.small { font-size: var(--fs-lg); line-height: 1.45; }

  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 16px; margin-left: auto; }

  .foot { position: relative; display: flex; flex: 1 0 100%; align-items: center; justify-content: space-between; gap: 8px; min-width: 0; min-height: 35px; padding-top: 6px; border-top: 1px solid var(--line); }

  /* It runs on the line itself, so nothing moves when it comes or goes. */
  .progress { position: absolute; inset: -2px 0 auto; height: 3px; overflow: hidden; border-radius: 999px; background: var(--well); }

  .progress i { display: block; height: 100%; border-radius: inherit; background: var(--accent-grad); transform-origin: left; transition: scale 200ms linear; }

  .status { display: flex; align-items: center; gap: 7px; min-width: 0; color: var(--text-3); font-size: var(--fs-sm); }

  .status :global(svg) { flex: none; }

  @media (max-width: 860px) { .actions { margin-left: 0; } }
</style>
