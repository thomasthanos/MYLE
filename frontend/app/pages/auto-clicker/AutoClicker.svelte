<script lang="ts">
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Crosshair from "@lucide/svelte/icons/crosshair";
  import MousePointer2 from "@lucide/svelte/icons/mouse-pointer-2";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Play from "@lucide/svelte/icons/play";
  import Plus from "@lucide/svelte/icons/plus";
  import Route from "@lucide/svelte/icons/route";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import NumberField from "../../../lib/components/NumberField.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { clickerState as s } from "./state.svelte";
  import { MAX_DELAY, intervalInMs, progressShare, progressText } from "./model";
  import { clickerApi, type Config } from "./api";
  import StepEditor from "./StepEditor.svelte";

  const MODES = [
    { id: "simple", label: "Where the pointer is", icon: MousePointer2 },
    { id: "sequence", label: "Several points in order", icon: Route },
  ] as const satisfies readonly { id: Config["mode"]; label: string; icon: unknown }[];
  const BUTTONS = [
    { value: "left", label: "Left button" },
    { value: "right", label: "Right button" },
    { value: "middle", label: "Middle button" },
  ] as const;
  const CLICK_TYPES = [
    { value: "single", label: "Single click" },
    { value: "double", label: "Double click" },
  ] as const;
  const UNITS = [
    { value: "ms", label: "Milliseconds" },
    { value: "seconds", label: "Seconds" },
  ] as const;
  const PRESETS_MS = [10, 25, 50, 100, 500, 1000];
  const COUNTS = [10, 50, 100, 500, 1000];
  const MAX_POINTS = 128;

  onMount(() => {
    void s.load().then(() => clickerApi.page(true)).catch(() => {});
    return () => void clickerApi.page(false).catch(() => {});
  });
  let unit = $state<"ms" | "seconds">("ms");
  let renaming = $state(false);
  let name = $state("");
  const profile = $derived(s.active);
  const config = $derived(profile?.config);
  const activeStep = $derived(s.status?.phase === "running" ? s.status.step - 1 : -1);
  const progress = $derived(s.status ? progressShare(s.status) : 0);
  const status = $derived(s.status ? progressText(s.status) : "Ready when you are");
  const hasProgress = $derived(!!s.status && s.status.runId > 0 && s.status.steps > 0 && s.status.phase !== "picking" && s.status.phase !== "ready");
  const picking = $derived(s.pickingId !== null || s.status?.phase === "picking");
  /** A sequence that has no points yet. */
  const empty = $derived(config?.mode === "sequence" && !config.steps.length);
  const problem = $derived(s.error || s.saveError || s.status?.error);
  const rate = $derived.by(() => {
    if (!config || !(config.intervalMs > 0)) return "";
    const each = 1000 / config.intervalMs;
    return each >= 1 ? `About ${Math.round(each)} ${Math.round(each) === 1 ? "click" : "clicks"} a second.` : `One click every ${(config.intervalMs / 1000).toLocaleString("en-US")} seconds.`;
  });
  const perUnit = $derived(unit === "seconds" ? 1000 : 1);

  function rename(event: SubmitEvent) {
    event.preventDefault();
    s.renameProfile(name);
    renaming = false;
  }
  async function removeProfile() {
    if (!profile || s.busy) return;
    if (await confirm({ title: "Delete profile?", message: `Remove “${profile.name}” and its saved points from this PC?`, confirmLabel: "Delete profile", danger: true })) s.removeProfile();
  }
</script>

<PageHeader title="Auto Clicker & Macros" subtitle="Repeat clicks where the pointer is, or click several points one after the other.">
  <span class="page-status">
    <kbd>F6</kbd>
    {s.status?.hotkey ? "starts and stops it, from any program" : s.status?.hotkeyError ? "is taken by another program" : "is getting ready…"}
  </span>
</PageHeader>

