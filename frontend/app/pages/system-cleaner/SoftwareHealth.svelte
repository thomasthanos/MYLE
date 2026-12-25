<script lang="ts">
  /* What uninstalled programs left behind, and what the installed ones may do. The button that cleans is at the top, where Cleanup has it; only the results scroll. */
  import { onMount, untrack } from "svelte";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import Info from "@lucide/svelte/icons/info";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Radar from "@lucide/svelte/icons/radar";
  import SearchX from "@lucide/svelte/icons/search-x";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Banner from "../../../lib/components/Banner.svelte";
  import CleanupDialog from "../../../lib/components/CleanupDialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import { ago, formatDate, formatRelative } from "../../../lib/format";
  import { formatSize } from "./api";
  import CleanerHero from "./CleanerHero.svelte";
  import CleanQuestion from "./CleanQuestion.svelte";
  import { health, type HealthModule } from "./health.svelte";
  import { areOpen, cleanable, cleanupGroups, CLEANUP_MODULES, controlGroups, items, MODULES, modulesOf, named, programsOf, search, type View } from "./health-model";
  import HealthGroup from "./HealthGroup.svelte";
  import HealthHistory from "./HealthHistory.svelte";
  import HealthRail from "./HealthRail.svelte";
  import HealthStart from "./HealthStart.svelte";
  import { cleanerState } from "./state.svelte";

  let { active = true }: { active?: boolean } = $props();

  let view = $state<View>("cleanup");
  let query = $state("");
  let results = $state<HTMLElement>();
  let mainButton = $state<HTMLButtonElement>();

  const disabled = $derived(health.scanning || health.busy || cleanerState.busy);
  const looked = $derived(MODULES.filter((m) => health.reports[m.id]).map((m) => m.id));
  /** What can be cleaned; null until somebody looked for it. */
  const found = $derived(health.scannedAt !== null && looked.some((id) => CLEANUP_MODULES.has(id)) ? health.findings.filter((f) => CLEANUP_MODULES.has(f.module) && f.actions.length) : null);
  const picked = $derived(health.picked);
  const bytes = (rows: { size: number | null }[]) => formatSize(rows.reduce((sum, f) => sum + (f.size ?? 0), 0));
  const inTheWay = $derived(programsOf(picked));
  const lastCleaned = $derived(health.restore.find((entry) => CLEANUP_MODULES.has(entry.module as HealthModule))?.at);

  const modules = $derived(modulesOf(view));
  const missing = $derived(modules.filter((id) => !health.reports[id]));
  const problems = $derived(MODULES.filter((m) => modules.includes(m.id) && health.reports[m.id]?.error));
  const rows = $derived(search(health.findings.filter((f) => modules.includes(f.module)), query));
  const groups = $derived([
    ...cleanupGroups(rows.filter((f) => CLEANUP_MODULES.has(f.module)), health.failures),
    ...controlGroups(rows.filter((f) => !CLEANUP_MODULES.has(f.module))),
  ]);

  const run = $derived.by(() => {
    const run = health.cleanupRun;
    if (run?.phase === "scanning") return { ...run, progress: health.fraction };
    if (run?.phase === "cleaning" && health.operation) {
      const { done, total, current } = health.operation;
      return { ...run, progress: total ? done / total : null, message: current || run.message };
    }
    return run;
  });
  const progress = $derived(run ? null : health.operation ? health.operation.done / Math.max(1, health.operation.total) : health.scanning ? health.fraction : null);
  const parts = $derived(Object.values(health.progress));

  onMount(() => void health.resume());
  $effect(() => {
    if (active) return untrack(() => health.watch());
  });
  $effect(() => {
    void view;
    results?.scrollTo({ top: 0 });
  });

  function lookFor(module: HealthModule) {
    view = module;
    void health.scan([module]);
  }
</script>

