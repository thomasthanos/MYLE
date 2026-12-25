<script lang="ts">
  /* How far an update has come: a bar with its numbers under it, or a ring around an icon (the splash, the setup). */
  import type { Snippet } from "svelte";
  import ProgressBar from "./ProgressBar.svelte";

  interface Props {
    /** 0…1, or null while nobody can say: then it only moves. */
    value: number | null;
    /** What it is about, for a screen reader. */
    label: string;
    note?: string;
    /** The ring's width in px; without one it is a bar. */
    ring?: number;
    children?: Snippet;
  }

  let { value, label, note = "", ring = 0, children }: Props = $props();
  const THICK = 3;
  const radius = $derived((ring - THICK) / 2);
  const percent = $derived(value === null ? undefined : Math.round(value * 100));
</script>

{#if ring}
  <div class="ring" style:width="{ring}px" style:height="{ring}px" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
    <svg viewBox="0 0 {ring} {ring}" class:turning={value === null} aria-hidden="true">
      <circle class="track" cx={ring / 2} cy={ring / 2} r={radius} stroke-width={THICK} />
      <circle class="done" cx={ring / 2} cy={ring / 2} r={radius} stroke-width={THICK} pathLength="1" stroke-dasharray="1" stroke-dashoffset={1 - (value ?? 0.22)} />
    </svg>
    <div class="middle">{@render children?.()}</div>
  </div>
{:else}
  <ProgressBar {value} {label} />
  {#if note}<p class="note">{note}</p>{/if}
{/if}

<style>
  .ring { position: relative; display: grid; place-items: center; }

  svg { position: absolute; inset: 0; transform: rotate(-90deg); fill: none; }

  .track { stroke: var(--line); }

  .done { stroke: rgb(var(--accent-soft-rgb)); stroke-linecap: round; transition: stroke-dashoffset 260ms linear; }

  .turning { animation: turn 1.3s linear infinite; }

  .note { margin-top: 8px; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; line-height: 1.4; }

  @keyframes turn {
    from { transform: rotate(-90deg); }
    to { transform: rotate(270deg); }
  }

  @media (prefers-reduced-motion: reduce) {
    .turning { animation-duration: 4s; }
    .done { transition: none; }
  }
</style>
