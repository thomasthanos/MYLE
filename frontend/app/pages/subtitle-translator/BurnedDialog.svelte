<script module lang="ts">
  export type BurnedOptions = { read: boolean; remove: boolean; clean: boolean; previewStart: number | null };
</script>

<script lang="ts">
  /* A new picture without subtitles that are part of it, or a cleaner one: tried on a few seconds, or made of the whole video by itself. */
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import Play from "@lucide/svelte/icons/play";
  import ScanText from "@lucide/svelte/icons/scan-text";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import NumberField from "../../../lib/components/NumberField.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { formatBytes, formatClock, formatLeft } from "../../../lib/format";

  type Plan = { duration: number; readDownload: number; removeDownload: number };
  let { name, folder, progress, pending, error, notice, preview, read, remove: removing, clean: cleaning, onrun, oncancel, onopen, onclose }: {
    name: string;
    folder: string | null;
    progress: { label: string; done: number; total: number | null; cancelling: boolean } | null;
    pending: boolean;
    error: string;
    notice: string | null;
    /** Whether there is a preview to look at. */
    preview: boolean;
    /** Its words are in the picture. */
    read: boolean;
    /** As they are chosen on the page. */
    remove: boolean;
    clean: boolean;
    onrun: (options: BurnedOptions) => void;
    oncancel: () => void;
    onopen: () => void;
    onclose: () => void;
  } = $props();

  const LENGTH = 15;
  let plan = $state<Plan>();
  let failed = $state("");
  // svelte-ignore state_referenced_locally
  let remove = $state(removing);
  // svelte-ignore state_referenced_locally
  let clean = $state(cleaning);
  let start = $state(60);
  let started = $state(false);
  let begun = $state(0);
  let now = $state(0);

  const maxStart = $derived(Math.floor(Math.max(0, (plan?.duration ?? 0) - LENGTH)));
  const startFits = $derived(start >= 0 && start <= maxStart);
  const locked = $derived(!plan || pending || !!progress);
  const download = $derived(plan ? (read ? plan.readDownload : 0) + (remove ? plan.removeDownload : 0) : 0);
  const fraction = $derived(progress?.total ? Math.min(1, progress.done / progress.total) : null);
  /** What is left at the pace so far, once there is a pace. */
  const left = $derived(fraction !== null && fraction > 0.06 && fraction < 0.99 && begun && now - begun > 30_000 ? ((now - begun) / fraction) * (1 - fraction) / 1000 : null);

  let live = true;
  async function look(first: boolean) {
    try {
      const next = await invoke<Plan>("subtitle_translator_burned_plan");
      if (!live) return;
      plan = next;
      if (first) start = Math.min(60, Math.floor(Math.max(0, next.duration - LENGTH)));
    } catch (failure) {
      if (live && first) failed = errorMessage(failure);
    }
  }
  /** After a run there may be nothing left to download. */
  let ran = false;
  $effect(() => {
    if (progress) ran = true;
    else if (ran) {
      ran = false;
      void look(false);
    }
  });

  onMount(() => {
    void look(true);
    const clock = setInterval(() => (now = Date.now()), 1000);
    return () => {
      live = false;
      clearInterval(clock);
    };
  });

  function run(previewStart: number | null) {
    if (locked || (previewStart !== null && !startFits)) return;
    started = true;
    begun = now = Date.now();
    onrun({ read, remove, clean, previewStart });
  }
</script>

<Dialog title={read ? "Subtitles in the picture" : "Clean the picture"} icon={ScanText} width={560} {onclose}>
  <p class="name" title={name}>{name}</p>
  {#if plan}
    <p>{read ? "MYLE reads the English subtitles in the lower part of the picture, and keeps them as a file beside the results, or makes a new video without them." : "MYLE saves a new video with a cleaner picture."} See how it turns out on {LENGTH} seconds, or make all of it here without translating. Your video stays as it is.</p>
    {#if read}<label class="option">
      <span><strong>Take them out of the picture</strong><small>Paints what was behind them, in every language that stands there. It runs on your graphics card, and on a good one takes about as long as the video.</small></span>
      <input type="checkbox" class="switch" bind:checked={remove} disabled={locked} />
    </label>{/if}
    <label class="option">
      <span><strong>Clean the picture a little</strong><small>Smooths blocks and steps in plain colours, calms what flickers, and makes lines a bit sharper. For a larger and finer picture, use Enhance afterwards.</small></span>
      <input type="checkbox" class="switch" bind:checked={clean} disabled={locked} />
    </label>
    <div class="option">
      <label for="burned-start"><strong>Preview from</strong><small>{startFits ? `${LENGTH} seconds from ${formatClock(start)} on${read ? ", or from the next subtitle if there is none" : ""}.` : `From 0 to ${maxStart} seconds.`}</small></label>
      <span class="start"><NumberField id="burned-start" label="Preview from, in seconds" bind:value={start} min={0} max={maxStart} step={5} unit="s" disabled={locked || maxStart === 0} /></span>
    </div>
    {#if download}<p>The first time, it downloads {formatBytes(download)}.</p>{/if}
    {#if folder}<p class="where" title={folder}>Saved in {folder}</p>{/if}
  {:else if !failed}
    <Skeleton shape="text" label="Reading the video" />
  {/if}

  {#if failed || (started && error)}<Banner tone="bad">{failed || error}</Banner>{/if}
  {#if started && !progress && !error && notice}<Banner tone="good">{notice}</Banner>{/if}
  {#if progress}
    <div class="progress">
      <p role="status">{progress.cancelling ? "Stopping…" : progress.label}<span>{fraction === null ? "" : `${Math.round(fraction * 100)}%`}</span></p>
      <ProgressBar value={fraction} label={progress.label} />
      {#if left !== null && !progress.cancelling}<small>{formatLeft(left)}</small>{/if}
    </div>
  {/if}

  {#snippet actions()}
    {#if progress}
      <button type="button" class="btn danger" disabled={pending || progress.cancelling} onclick={oncancel}>Cancel</button>
    {:else}
      {#if preview}<button type="button" class="btn" disabled={pending} onclick={onopen}><Play size={15} /> Last preview</button>{/if}
      <button type="button" class="btn primary" disabled={locked || !startFits || !(remove || clean)} onclick={() => run(start)}>Make a preview</button>
      <button type="button" class="btn" disabled={locked || !(read || clean)} onclick={() => run(null)}>{remove ? "Read and remove all" : read ? "Read all of it" : "Clean all of it"}</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 16px; }

  .option strong,
  .option small { display: block; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  small { color: var(--text-3); font-size: var(--fs-sm); }

  .start { flex: none; width: 128px; }

  .where { overflow-wrap: anywhere; }

  .progress { display: grid; gap: 7px; padding: 12px 14px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .progress p { display: flex; justify-content: space-between; gap: 12px; color: var(--text-2); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }
</style>