<section class="health" aria-label="Software Health">
  <CleanerHero
    label="What was found"
    {progress}
    stats={[
      { label: found?.length ? `Found · ${found.length}` : "Found", value: found ? bytes(found) : "—", pending: health.scanning && !found },
      { label: picked.length ? `Selected · ${picked.length}` : "Selected", value: found ? bytes(picked) : "—" },
      { label: "Last cleaned", value: lastCleaned ? formatRelative(lastCleaned) : "Never", title: lastCleaned ? formatDate(lastCleaned) : undefined, small: true },
    ]}
  >
    {#snippet actions()}
      {#if found}
        <button class="btn" type="button" {disabled} title="Looks again for {named(looked.map((id) => MODULES.find((m) => m.id === id)!.title.toLowerCase()))}" onclick={() => health.scan(looked)}><Radar size={15} /> Scan again</button>
        <button class="btn primary" type="button" bind:this={mainButton} disabled={disabled || !picked.length} onclick={() => health.clean()}><Sparkles size={15} /> Clean{picked.length ? ` ${items(picked.length)}` : ""}</button>
      {:else}
        <button class="btn" type="button" {disabled} title="Only looks, and changes nothing" onclick={() => health.scan()}><Radar size={15} /> Scan</button>
        <button class="btn primary" type="button" bind:this={mainButton} {disabled} title="Also moves what is surely left over to the Recycle Bin" onclick={() => health.scanAndClean()}><Sparkles size={15} /> Scan and clean</button>
      {/if}
    {/snippet}
    {#snippet status()}
      {#if health.operation}<LoaderCircle size={13} class="spin" /> {health.operation.current || "Getting ready…"}
      {:else if health.scanning}<LoaderCircle size={13} class="spin" /> Looking… {parts.filter((part) => part === 1).length} of {parts.length} done
      {:else if !found}<Info size={13} /> Nothing goes for good: files go to the Recycle Bin, and Registry entries are copied first.
      {:else if !found.length}<CheckCheck size={13} /> Nothing to clean. MYLE looked {ago(health.scannedAt)}.
      {:else if !found.some(cleanable)}<ShieldAlert size={13} /> What is left needs an administrator.
      {:else if !picked.length}<Info size={13} /> Tick what should go, then press Clean.
      {:else if inTheWay.length}<span class="warn"><TriangleAlert size={13} /></span> {areOpen(inTheWay)}. Press Clean, and MYLE asks whether to close {inTheWay.length === 1 ? "it" : "them"} first.
      {:else}<CheckCheck size={13} /> Ready to clean. Files go to the Recycle Bin, and Registry entries are copied first.{/if}
    {/snippet}
    {#snippet corner()}
      {#if health.appElevated}<span class="page-status" title="It can also clean what belongs to the whole PC"><ShieldCheck size={13} /> Runs as administrator</span>
      {:else if health.appElevated === false && !groups.some((group) => group.id === "admin")}<button class="btn small ghost" type="button" {disabled} title="To also clean what belongs to the whole PC" onclick={() => health.relaunchElevated()}><ShieldAlert size={13} /> Restart as administrator</button>{/if}
    {/snippet}
  </CleanerHero>

  {#if health.scannedAt === null}
    <HealthStart {disabled} onscan={lookFor} />
  {:else}
    <div class="workspace">
      <HealthRail bind:view bind:query />
      <div class="results" bind:this={results}>
        {#if view === "history"}
          <HealthHistory {disabled} {query} />
        {:else}
          {#each problems as m (m.id)}
            <Banner tone="warn" title="{m.title}: not everything could be checked">
              {health.reports[m.id].error}
              {#snippet actions()}<button class="btn small" type="button" {disabled} onclick={() => health.scan([m.id])}>Try again</button>{/snippet}
            </Banner>
          {/each}
          {#each groups as group (`${group.id}-${!!query}`)}
            {#if group.id === "admin"}
              <HealthGroup {group} {disabled}>
                {#snippet action()}<button class="btn small" type="button" {disabled} title="MYLE comes back here, and looks again" onclick={() => health.relaunchElevated()}><ShieldAlert size={13} /> Restart as administrator</button>{/snippet}
              </HealthGroup>
            {:else}<HealthGroup group={query ? { ...group, folded: false } : group} {disabled} />{/if}
          {:else}
            <div class="surface nothing">
              {#if missing.length === modules.length}
                <EmptyState icon={Radar} title="Nobody looked here yet">
                  {modules.length === 1 ? `${MODULES.find((m) => m.id === view)?.hint}.` : "What starts with Windows, what may use the camera, and who may interrupt you."}
                  {#snippet actions()}<button class="btn" type="button" {disabled} onclick={() => health.scan(modules)}>{health.scanning ? "Looking…" : "Look now"}</button>{/snippet}
                </EmptyState>
              {:else if query}
                <EmptyState icon={SearchX} title="Nothing goes by that name">
                  {#snippet actions()}<button class="btn" type="button" onclick={() => (query = "")}>Show everything</button>{/snippet}
                </EmptyState>
              {:else}<EmptyState icon={CheckCheck} title={CLEANUP_MODULES.has(modules[0]) ? "Nothing left over" : "Nothing here"}>MYLE looked {ago(health.scannedAt)}.</EmptyState>{/if}
            </div>
          {/each}
          {#if groups.length && missing.length && !query}
            <p class="missing">Not looked at yet: {named(missing.map((id) => MODULES.find((m) => m.id === id)!.title.toLowerCase()))}. <button class="link" type="button" {disabled} onclick={() => health.scan(missing)}>Look now</button></p>
          {/if}
        {/if}
      </div>
    </div>
  {/if}
</section>

{#if health.question}<CleanQuestion question={health.question} />{/if}

{#if run}
  <CleanupDialog {run} onClose={() => health.closeCleanup()} returnFocus={() => mainButton}>
    {#snippet actions()}
      {#if health.waiting.some((f) => !health.failures[f.id]) && !health.lastResults.every((r) => r.ok)}<button class="btn" type="button" onclick={() => health.closeAndClean()}>Close {programsOf(health.waiting).length === 1 ? "it" : "them"} and clean</button>{/if}
    {/snippet}
  </CleanupDialog>
{/if}

<style>
  .health { display: flex; flex: 1 1 auto; flex-direction: column; min-height: 0; }

  .warn { display: grid; color: var(--warn); }

  /* It takes the height that is left, whatever is in it: the results scroll in it, and the button above never goes out of sight. */
  .workspace { display: grid; flex: 1 1 0px; grid-template-columns: 236px minmax(0, 1fr); gap: 12px; min-height: 290px; }

  .results { container: results / inline-size; display: flex; flex-direction: column; gap: 12px; min-width: 0; min-height: 0; margin-right: calc(-1 * var(--side-room)); padding-right: var(--side-room); overflow-y: auto; overscroll-behavior: contain; }

  .nothing { display: grid; flex: 1; align-content: center; }

  .missing { padding: 2px 4px; color: var(--text-3); font-size: var(--fs-sm); }

  @media (max-width: 1000px) {
    .workspace { grid-template: auto minmax(0, 1fr) / minmax(0, 1fr); }
  }
</style>
