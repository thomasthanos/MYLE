<script module lang="ts">
  export type EnhancementModel = "realCugan" | "anime4k";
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
  import Film from "@lucide/svelte/icons/film";
  import Play from "@lucide/svelte/icons/play";
  import X from "@lucide/svelte/icons/x";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { portal } from "../../../lib/portal";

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
  let start = $state<number | undefined>(0);
  let lowDenoise = $state(true);
  let protectDetails = $state(true);
  const MODEL_KEY = "myle.enhance.model";
  const models: { value: EnhancementModel; name: string; detail: string }[] = [
    { value: "realCugan", name: "Real-CUGAN", detail: "Neural model with the most detail, in faces and backgrounds. The slowest choice." },
    { value: "anime4k", name: "Anime4K", detail: "Several times faster. Clean, sharp lines with simpler backgrounds." },
  ];
  let model = $state<EnhancementModel>(localStorage.getItem(MODEL_KEY) === "anime4k" ? "anime4k" : "realCugan");
  $effect(() => localStorage.setItem(MODEL_KEY, model));
  let started = $state(false);
  let live = false;

  const maxStart = $derived(Math.floor(Math.max(0, (plan?.duration ?? 0) - 15)));
  const resolution = $derived(plan?.options.find((size) => size.height === height));
  const previewValid = $derived(start !== undefined && start >= 0 && start <= maxStart);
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
      if (live) localError = String(failure);
    } finally {
      if (live) loading = false;
    }
  }

  function run(preview: boolean) {
    if (!resolution || !canRun || (preview && !previewValid)) return;
    started = true;
    localError = "";
    onrun({ height: resolution.height, lowDenoise, protectDetails, previewStart: preview ? start ?? 0 : null, model });
  }

  function getVideo2X() {
    void openUrl("https://docs.video2x.org/installing/windows.html")
      .catch((failure) => { if (live) localError = String(failure); });
  }

  function dimensions(size: Size) { return `${size.width} × ${size.height}`; }
  function time(seconds: number) {
    const whole = Math.floor(seconds);
    const hours = Math.floor(whole / 3600);
    const minutes = Math.floor((whole % 3600) / 60);
    return `${hours ? hours + ":" + String(minutes).padStart(2, "0") : minutes}:${String(whole % 60).padStart(2, "0")}`;
  }
</script>

