<script lang="ts">
  import { onMount, tick } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { slide } from "svelte/transition";
  import Radar from "@lucide/svelte/icons/radar";
  import History from "@lucide/svelte/icons/history";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import Check from "@lucide/svelte/icons/check";
  import FolderMinus from "@lucide/svelte/icons/folder-minus";
  import FolderX from "@lucide/svelte/icons/folder-x";
  import FolderDown from "@lucide/svelte/icons/folder-down";
  import Folder from "@lucide/svelte/icons/folder";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Camera from "@lucide/svelte/icons/camera";
  import Mic from "@lucide/svelte/icons/mic";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Copy from "@lucide/svelte/icons/copy";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Trash from "@lucide/svelte/icons/trash";
  import Bell from "@lucide/svelte/icons/bell";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Disclosure from "../../../lib/components/Disclosure.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import CleanupDialog from "../../../lib/components/CleanupDialog.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { formatSize } from "./api";
  import { cleanerState } from "./state.svelte";
  import { ACTION_LABELS, MODULES, health, healthApi, type HealthAction } from "./health.svelte";
  import { CLEANUP_MODULES, cleanupPlan, compatibleActions, filterFindings, selectResults, type ListFilter } from "./health-model";

  let category = $state("cleanup");
  let query = $state("");
  let filter = $state<ListFilter>("all");
  let sort = $state<"name" | "size">("name");

  const sortOptions: readonly SelectOption<"name" | "size">[] = [
    { value: "name", label: "Name" },
    { value: "size", label: "Largest first" },
  ];

  const categoryOptions = $derived<readonly SelectOption<string>[]>([
    { value: "cleanup", label: "All cleanup results" },
    ...MODULES.filter((m) => CLEANUP_MODULES.has(m.id)).map((m) => ({ value: m.id, label: m.title })),
    { value: "controls", label: "All app controls" },
    ...MODULES.filter((m) => !CLEANUP_MODULES.has(m.id)).map((m) => ({ value: m.id, label: m.title })),
  ]);

  const cleanupActionOptions: readonly SelectOption<HealthAction>[] = [
    { value: "deleteKey", label: "Remove registry entry only (backup first)" },
    { value: "forceClean", label: "Force clean: entry and remaining folders" },
  ];
  let showRestore = $state(false);
  let page = $state(1);
  let copiedId = $state<string | null>(null);
  let resultsSummary = $state<HTMLSpanElement | undefined>();
  let scanAndCleanButton = $state<HTMLButtonElement | undefined>();
  const pageSize = 50;
  const disabled = $derived(health.scanning || health.busy || cleanerState.busy);
  const rows = $derived(filterFindings(health.findings, { category, query, filter, sort, failures: health.failures }));
  const pageCount = $derived(Math.max(1, Math.ceil(rows.length / pageSize)));
  const currentPage = $derived(Math.min(page, pageCount));
  const visibleRows = $derived(rows.slice((currentPage - 1) * pageSize, currentPage * pageSize));
  const plan = $derived(cleanupPlan(health.findings, health.selected, health.overrides));
  const controls = $derived(health.picked.filter((f) => !CLEANUP_MODULES.has(f.module)));
  const controlActions = $derived(compatibleActions(controls));
  const selectedBytes = $derived(health.picked.reduce((n, f) => n + (f.size ?? 0), 0));
  const failedCount = $derived(Object.keys(health.failures).filter((id) => health.findings.some((f) => f.id === id)).length);
  const cleanupRun = $derived.by(() => {
    const run = health.cleanupRun;
    if (run?.phase === "scanning") return { ...run, progress: health.fraction, message: `Checked ${health.done} of ${health.total} categories.` };
    if (run?.phase === "cleaning" && health.operation) {
      const { done, total, current } = health.operation;
      return { ...run, progress: total ? done / total : null, message: current || "Updating results." };
    }
    return run;
  });

  function isSharingViolation(msg: string): boolean {
    const m = msg.toLowerCase();
    return m.includes("0x80270028") || m.includes("open in another program") || m.includes("sharing violation") || m.includes("in use");
  }

  function humanizeDetail(detail: string): string {
    const prefix = "Nothing on this PC uses this name: no installed program, running or recently run app, service, Store app, shortcut, command-line tool or game.";
    if (detail.startsWith(prefix)) {
      const remainder = detail.slice(prefix.length).trim();
      const empty = isEmptyFolder(detail);
      if (empty) {
        return `Likely leftover folder. ${remainder}`.replace(/\s+/g, " ").trim();
      }
      return `Residual folder from an uninstalled program. ${remainder}`.replace(/\s+/g, " ").trim();
    }
    if (detail.includes("Rebuilt by the app when needed")) {
      return "Temporary app logs & diagnostic cache. Settings and account sign-ins remain untouched.";
    }
    if (detail.includes("The registered uninstaller") && detail.includes("is missing")) {
      return detail.replace("The registered uninstaller for ", "Broken entry: uninstaller for ").replace("is missing.", "is missing from disk.");
    }
    return detail;
  }
  const moduleTitle = (id: string) => MODULES.find((m) => m.id === id)?.title ?? id;
  const count = (id: string) => health.findings.filter((f) => id === "cleanup" ? CLEANUP_MODULES.has(f.module) : id === "controls" ? !CLEANUP_MODULES.has(f.module) : f.module === id).length;
  const filters: { id: ListFilter; label: string }[] = [{ id: "all", label: "All results" }, { id: "recommended", label: "Recommended" }, { id: "failed", label: "Failed" }];
  const lastSucceeded = $derived(health.lastResults.filter((r) => r.ok).length);
  const lastFailed = $derived(health.lastResults.filter((r) => !r.ok).length);
  const categoryError = $derived(health.reports[category]?.error);
  const permissionIcons: Record<string, typeof Camera> = { Camera, Microphone: Mic, Location: MapPin };
  const moduleIcons: Record<string, typeof FolderX> = {
    leftovers: FolderX,
    broken: CircleAlert,
    redundant: Trash,
    hibernation: SlidersHorizontal,
    permissions: AppWindow,
    notifications: Bell,
    installers: FolderDown,
    suspicious: ShieldAlert,
  };

  onMount(() => health.loadRestore());
  $effect(() => { category; query; filter; sort; page = 1; });

  function chooseRecommended() {
    if (disabled) return;
    health.selected = selectResults(health.selected, rows.filter((f) => f.recommended && f.cleanupAction));
  }
  function controlAction(action: HealthAction) {
    void health.applyBatch(controls.filter((f) => f.actions.includes(action)).map((f) => ({ id: f.id, action })));
  }
  async function changePage(next: number) {
    page = next;
    await tick();
    resultsSummary?.focus({ preventScroll: true });
    resultsSummary?.scrollIntoView({ block: "start" });
  }

  async function copyPath(path: string | null, id: string) {
    if (!path) return;
    try {
      await navigator.clipboard.writeText(path);
      copiedId = id;
      setTimeout(() => {
        if (copiedId === id) copiedId = null;
      }, 2000);
      toast.info("Path copied to clipboard");
    } catch {
      // ignore
    }
  }

  function isFileSystemPath(path: string | null): boolean {
    if (!path) return false;
    return /^[a-zA-Z]:[\\/]|^\\\\|^\//.test(path);
  }

  async function openInExplorer(path: string | null) {
    if (!path) return;
    try {
      await healthApi.reveal(path);
    } catch (e) {
      toast.error(typeof e === "string" ? e : "Could not open in File Explorer");
    }
  }

  function extractIdleDays(detail: string): string | null {
    const match = detail.match(/(\d+)\s+days?/i);
    return match ? `Idle for ${match[1]} days` : null;
  }

  function isEmptyFolder(detail: string): boolean {
    return /is empty/i.test(detail);
  }

  onMount(() => {
    void health.checkElevated();
  });