{#if problem}
  <div class="message">
    <Banner tone="bad">
      {problem}
      {#snippet actions()}
        {#if s.saveError}<button class="btn small" onclick={() => s.save()}>Save again</button>{:else if !s.loaded}<button class="btn small" onclick={() => s.load()}>Try again</button>{/if}
      {/snippet}
    </Banner>
  </div>
{/if}
{#if s.status?.hotkeyError}<div class="message"><Banner tone="warn">{s.status.hotkeyError}</Banner></div>{/if}
{#if s.validation && !empty}<div class="message"><Banner tone="warn">{s.validation}</Banner></div>{/if}

{#if s.loading}<Skeleton shape="panes" label="Loading your profiles" />{/if}

{#snippet repeats(config: Config, what: string)}
  <div class="chips" role="radiogroup" aria-label="How many times">
    <button type="button" class="chip" role="radio" aria-checked={config.loops === null} class:active={config.loops === null} disabled={s.busy} onclick={() => s.edit({ loops: null })}>Until stopped</button>
    <button type="button" class="chip" role="radio" aria-checked={config.loops !== null} class:active={config.loops !== null} disabled={s.busy} onclick={() => s.edit({ loops: config.loops ?? 50 })}>A number of times</button>
  </div>
  {#if config.loops !== null}
    <div class="count"><NumberField label={what} min={1} max={1_000_000} disabled={s.busy} value={config.loops} onchange={(loops) => s.edit({ loops })} /></div>
  {/if}
{/snippet}

{#snippet run(what: string)}
  {#if s.busy}
    <button class="btn danger run" disabled={s.status?.phase === "stopping"} onclick={() => s.stop()}><Square size={14} fill="currentColor" /> Stop {#if s.status?.hotkey}<kbd>F6</kbd>{/if}</button>
  {:else}
    <button class="btn primary run" disabled={!!s.validation || !s.loaded} onclick={() => s.start()}><Play size={15} fill="currentColor" /> {what} {#if s.status?.hotkey}<kbd>F6</kbd>{/if}</button>
  {/if}
{/snippet}

{#snippet bar()}
  <div class="progress">
    <ProgressBar value={s.status?.phase === "countdown" ? null : progress} done={s.status?.phase === "completed"} label="Progress" />
    <span>{s.status?.total ? `${Math.round((progress ?? 0) * 100)}%` : `${s.status?.completed.toLocaleString("en-US")} clicks`}</span>
  </div>
{/snippet}

{#if profile && config && s.profiles}
  <div class="top">
    <Tabs group="clicker" label="Clicker mode" tabs={MODES} value={config.mode} disabled={s.busy} onchange={(mode) => s.edit({ mode })} />
    <div class="profile" role="group" aria-label="Profile">
      <span class="page-status" role="status">
        <span class="dot" class:installed={!s.dirty && !s.saving && !s.validation} class:unsaved={s.dirty || !!s.validation}></span>
        {s.saving ? "Saving…" : s.validation ? "Not saved" : s.dirty ? "Unsaved" : "Saved"}
      </span>
      {#if renaming}
        <form onsubmit={rename}>
          <!-- svelte-ignore a11y_autofocus (the pencil was just pressed) -->
          <input class="input" aria-label="Profile name" bind:value={name} maxlength="80" required disabled={s.busy} autofocus onkeydown={(event) => { if (event.key === "Escape") renaming = false; }} />
          <button type="submit" class="icon-btn" disabled={s.busy || !name.trim()} aria-label="Save the name" title="Save"><Check size={16} /></button>
          <button type="button" class="icon-btn" aria-label="Keep the old name" title="Cancel" onclick={() => (renaming = false)}><X size={16} /></button>
        </form>
      {:else}
        <Select value={profile.id} options={s.profiles.items.map((p) => ({ value: p.id, label: p.name }))} disabled={s.busy || !!s.validation} minWidth="170px" align="end" onchange={(id) => s.selectProfile(id)} ariaLabel="Profile" />
        <button class="icon-btn" disabled={s.busy || !!s.validation || s.profiles.items.length >= 100} title="New profile" aria-label="New profile" onclick={() => s.addProfile()}><Plus size={16} /></button>
        <button class="icon-btn" disabled={s.busy} title="Rename the profile" aria-label="Rename the profile" onclick={() => { name = profile.name; renaming = true; }}><Pencil size={15} /></button>
        <button class="icon-btn" disabled={s.busy || s.profiles.items.length === 1} title="Delete the profile" aria-label="Delete the profile" onclick={removeProfile}><Trash2 size={15} /></button>
      {/if}
    </div>
  </div>

  {#if config.mode === "simple"}
    <div id="clicker-simple-panel" class="simple surface" role="tabpanel" aria-labelledby="clicker-simple-tab">
      <div class="parts">
        <section>
          <h2 class="section-title">How fast <small>{rate}</small></h2>
          <div class="pair">
            <div class="field">
              <span>Time between clicks</span>
              <NumberField
                label="Time between clicks"
                min={10 / perUnit}
                max={MAX_DELAY / perUnit}
                step={unit === "ms" ? 10 : 1}
                disabled={s.busy}
                value={(Number.isFinite(config.intervalMs) ? config.intervalMs : 100) / perUnit}
                onchange={(value) => s.edit({ intervalMs: intervalInMs(value, unit) ?? NaN })}
              />
            </div>
            <div class="field">
              <span>Counted in</span>
              <Select value={unit} options={UNITS} disabled={s.busy} fullWidth onchange={(value) => (unit = value)} ariaLabel="Counted in" />
            </div>
          </div>
          <div class="chips" role="group" aria-label="Common times">
            {#each PRESETS_MS as ms (ms)}
              <button type="button" class="chip" class:active={config.intervalMs === ms} aria-pressed={config.intervalMs === ms} disabled={s.busy} title="{(1000 / ms).toLocaleString("en-US")} a second" onclick={() => s.edit({ intervalMs: ms })}>{unit === "seconds" ? `${ms / 1000} s` : `${ms} ms`}</button>
            {/each}
          </div>
        </section>

        <section>
          <h2 class="section-title">What it clicks, and how many times</h2>
          <div class="pair">
            <div class="field">
              <span>Mouse button</span>
              <Select value={config.button} options={BUTTONS} disabled={s.busy} fullWidth onchange={(button) => s.edit({ button })} ariaLabel="Mouse button" />
            </div>
            <div class="field">
              <span>Click</span>
              <Select value={config.clickType} options={CLICK_TYPES} disabled={s.busy} fullWidth onchange={(clickType) => s.edit({ clickType })} ariaLabel="Click" />
            </div>
          </div>
          <div class="repeat">
            {@render repeats(config, "Number of clicks")}
            {#if config.loops !== null}
              <div class="chips" role="group" aria-label="Common counts">
                {#each COUNTS as count (count)}
                  <button type="button" class="chip" class:active={config.loops === count} aria-pressed={config.loops === count} disabled={s.busy} onclick={() => s.edit({ loops: count })}>{count.toLocaleString("en-US")}</button>
                {/each}
              </div>
            {/if}
          </div>
        </section>
      </div>

      <footer>
        <div class="now">
          <p role="status"><strong>{status}</strong></p>
          {#if hasProgress}{@render bar()}{:else if !s.busy}<p class="hint">It waits 3 seconds first, so there is time to go to the window you want.</p>{/if}
        </div>
        {@render run("Start clicking")}
      </footer>
    </div>
  {:else}
    <div id="clicker-sequence-panel" role="tabpanel" aria-labelledby="clicker-sequence-tab">
      <div class="sequence surface">
        <div class="now">
          <p role="status"><strong>{hasProgress ? status : empty ? "No points yet" : `${config.steps.length} ${config.steps.length === 1 ? "point" : "points"}`}</strong></p>
          {#if hasProgress}{@render bar()}{:else}<p class="hint">{empty ? "Add the first one, then pick its place on the screen." : "Clicks each point in order, then starts again."}</p>{/if}
        </div>
        <div class="repeat">{@render repeats(config, "Number of rounds")}</div>
        {#if picking}
          <span class="picking" role="status"><Crosshair size={15} /> Click a place on the screen… <button class="btn small" onclick={() => s.stop()}>Cancel</button></span>
        {:else}
          {@render run("Start the sequence")}
        {/if}
      </div>

      <!-- A card for each point; the button that adds the next one takes its place in the grid. -->
      <div class="steps">
        <div class="steps-grid">
          {#each config.steps as step, index (step.id)}
            <StepEditor
              {step}
              {index}
              count={config.steps.length}
              disabled={s.busy}
              active={activeStep === index}
              picking={s.pickingId === step.id}
              onchange={(change) => s.updateStep(step.id, change)}
              onpick={() => s.pick(step.id)}
              onremove={() => s.removeStep(step.id)}
              onmove={(direction) => s.moveStep(index, direction)}
            />
          {/each}
          {#if config.steps.length < MAX_POINTS}
            <button type="button" class="add-step" disabled={s.busy} onclick={() => s.addStep()}><Plus size={18} /> Add point {config.steps.length + 1}</button>
          {/if}
        </div>
      </div>
    </div>
  {/if}
{/if}

<style>
  .message { margin-bottom: 14px; }

  .top { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 20px; margin-bottom: 12px; }

  .profile { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }

  .profile .page-status { margin-right: 10px; }

  .unsaved { background: var(--warn); }

  form { display: flex; align-items: center; gap: 4px; }

  form .input { width: 170px; }

  .chips { display: flex; flex-wrap: wrap; gap: 6px; }

  .parts { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); }

  section { display: grid; align-content: start; gap: 14px; min-width: 0; padding: 18px 20px 20px; }

  section + section { border-left: 1px solid var(--line); }

  section .section-title { margin: 0; }

  .pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }

  .field { display: grid; gap: 6px; min-width: 0; color: var(--text-2); font-size: var(--fs-sm); }

  .repeat { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 14px; }

  .count { width: 150px; }

  footer,
  .sequence { display: flex; flex-wrap: wrap; align-items: center; gap: 12px 24px; padding: 14px 20px; }

  footer { border-top: 1px solid var(--line); }

  .now { flex: 1 1 260px; min-width: 0; font-variant-numeric: tabular-nums; }

  .hint { color: var(--text-3); font-size: var(--fs-sm); }

  .progress { display: flex; align-items: center; gap: 12px; margin-top: 6px; color: var(--text-3); font-size: var(--fs-sm); }

  .progress > :global(.track) { flex: 1; }

  .run { min-width: 168px; }

  .btn kbd { margin-left: 4px; border-color: transparent; background: var(--on-kbd); box-shadow: none; color: inherit; }

  .picking { display: inline-flex; align-items: center; gap: 9px; color: var(--accent); font-size: var(--fs-md); font-weight: 600; }

  .sequence { margin-bottom: 12px; }

  .steps { container: steps / inline-size; }

  .steps-grid { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; }

  .add-step { display: flex; align-items: center; justify-content: center; gap: 8px; min-height: 56px; border: 1px dashed rgb(255 255 255 / 0.18); border-radius: var(--radius-md); color: var(--text-2); font-size: var(--fs-md); font-weight: 600; transition: border-color var(--dur-fast), background var(--dur-fast), color var(--dur-fast); }

  .add-step:hover:not(:disabled) { border-color: rgb(var(--accent-rgb) / 0.6); background: var(--hover); color: var(--text-1); }

  .add-step:disabled { opacity: 0.5; }

  /* Alone on its line, the add button is as wide as the line. */
  @container steps (min-width: 860px) and (max-width: 1699.98px) {
    .steps-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .add-step:nth-child(2n + 1) { grid-column: 1 / -1; }
  }

  @container steps (min-width: 1700px) {
    .steps-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
    .add-step:nth-child(3n + 1) { grid-column: 1 / -1; }
  }

  @media (max-width: 1000px) {
    .parts { grid-template-columns: minmax(0, 1fr); }
    section + section { border-top: 1px solid var(--line); border-left: 0; }
  }
</style>