<svelte:window onkeydown={(event) => { if (event.key === "Escape" && !event.defaultPrevented) onclose(); }} />
<div class="backdrop" role="presentation" {@attach portal}>
  <div class="dialog glass glass--3" role="dialog" aria-modal="true" aria-labelledby="enhance-title" tabindex="-1"
    {@attach dialogFocus}>
    <header class="heading">
      <div class="title">
        <Film size={21} aria-hidden="true" />
        <div>
          <h2 id="enhance-title">Enhance video</h2>
          <p class="muted filename" title={name}>{name}</p>
        </div>
      </div>
      <button class="icon-btn" type="button" aria-label="Close enhancement settings" onclick={onclose}><X size={19} /></button>
    </header>

    {#if plan}
      <div class="dialog-body">
        <div class="resolution">
          <div>
            <span class="field-name">Source resolution</span>
            <strong>{dimensions(plan.source)}</strong>
          </div>
          <ArrowRight size={17} aria-hidden="true" />
          <div>
            <span class="field-name" id="enhance-resolution-label">Output resolution</span>
            <Select
              value={height === null ? "source" : String(height)}
              options={heightOptions}
              disabled={locked || plan.options.length === 0}
              fullWidth
              ariaLabel="Output resolution"
              onchange={(next) => {
                height = next === "source" ? null : Number(next);
              }}
            />
          </div>
        </div>
        <p class="muted resolution-note">
          {#if plan.options.length === 0}
            The source is already at the highest resolution this workflow exports.
          {:else if plan.source.height <= 720}
            Enhancement is recommended for this source. It runs locally on your GPU.
          {:else}
            Enhancement is optional at this resolution. Compare a preview before exporting.
          {/if}
        </p>

        <div class="engine" aria-label="Enhancement engine">
          <div>
            <strong>Video2X 2×</strong>
            <p class="muted" title={plan.enginePath ?? undefined}>{plan.device || "Video2X portable required"}</p>
          </div>
          <div class="buttons">
            {#if !plan.device}<button type="button" class="btn small" disabled={locked} onclick={getVideo2X}>Get Video2X</button>{/if}
            <button type="button" class="btn small" disabled={locked} onclick={() => load("locate_video2x")}>{plan.enginePath ? "Change path" : "Locate Video2X"}</button>
          </div>
        </div>
        {#if plan.engineError}<p class="muted">{plan.engineError}</p>{/if}

        <fieldset class="options models" disabled={locked || plan.options.length === 0}>
          <legend class="field-name">Model</legend>
          {#each models as choice (choice.value)}
            <label class="option">
              <input type="radio" name="enhance-model" value={choice.value} bind:group={model} />
              <span><strong>{choice.name}</strong><small>{choice.detail}</small></span>
            </label>
          {/each}
        </fieldset>

        <fieldset class="options" disabled={locked || plan.options.length === 0}>
          {#if model === "realCugan"}
            <label class="option">
              <input type="checkbox" bind:checked={lowDenoise} />
              <span><strong>Low grain reduction</strong><small>Reduce fine grain during the Real-CUGAN pass.</small></span>
            </label>
          {/if}
          <label class="option">
            <input type="checkbox" bind:checked={protectDetails} />
            <span><strong>Protect signs and lights</strong><small>Keep more source detail around green signs and bright highlights. Preview fast-moving scenes to check the automatic protection.</small></span>
          </label>
        </fieldset>

        {#if selected}
          {#if skipped}<p class="muted">{skipped === 1 ? "1 checked episode is enhanced already and is" : `${skipped} checked episodes are enhanced already and are`} left out.</p>{/if}
          <p class="muted">Resolution options come from the first checked episode. Each episode uses the largest supported size up to this height.</p>
        {:else}
        <div class="preview-field">
          <div>
            <label class="field-name" for="enhance-start">Preview start (seconds)</label>
            <p class="muted" id="enhance-start-info">{previewValid ? time(start ?? 0) + " in the source. Preview lasts up to 15 seconds." : "Enter a start from 0 to " + maxStart + " seconds."}</p>
          </div>
          <input type="number" id="enhance-start" min="0" max={maxStart} step="1" bind:value={start}
            disabled={locked || maxStart === 0} aria-invalid={!previewValid} aria-describedby="enhance-start-info" />
        </div>
        {/if}
        {#if folder}<p class="muted save-path" title={folder}>Saves to {folder}</p>{/if}
      </div>
    {:else if loading}
      <p class="dialog-body muted" role="status">Reading the source video…</p>
    {/if}

    {#if localError || (started && error)}<p class="feedback" role="alert">{localError || error}</p>{/if}
    {#if started && !progress && notice}<p class="feedback" role="status">{notice}</p>{/if}
    {#if progress}
      <div class="feedback progress">
        <p role="status">{progress.cancelling ? "Canceling…" : progress.label}</p>
        <div class="meter">
          <div class="meter-heading">
            <span>{batch ? "Current episode" : "Progress"}</span>
            <span class="meter-value">{episodeProgress === null ? "Starting…" : `${Math.round(episodeProgress * 100)}%`}</span>
          </div>
          <ProgressBar value={episodeProgress} label={batch ? "Current episode progress" : "Enhancement progress"} />
        </div>
        {#if batch && folderProgress !== null}
          <div class="meter folder-meter">
            <div class="meter-heading">
              <span>Folder · {processed} of {total} episodes processed</span>
              <span class="meter-value">{folderPercent.format(folderProgress)}</span>
            </div>
            <ProgressBar value={folderProgress} label="Folder enhancement progress" />
          </div>
        {/if}
      </div>
    {/if}

    <footer class="actions">
      {#if progress || canWatchEnhanced}
        <button type="button" class="btn watch" disabled={pending} aria-haspopup="dialog" onclick={() => onwatch(canWatchEnhanced)}>
          <Play size={16} /> {canWatchEnhanced ? `Watch enhanced episodes (${ready})` : "Open player"}
        </button>
      {/if}
      {#if progress}
        <button type="button" class="btn danger" disabled={pending || progress.cancelling} onclick={oncancel}>Cancel job</button>
      {:else}
        {#if !selected}
          {#if files.preview}<button type="button" class="btn" disabled={pending} onclick={() => onopen("preview")}><Play size={16} /> Play last preview</button>{/if}
          {#if files.video}<button type="button" class="btn" disabled={pending} onclick={() => onopen("video")}><Play size={16} /> Play export</button>{/if}
          <button type="button" class="btn" disabled={!canRun || !previewValid} onclick={() => run(true)}>Render preview</button>
        {/if}
        <button type="button" class="btn primary" disabled={!canRun} onclick={() => run(false)}>{!selected ? "Enhance episode" : skipped ? "Enhance remaining episodes" : "Enhance checked episodes"}</button>
      {/if}
    </footer>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 120; display: grid; place-items: center; padding: 14px; background: var(--modal-backdrop, #0009); }
  .dialog {
    width: min(590px, 100%);
    max-height: calc(100dvh - 28px);
    overflow: auto;
    border: 1px solid var(--panel-rim);
    border-radius: var(--radius-lg);
    background: var(--bg-solid-panel);
    box-shadow: var(--panel-edge);
    color: var(--text-1);
  }
  .heading, .actions, .engine, .preview-field { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .heading, .dialog-body, .actions, .feedback { padding: 15px 20px; }
  .heading, .engine, .preview-field { border-bottom: 1px solid var(--glass-border); }
  .heading .icon-btn { align-self: flex-start; }
  .title { display: flex; align-items: center; gap: 11px; min-width: 0; }
  .title > div, .engine > div, .preview-field > div { min-width: 0; }
  .title :global(svg) { color: var(--accent-2); flex-shrink: 0; }
  h2, p { margin: 0; }
  h2 { font-size: 19px; }
  .filename { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; margin-top: 3px; }
  .muted, .option small { color: var(--text-2); font-size: 13px; }
  .dialog-body { display: grid; gap: 13px; }
  .resolution { display: grid; grid-template-columns: minmax(0, 0.7fr) auto minmax(0, 1fr); align-items: center; gap: 10px 12px; padding: 12px; border-radius: var(--radius-md); background: var(--input-fill); }
  .resolution > div { display: grid; gap: 5px; }
  .resolution > :global(svg) { color: var(--text-2); }
  .field-name { color: var(--text-2); font-size: 13px; }
  input[type="number"] {    width: 100%; min-width: 0; min-height: 36px;
    padding: 5px 8px; border: 1px solid var(--glass-border); border-radius: var(--radius-md);
    background: var(--input-fill); color: var(--text-1); font: inherit;
  }
  .resolution :global(.select) { min-width: 0; width: 100%; }
  .resolution :global(.select-btn) { min-height: 36px; font-size: 13px; background: var(--surface-fill); }
  .engine, .preview-field { padding-bottom: 12px; }
  .engine p, .preview-field p { margin-top: 3px; }
  .buttons, .actions { display: flex; flex-wrap: wrap; gap: 7px; }
  .options { display: grid; gap: 10px; min-width: 0; padding: 0; margin: 0; border: 0; }
  .option { display: flex; align-items: flex-start; gap: 8px; cursor: pointer; font-size: 14px; }
  .option input { flex-shrink: 0; width: 16px; height: 16px; margin: 2px 0 0; accent-color: var(--btn-primary); }
  .option small { display: block; margin-top: 2px; }
  .models { padding-bottom: 12px; border-bottom: 1px solid var(--glass-border); }
  .models legend { padding: 0; margin-bottom: 8px; }
  .preview-field input { width: 78px; flex-shrink: 0; }
  .feedback { overflow-wrap: anywhere; }
  .feedback[role="alert"] { background: var(--input-fill); }
  .progress { display: grid; gap: 12px; }
  .meter { display: grid; gap: 5px; }
  .meter-heading { display: flex; justify-content: space-between; align-items: baseline; gap: 10px; font-size: 13px; color: var(--text-2); }
  .meter-value { white-space: nowrap; color: var(--text-1); font-variant-numeric: tabular-nums; }
  .meter :global(.fill) { min-width: 0; }
  .folder-meter :global(.track) { height: 5px; }
  .actions { justify-content: flex-end; border-top: 1px solid var(--glass-border); }
  .actions .watch { margin-right: auto; }
  .actions .btn, .buttons .btn { width: auto; min-height: 35px; height: auto; white-space: normal; }
  .save-path { overflow-wrap: anywhere; }
  @media (max-width: 480px) {
    .heading, .dialog-body, .actions, .feedback { padding-inline: 12px; }
    .resolution { grid-template-columns: minmax(0, 1fr); }
    .resolution > :global(svg) { display: none; }
    .engine { align-items: flex-start; flex-direction: column; }
  }
</style>