</script>

<section class="health" aria-label="Software Health">
  <header class="overview">
    <p>Finds what uninstalled programs left behind, and the settings apps keep.</p>
    <div class="actions">
      {#if health.appElevated === false}
        <button class="btn ghost" type="button" {disabled} title="Protected folders and registry keys need it" onclick={() => health.relaunchElevated()}><ShieldAlert size={15} /> Restart as administrator</button>
      {:else if health.appElevated === true}
        <span class="page-status" title="Every system folder and the whole registry can be cleaned"><ShieldCheck size={14} /> Runs as administrator</span>
      {/if}
      {#if health.restore.length}
        <button class="btn" {disabled} aria-expanded={showRestore} onclick={() => showRestore = !showRestore}><History size={15} /> History <span class="count">{health.restore.length}</span></button>
      {/if}
      <button class="btn" {disabled} onclick={() => health.scan()}><Radar size={15} class={health.scanning ? "spin" : undefined} /> {health.scanning ? "Scanning…" : "Scan"}</button>
      <button class="btn primary" type="button" {disabled} bind:this={scanAndCleanButton} onclick={() => health.scanAndClean()} title="Scans, and moves what is surely left over to the Recycle Bin"><Sparkles size={15} /> Scan and clean</button>
    </div>
  </header>

  {#if !cleanupRun && (health.scanning || health.operation)}
    <div class="work surface" role="status">
      {#if health.operation}
        <p>{health.operation.current || "Finishing changes…"}<b>{health.operation.done}/{health.operation.total}</b></p>
        <ProgressBar value={health.operation.total ? health.operation.done / health.operation.total : 0} label="Software Health changes" />
      {:else}
        <p>{health.running.size ? `Scanning ${[...health.running].map(moduleTitle).join(", ")}…` : "Getting ready…"}<b>{health.done}/{health.total}</b></p>
        <ProgressBar value={health.fraction} label="Software Health scan" />
      {/if}
    </div>
  {/if}

  {#if !cleanupRun && health.lastResults.length && !disabled}
    <p class="outcome" role="status"><CheckCheck size={15} /> {lastSucceeded} done{lastFailed ? `, ${lastFailed} need attention` : ""}</p>
  {/if}

  {#if showRestore}
    <section class="history surface" aria-label="Change history">
      <h3 class="section-title">What was changed</h3>
      {#each health.restore as entry (entry.id)}
        <div class="history-row">
          <div><strong>{entry.title}</strong><small>{moduleTitle(entry.module)} · {new Date(entry.at).toLocaleString()}</small></div>
          {#if entry.undo.kind === "recycled"}<span class="muted">In the Recycle Bin of Windows</span>
          {:else}<button class="btn small" {disabled} onclick={() => health.undo(entry)}><RotateCcw size={13} /> Restore</button>{/if}
        </div>
      {/each}
    </section>
  {/if}

  <div class="workspace surface">
    <aside class="categories" aria-label="Software categories">
      {#each [{ id: "cleanup", title: "Cleanup", icon: FolderMinus }, { id: "controls", title: "App controls", icon: SlidersHorizontal }] as group (group.id)}
        <button class="group" class:active={category === group.id} aria-pressed={category === group.id} onclick={() => category = group.id}><group.icon size={17} /><strong>{group.title}</strong><span>{count(group.id)}</span></button>
        {#each MODULES.filter((m) => CLEANUP_MODULES.has(m.id) === (group.id === "cleanup")) as m (m.id)}
          <button class="category" class:active={category === m.id} aria-pressed={category === m.id} onclick={() => category = m.id}>
            <span>{m.title}</span><small class:error={!!health.reports[m.id]?.error}>{health.running.has(m.id) ? "…" : health.reports[m.id]?.error ? "!" : health.reports[m.id] ? count(m.id) : "—"}</small>
          </button>
        {/each}
      {/each}
    </aside>

    <div class="results">
      <div class="mobile-category">
        <label>Category
          <Select bind:value={category} options={categoryOptions} ariaLabel="Category" fullWidth />
        </label>
      </div>
      <div class="search-row">
        <SearchField main label="Search the results" placeholder="Search apps or folders" bind:value={query} />
        <Select bind:value={sort} options={sortOptions} ariaLabel="Sort results" minWidth="150px" align="end" />
      </div>
      <div class="list-tools">
        <div class="chips" role="group" aria-label="Show">
          {#each filters as f (f.id)}<button class="chip" class:active={filter === f.id} aria-pressed={filter === f.id} onclick={() => filter = f.id}>{f.label}</button>{/each}
        </div>
        {#if rows.length > 0}
          <span class="summary" tabindex="-1" bind:this={resultsSummary} aria-label={pageCount > 1 ? `${rows.length} results, page ${currentPage} of ${pageCount}` : undefined}>{rows.length} {rows.length === 1 ? "result" : "results"}</span>
          <div class="tools-actions">
            {#if rows.some((f) => f.recommended)}<button class="btn small" {disabled} onclick={chooseRecommended}><Sparkles size={13} /> Select recommended</button>{/if}
            <button class="btn small ghost" disabled={disabled || !rows.some((f) => f.actions.length)} onclick={() => health.selected = selectResults(health.selected, rows)}>Select all</button>
            {#if health.selected.size}<button class="btn small ghost" {disabled} onclick={() => health.selected = new Set()}>Clear</button>{/if}
          </div>
        {/if}
      </div>
      {#if categoryError}<p class="error" role="alert">{categoryError}</p>{/if}
      {#if category === "cleanup" || category === "controls"}
        {#each MODULES.filter((m) => CLEANUP_MODULES.has(m.id) === (category === "cleanup") && health.reports[m.id]?.error) as m}<p class="error" role="alert">{m.title}: {health.reports[m.id].error}</p>{/each}
      {/if}

      {#if health.appElevated === false && rows.some((f) => f.flags.some((fl) => fl.toLowerCase().includes("admin")))}
        <div class="message">
          <Banner tone="warn">
            Some of these are in protected folders or registry keys, and can only be removed by an administrator.
            {#snippet actions()}<button class="btn small" {disabled} onclick={() => health.relaunchElevated()}>Restart as administrator</button>{/snippet}
          </Banner>
        </div>
      {/if}

      {#if !rows.length}
        {#if !Object.keys(health.reports).length}
          <EmptyState icon={Radar} title="Start with a scan">It looks for leftovers and app settings, and changes nothing by itself.</EmptyState>
        {:else if query || filter !== "all"}
          <EmptyState icon={SearchX} title="Nothing matches">
            {#snippet actions()}<button class="btn" onclick={() => { query = ""; filter = "all"; }}>Show all results</button>{/snippet}
          </EmptyState>
        {:else}
          <EmptyState icon={CheckCheck} title="Nothing here">This category is clean.</EmptyState>
        {/if}
      {:else}
        <ul class="list" aria-label="Software results">
          {#each visibleRows as f (f.id)}
            {@const isSelected = health.selected.has(f.id)}
            {@const hasFailure = !!health.failures[f.id]}
            {@const PermissionIcon = f.module === "permissions" ? (permissionIcons[f.flags[0]] ?? AppWindow) : null}
            {@const ModuleIcon = PermissionIcon ?? (moduleIcons[f.module] ?? FolderX)}
            <li class="card-item surface" class:selected={isSelected} class:failed={hasFailure}>
              <div class="card-top">
                <label class="checkbox-wrap">
                  <input
                    class="check"
                    type="checkbox"
                    aria-label="Select {f.title}{f.module === 'permissions' && f.flags[0] ? `: ${f.flags[0]}` : ''}"
                    disabled={disabled || !f.actions.length}
                    checked={isSelected}
                    onchange={() => health.toggle(f.id)}
                  />
                </label>

                <span class="tile" aria-hidden="true"><ModuleIcon size={17} strokeWidth={1.8} /></span>

                <div class="card-main">
                  <div class="card-header-row">
                    <div class="title-group">
                      <strong class="item-title">{f.title}</strong>
                      {#if f.app && !f.title.startsWith(f.app)}<Badge>{f.app}</Badge>{/if}
                      {#if f.module === "permissions" && f.flags[0]}<Badge>{f.flags[0]}</Badge>{/if}
                      {#if f.recommended}<Badge tone="good">Recommended</Badge>{:else if f.actions.length && f.cleanupAction}<Badge tone="warn">Look first</Badge>{/if}
                      {#if f.enabled !== null}<Badge tone={f.enabled ? "good" : "plain"}>{f.module === "permissions" ? (f.enabled ? "Allowed" : "Blocked") : (f.enabled ? "On" : "Off")}</Badge>{/if}
                      {#if isEmptyFolder(f.detail)}<Badge>Empty</Badge>{/if}
                      {#if extractIdleDays(f.detail)}<Badge>{extractIdleDays(f.detail)}</Badge>{/if}
                    </div>

                    <div class="meta-col">
                      {#if f.module === "permissions" && f.actions.length === 1}
                        <button class="btn small" {disabled} onclick={() => health.applyBatch([{ id: f.id, action: f.actions[0] }])}>
                          {ACTION_LABELS[f.actions[0]]}
                        </button>
                      {:else}
                        <span class="action">{f.cleanupAction ? ACTION_LABELS[health.overrides[f.id] ?? f.cleanupAction] : (!f.actions.length ? "Only to know" : f.actions.map((a) => ACTION_LABELS[a]).join(" / "))}</span>
                      {/if}
                      {#if f.size !== null}
                        <strong class="size-text">{formatSize(f.size)}</strong>
                      {/if}
                    </div>
                  </div>

                  <p class="detail-text">{humanizeDetail(f.detail)}</p>

                  {#if hasFailure}
                    {@const failure = health.failures[f.id]}
                    {@const appName = f.title.split(":")[0].trim()}
                    {#if isSharingViolation(failure)}
                      <Banner tone="bad" title="{appName} is open">Windows does not remove files a program is using. Close it completely, also next to the clock, then try again.</Banner>
                    {:else if failure.includes("code 120") || failure.toLowerCase().includes("administrator") || failure.toLowerCase().includes("access denied")}
                      <Banner tone="bad" title={failure}>
                        Only an administrator can remove it.
                        {#snippet actions()}{#if health.appElevated === false}<button type="button" class="btn small" onclick={() => health.relaunchElevated()}>Restart as administrator</button>{/if}{/snippet}
                      </Banner>
                    {:else}
                      <Banner tone="bad">{failure}</Banner>
                    {/if}
                  {/if}

                  {#if health.kept[f.id] && !hasFailure}
                    <div class="review-box" role="status">
                      <Info size={14} class="info-icon" />
                      <p><strong>Kept:</strong> {health.kept[f.id]}</p>
                    </div>
                  {/if}

                  <Disclosure title={f.actions.includes("forceClean") ? "Details and options" : "Details"}>
                    <div class="details-pane">
                      {#if f.path}
                        <div class="path-box">
                          <Folder size={14} class="path-folder-icon" />
                          <code class="path-code" title={f.path}>{f.path}</code>
                          <button type="button" class="icon-btn" title="Copy the path" aria-label="Copy the path" onclick={() => copyPath(f.path, f.id)}>{#if copiedId === f.id}<Check size={14} />{:else}<Copy size={14} />{/if}</button>
                          {#if isFileSystemPath(f.path)}<button type="button" class="icon-btn" title="Show it in File Explorer" aria-label="Show it in File Explorer" onclick={() => openInExplorer(f.path)}><ExternalLink size={14} /></button>{/if}
                        </div>
                      {/if}

                      {#if f.reviewReason}
                        <div class="review-box">
                          <Info size={14} class="info-icon" />
                          <p>{f.reviewReason}</p>
                        </div>
                      {/if}

                      {#if f.evidence?.length}
                        <ul class="evidence-list" aria-label="Evidence for {f.title}">
                          {#each f.evidence as line, index (index)}<li>{line}</li>{/each}
                        </ul>
                      {/if}

                      {#if f.flags.length}
                        <div class="flags-row">
                          {#each f.flags as flag (flag)}<Badge tone={flag.toLowerCase().includes("admin") ? "warn" : "plain"}>{flag}</Badge>{/each}
                        </div>
                      {/if}

                      {#if f.cleanupAction && f.actions.includes("forceClean")}
                        <div class="cleanup-options-box">
                          <label class="cleanup-label">What cleaning does
                            <Select
                              value={(health.overrides[f.id] ?? f.cleanupAction) as HealthAction}
                              options={cleanupActionOptions}
                              {disabled}
                              ariaLabel="What cleaning does"
                              fullWidth
                              onchange={(val) => {
                                health.overrides = { ...health.overrides, [f.id]: val };
                              }}
                            />
                          </label>
                          <p class="cleanup-hint">The remaining folders go to the Recycle Bin.</p>
                        </div>
                      {/if}
                    </div>
                  </Disclosure>
                </div>
              </div>
            </li>
          {/each}
        </ul>
        {#if pageCount > 1}<div class="pagination"><button class="btn small" disabled={currentPage === 1} onclick={() => changePage(currentPage - 1)}>Previous</button><span>Page {currentPage} of {pageCount}</span><button class="btn small" disabled={currentPage === pageCount} onclick={() => changePage(currentPage + 1)}>Next</button></div>{/if}
      {/if}
    </div>
  </div>

  {#if health.selected.size > 0 || failedCount > 0}
    <footer transition:slide={{ duration: 200, easing: cubicOut }} class="selection surface" aria-label="Selected results">
      <p>
        <strong>{health.selected.size} selected</strong>{selectedBytes > 0 ? `, ${formatSize(selectedBytes)}` : ""}
        {#if health.selected.size > health.picked.length}<span class="gone">{health.selected.size - health.picked.length} are not there after the last scan</span>{/if}
      </p>
      <div class="actions">
        {#each controlActions as choice (choice.action)}<button class="btn" {disabled} onclick={() => controlAction(choice.action)}>{ACTION_LABELS[choice.action]} ({choice.count})</button>{/each}
        {#if failedCount}<button class="btn" {disabled} onclick={() => health.retryFailed()}><RotateCcw size={14} /> Try the {failedCount} failed again</button>{/if}
        <button class="btn primary" disabled={disabled || !plan.length} onclick={() => health.cleanSelected(plan)}><Sparkles size={15} /> Clean {plan.length || "selected"}</button>
      </div>
    </footer>
  {/if}
</section>

{#if cleanupRun}
  <CleanupDialog run={cleanupRun} onClose={() => health.closeCleanup()} returnFocus={() => scanAndCleanButton} />
{/if}

<style>
  .health { display: flex; flex: 1 1 auto; flex-direction: column; min-height: 0; }

  .overview { display: flex; flex: none; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 18px; margin-bottom: 14px; }

  .overview p { color: var(--text-2); font-size: var(--fs-md); }

  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .count { color: var(--text-3); font-weight: 500; }

  .work { display: grid; flex: none; gap: 9px; margin-bottom: 14px; padding: 13px 18px; }

  .work p { display: flex; justify-content: space-between; gap: 16px; font-size: var(--fs-md); }

  .work b { font-variant-numeric: tabular-nums; }

  .outcome { display: flex; flex: none; align-items: center; gap: 8px; margin-bottom: 14px; color: var(--ok); font-size: var(--fs-md); }

  .history { flex: none; margin-bottom: 14px; padding: 16px 18px 6px; }

  .history-row { display: flex; align-items: center; gap: 10px; padding: 9px 0; border-top: 1px solid var(--line); font-size: var(--fs-md); }

  .history-row div { flex: 1; min-width: 0; }

  .history-row strong,
  .history-row small { display: block; overflow-wrap: anywhere; }

  .history-row small,
  .muted { color: var(--text-3); font-size: var(--fs-sm); }

  .workspace { display: grid; flex: 1 1 auto; grid-template-columns: 230px minmax(0, 1fr); min-height: 0; overflow: hidden; }

  .categories { padding: 12px 10px; overflow-y: auto; border-right: 1px solid var(--line); }

  .group,
  .category { display: flex; align-items: center; gap: 9px; width: 100%; min-height: 34px; padding: 6px 12px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-md); text-align: left; }

  .group { margin: 2px 0; color: var(--text-1); }

  .group:nth-of-type(6) { margin-top: 18px; }

  .group :global(svg) { flex: none; }

  .group span,
  .category small { margin-left: auto; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .category { padding-left: 38px; }

  .category span { flex: 1; }

  .category:hover,
  .group:hover { background: var(--hover); }

  .category.active,
  .group.active { background: var(--well); box-shadow: var(--sunk); color: var(--text-1); }

  .results { display: flex; flex: 1 1 auto; flex-direction: column; min-width: 0; min-height: 0; padding: 14px 16px; overflow-y: auto; }

  .search-row { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 8px; }

  .list-tools { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 8px 14px; margin: 12px 0; }

  .chips { display: flex; flex-wrap: wrap; gap: 6px; }

  .summary { color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .summary:focus { outline: none; }

  .tools-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-left: auto; }

  .message { flex: none; margin-bottom: 12px; }

  .list { display: flex; flex: 1 1 auto; flex-direction: column; gap: 8px; margin: 0; padding: 0; overflow-y: auto; list-style: none; }

  .card-item { padding: 11px 14px; transition: border-color var(--dur-fast); }

  .card-item:hover { border-color: rgb(255 255 255 / 0.12); }

  .card-item.selected { border-color: rgb(var(--accent-rgb) / 0.4); }

  .card-item.failed { border-color: color-mix(in srgb, var(--danger) 40%, transparent); }

  .card-top { display: flex; align-items: flex-start; gap: 11px; }

  .checkbox-wrap { display: grid; flex: none; place-items: center; height: 32px; }

  .tile { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .card-main { display: grid; flex: 1; gap: 4px; min-width: 0; }

  .card-header-row { display: flex; align-items: center; justify-content: space-between; gap: 10px; min-height: 32px; }

  .title-group { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; min-width: 0; }

  .item-title { font-size: var(--fs-md); line-height: 1.3; overflow-wrap: anywhere; }

  .meta-col { display: flex; flex: none; align-items: center; gap: 14px; text-align: right; }

  .action { color: var(--text-3); font-size: var(--fs-sm); }

  .size-text { min-width: 52px; font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .detail-text { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.45; overflow-wrap: anywhere; }

  .details-pane { display: grid; gap: 9px; padding-left: 30px; }

  .path-box { display: flex; align-items: center; gap: 4px; padding: 3px 4px 3px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  .path-box :global(.path-folder-icon) { flex: none; margin-right: 6px; color: var(--text-3); }

  .path-code { flex: 1; min-width: 0; font-family: var(--font-mono); font-size: var(--fs-sm); overflow-wrap: anywhere; }

  .review-box { display: flex; align-items: flex-start; gap: 8px; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.45; }

  .review-box :global(.info-icon) { flex: none; margin-top: 2px; color: var(--text-3); }

  .evidence-list { display: grid; gap: 4px; max-height: 14rem; margin: 0; padding: 0 4px 0 18px; overflow-y: auto; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.4; overflow-wrap: anywhere; user-select: text; }

  .flags-row { display: flex; flex-wrap: wrap; gap: 6px; }

  .cleanup-options-box { display: grid; gap: 6px; }

  .cleanup-label { display: grid; gap: 6px; max-width: 450px; color: var(--text-2); font-size: var(--fs-sm); }

  .cleanup-hint { color: var(--text-3); font-size: var(--fs-sm); }

  .error { margin-bottom: 10px; color: var(--danger); font-size: var(--fs-sm); }

  .pagination { display: flex; flex: none; align-items: center; justify-content: flex-end; gap: 10px; margin-top: 12px; color: var(--text-2); font-size: var(--fs-sm); }

  .selection { display: flex; flex: none; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 14px; margin-top: 12px; padding: 11px 16px; }

  .selection p { color: var(--text-2); font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .gone { margin-left: 10px; color: var(--warn); }

  .mobile-category { display: none; }

  @media (max-width: 1000px) {
    .workspace { grid-template-columns: minmax(0, 1fr); }
    .categories { display: none; }
    .mobile-category { display: block; margin-bottom: 12px; }
    .mobile-category label { display: grid; gap: 5px; color: var(--text-2); font-size: var(--fs-sm); }
  }

  @media (max-width: 600px) {
    .tools-actions { width: 100%; margin-left: 0; }
  }
</style>
