<script module lang="ts">
  type EnhancementModel = "realCugan" | "anime4k";
  export type EnhancementOptions = {
    height: number;
    lowDenoise: boolean;
    protectDetails: boolean;
    previewStart: number | null;
    model: EnhancementModel;
  };
  export type EnhancementFiles = { preview: string | null; video: string | null };
  export type EnhancementKind = keyof EnhancementFiles;
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Play from "@lucide/svelte/icons/play";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import NumberField from "../../../lib/components/NumberField.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { formatClock } from "../../../lib/format";
  import { errorMessage } from "../../../lib/errors";

  type Size = { width: number; height: number };
  type Plan = {
    source: Size; duration: number; options: Size[]; recommendedHeight: number | null;
    enginePath: string | null; device: string | null; engineError: string | null;
  };
  let { name, folder, progress, pending, error, files, ready, onrun, oncancel, onopen, onwatch, onclose, selected, skipped, notice }: {
    name: string;
    folder: string | null;
    selected: number[] | null;
    /** Checked episodes left out because they are enhanced already. */
    skipped: number;
    notice: string | null;
    progress: { label: string; done: number; total: number | null; cancelling: boolean } | null;
    pending: boolean;
    error: string;
    files: EnhancementFiles;
    /** Episodes of the folder that are enhanced already. */
    ready: number;
    onrun: (options: EnhancementOptions) => void;
    oncancel: () => void;
    onopen: (kind: EnhancementKind) => void;
    onwatch: (preferEnhanced: boolean) => void;
    onclose: () => void;
  } = $props();

  let plan = $state<Plan>();
  let loading = $state(true);
  let localError = $state("");
  let height = $state<number | null>(null);
  let start = $state(0);
  let lowDenoise = $state(true);
  let protectDetails = $state(true);
  const MODEL_KEY = "myle.enhance.model";
  const models: { value: EnhancementModel; name: string; detail: string }[] = [
    { value: "realCugan", name: "Real-CUGAN", detail: "The most detail, in faces and backgrounds. The slowest." },
    { value: "anime4k", name: "Anime4K", detail: "Several times faster. Sharp lines, simpler backgrounds." },
  ];
  let model = $state<EnhancementModel>(localStorage.getItem(MODEL_KEY) === "anime4k" ? "anime4k" : "realCugan");
  $effect(() => localStorage.setItem(MODEL_KEY, model));
  let started = $state(false);
  let live = false;

  const maxStart = $derived(Math.floor(Math.max(0, (plan?.duration ?? 0) - 15)));
  const resolution = $derived(plan?.options.find((size) => size.height === height));
  const previewValid = $derived(start >= 0 && start <= maxStart);
  const locked = $derived(loading || pending || !!progress);
  const canRun = $derived(!locked && !!plan?.device && !!resolution);
  const canWatchEnhanced = $derived(selected !== null && ready > 0);
  const total = $derived(progress?.total ?? 0);
  const batch = $derived(total > 1);
  const done = $derived(Math.min(total, Math.max(0, progress?.done ?? 0)));
  const processed = $derived(Math.floor(done));
  const folderProgress = $derived(total > 0 ? done / total : null);
  const episodeProgress = $derived(batch ? (processed === total ? 1 : done - processed) : folderProgress);
  const folderPercent = new Intl.NumberFormat("en-US", { style: "percent", maximumFractionDigits: 1 });
  /** The heights as the custom menu lists them, "source" when nothing is upscaled. */
  const heightOptions = $derived<SelectOption<string>[]>(resolutionOptions(plan));

  function resolutionOptions(current: Plan | undefined): SelectOption<string>[] {
    if (!current) return [];
    if (!current.options.length) return [{ value: "source", label: dimensions(current.source) }];
    return current.options.map((size) => ({
      value: String(size.height),
      label: `${dimensions(size)}${size.height === current.recommendedHeight ? " · Recommended" : ""}`,
    }));
  }

  onMount(() => {
    live = true;
    void load("enhance_plan", true);
    return () => { live = false; };
  });

  async function load(command: "enhance_plan" | "locate_video2x", initialize = false) {
    loading = true;
    localError = "";
    try {
      const current = await invoke<Plan>(`subtitle_translator_${command}`, { selected: selected ? [...selected] : null });
      if (!live) return;
      plan = current;
      if (initialize) {
        height = current.recommendedHeight;
        start = Math.floor(Math.min(60, Math.max(0, current.duration - 15)));
      }
    } catch (failure) {
      if (live) localError = errorMessage(failure);
    } finally {
      if (live) loading = false;
    }
  }

  function run(preview: boolean) {
    if (!resolution || !canRun || (preview && !previewValid)) return;
    started = true;
    localError = "";
    onrun({ height: resolution.height, lowDenoise, protectDetails, previewStart: preview ? start : null, model });
  }

  function getVideo2X() {
    void openUrl("https://docs.video2x.org/installing/windows.html")
      .catch((failure) => { if (live) localError = errorMessage(failure); });
  }

  function dimensions(size: Size) { return `${size.width} × ${size.height}`; }
</script>

<Dialog title="Enhance video" icon={Sparkles} width={600} {onclose}>
  <p class="name" title={name}>{name}</p>

  {#if plan}
    <div class="well sizes">
      <div><span>Now</span><strong>{dimensions(plan.source)}</strong></div>
      <ArrowRight size={17} aria-hidden="true" />
      <div>
        <span>After</span>
        <Select
          value={height === null ? "source" : String(height)}
          options={heightOptions}
          disabled={locked || plan.options.length === 0}
          fullWidth
          ariaLabel="Size after it is enhanced"
          onchange={(next) => {
            height = next === "source" ? null : Number(next);
          }}
        />
      </div>
    </div>
    <p>
      {#if plan.options.length === 0}
        This video is already as large as it gets here.
      {:else if plan.source.height <= 720}
        Worth it for this video. It runs on your graphics card.
      {:else}
        This video is large enough already. Make a preview first, to see if you like the difference.
      {/if}
      {#if selected}The sizes are of the first checked episode; the others get the nearest they can.{/if}
      {#if skipped}{skipped === 1 ? "One checked episode is" : `${skipped} checked episodes are`} left out, enhanced already.{/if}
    </p>

    <div class="well engine">
      <div>
        <strong>Video2X</strong>
        <span title={plan.enginePath ?? undefined}>{plan.device || "This needs the portable version of Video2X"}</span>
      </div>
      {#if !plan.device}<button type="button" class="btn small" disabled={locked} onclick={getVideo2X}>Get it</button>{/if}
      <button type="button" class="btn small" disabled={locked} onclick={() => load("locate_video2x")}>{plan.enginePath ? "Another folder" : "I have it"}</button>
    </div>
    {#if plan.engineError}<Banner tone="warn">{plan.engineError}</Banner>{/if}

    <fieldset class="models" disabled={locked || plan.options.length === 0} aria-label="How">
      {#each models as choice (choice.value)}
        <label class:on={model === choice.value}>
          <input class="sr-only" type="radio" name="enhance-model" value={choice.value} bind:group={model} />
          <strong>{choice.name}</strong>
          <small>{choice.detail}</small>
        </label>
      {/each}
    </fieldset>

    <fieldset disabled={locked || plan.options.length === 0} aria-label="Options">
      {#if model === "realCugan"}
        <label class="option">
          <span><strong>Less grain</strong><small>Takes some of the fine grain away.</small></span>
          <input type="checkbox" class="switch" bind:checked={lowDenoise} />
        </label>
      {/if}
      <label class="option">
        <span><strong>Protect signs and lights</strong><small>Keeps more of the original around green signs and bright lights. Look at a fast scene in a preview to see how it does.</small></span>
        <input type="checkbox" class="switch" bind:checked={protectDetails} />
      </label>
    </fieldset>

    {#if !selected}
      <div class="option">
        <label for="enhance-start"><strong>Preview from</strong><small>{previewValid ? `At ${formatClock(start)}, for up to 15 seconds.` : `From 0 to ${maxStart} seconds.`}</small></label>
        <span class="start"><NumberField id="enhance-start" label="Preview from, in seconds" bind:value={start} min={0} max={maxStart} step={5} unit="s" disabled={locked || maxStart === 0} /></span>
      </div>
    {/if}
    {#if folder}<p class="where" title={folder}>Saved in {folder}</p>{/if}
  {:else if loading}
    <Skeleton shape="text" label="Reading the video" />
  {/if}

  {#if localError || (started && error)}<Banner tone="bad">{localError || error}</Banner>{/if}
  {#if started && !progress && notice}<Banner tone="good">{notice}</Banner>{/if}
  {#if progress}
    <div class="well progress">
      <div class="meter">
        <p role="status">{progress.cancelling ? "Stopping…" : progress.label}<span>{episodeProgress === null ? "Starting…" : `${Math.round(episodeProgress * 100)}%`}</span></p>
        <ProgressBar value={episodeProgress} label={batch ? "This episode" : "Enhancing"} />
      </div>
      {#if batch && folderProgress !== null}
        <div class="meter">
          <p>{processed} of {total} episodes<span>{folderPercent.format(folderProgress)}</span></p>
          <ProgressBar value={folderProgress} label="All episodes" thin />
        </div>
      {/if}
    </div>
  {/if}

  {#snippet actions()}
    {#if progress || canWatchEnhanced}
      <button type="button" class="btn watch" disabled={pending} aria-haspopup="dialog" onclick={() => onwatch(canWatchEnhanced)}>
        <Play size={15} /> {canWatchEnhanced ? `Watch enhanced episodes (${ready})` : "Open player"}
      </button>
    {/if}
    {#if progress}
      <button type="button" class="btn danger" disabled={pending || progress.cancelling} onclick={oncancel}>Cancel</button>
    {:else}
      {#if !selected}
        {#if files.preview}<button type="button" class="btn" disabled={pending} onclick={() => onopen("preview")}><Play size={15} /> Last preview</button>{/if}
        {#if files.video}<button type="button" class="btn" disabled={pending} onclick={() => onopen("video")}><Play size={15} /> Enhanced video</button>{/if}
        <button type="button" class="btn" disabled={!canRun || !previewValid} onclick={() => run(true)}>Make a preview</button>
      {/if}
      <button type="button" class="btn primary" disabled={!canRun} onclick={() => run(false)}>{!selected ? "Enhance" : skipped ? "Enhance the rest" : "Enhance checked"}</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .well { border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .sizes { display: grid; grid-template-columns: minmax(0, 0.7fr) auto minmax(0, 1fr); align-items: center; gap: 14px; padding: 12px 14px; }

  .sizes > div { display: grid; gap: 4px; }

  .sizes > :global(svg) { color: var(--text-3); }

  .sizes span,
  .engine span,
  small { color: var(--text-3); font-size: var(--fs-sm); }

  .engine { display: flex; align-items: center; gap: 8px; padding: 10px 12px 10px 14px; }

  .engine > div { display: grid; flex: 1; min-width: 0; }

  fieldset { display: grid; gap: 14px; min-width: 0; margin: 0; padding: 0; border: 0; }

  .models { grid-template-columns: 1fr 1fr; gap: 8px; }

  .models label { display: grid; align-content: start; padding: 11px 14px; border: 1px solid var(--btn-border); border-radius: var(--radius-sm); cursor: pointer; }

  .models label:hover { background: var(--hover); }

  .models .on { border-color: transparent; background: var(--btn-fill); box-shadow: var(--btn-sheen), 0 0 0 1.5px var(--accent); }

  .models label:has(:focus-visible) { outline: 2px solid var(--accent); outline-offset: 3px; }

  fieldset:disabled { opacity: 0.6; }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 16px; }

  .option strong,
  .option small { display: block; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  .start { flex: none; width: 128px; }

  .where { overflow-wrap: anywhere; }

  .progress { display: grid; gap: 14px; padding: 12px 14px; }

  .meter { display: grid; gap: 7px; }

  .meter p { display: flex; justify-content: space-between; gap: 12px; color: var(--text-2); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .watch { margin-right: auto; }

  @media (max-width: 480px) {
    .models { grid-template-columns: 1fr; }
  }
</style>
