<script lang="ts">
  import Activity from "@lucide/svelte/icons/activity";
  import Archive from "@lucide/svelte/icons/archive";
  import FileSearch from "@lucide/svelte/icons/file-search";
  import Radar from "@lucide/svelte/icons/radar";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import Square from "@lucide/svelte/icons/square";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import type { MonitorLog } from "./api";
  import { uninstallState as feature } from "./state.svelte";
  import "./activity.css";

  const capturePage = 12;
  const eventPage = 80;
  const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
  let captureLimit = $state(capturePage);
  let eventLimit = $state(eventPage);
  let expanded = $state<string | null>(null);
  let query = $state("");
  type EventKind = MonitorLog["events"][number]["kind"];
  let kind = $state<"all" | EventKind>("all");
  let searchInput = $state<HTMLInputElement>();

  const status = $derived(feature.monitor);
  const monitoring = $derived(!!(status?.active || status?.starting || feature.monitorAction));
  const badgeLabel = $derived(feature.monitorAction === "stop" ? "Stopping…"
    : status?.awaitingApproval ? "Waiting for approval"
    : status?.starting || feature.monitorAction === "start" ? "Starting…"
    : status?.active ? "Monitoring"
    : status ? "Off" : feature.monitorReadError ? "Unavailable" : "Checking…");
  const activeCapture = $derived(feature.logs.find(log => log.id === expanded));
  const events = $derived.by(() => {
    const text = query.trim().toLocaleLowerCase();
    return (activeCapture?.events ?? []).filter(event =>
      (kind === "all" || event.kind === kind) && (!text || event.path.toLocaleLowerCase().includes(text)));
  });
  const fileCount = $derived(activeCapture?.events.filter(event => event.kind === "file").length ?? 0);

  function toggleCapture(id: string) {
    expanded = expanded === id ? null : id;
    eventLimit = eventPage;
    query = "";
    kind = "all";
  }

  function clearSearch() {
    query = "";
    eventLimit = eventPage;
    searchInput?.focus();
  }

  function setKind(next: typeof kind) {
    kind = next;
    eventLimit = eventPage;
  }
</script>

<section class="uninstall-activity monitor-page" aria-label="Install Monitor">
  <div class="surface activity-panel monitor-controls">
    <header class="activity-header">
      <div class="activity-title">
        <span class="activity-icon"><Radar size={20} /></span>
        <div>
          <h2>Install Monitor</h2>
          <p>See which files and Registry entries an installer changes while MYLE is open.</p>
        </div>
      </div>
      <span class="activity-status monitor-status" data-tone={status?.active ? "success" : monitoring || feature.monitorBusy ? "warning" : "neutral"} role="status">
        <span aria-hidden="true"></span>{badgeLabel}
      </span>
    </header>

    {#if feature.monitorActionError || status?.error}
      <div class="activity-alert" data-tone="danger" role="alert">
        <TriangleAlert size={18} />
        <div><strong>{feature.monitorActionError ? "Couldn't change monitoring" : "Monitoring stopped"}</strong><p>{feature.monitorActionError || status?.error}</p></div>
      </div>
    {:else if status?.cancelled}
      <div class="activity-alert" role="status"><p>Monitoring didn’t start. You can try again below.</p></div>
    {/if}
    {#if monitoring && status?.incomplete}
      <div class="activity-alert" data-tone="warning" role="status">
        <TriangleAlert size={18} />
        <div><strong>Some changes may be missing</strong><p>Windows reported a gap in the capture.</p></div>
      </div>
    {/if}

    {#if monitoring}
      <div class="monitor-session" data-active={status?.active || undefined}>
        <div class="session-copy">
          {#if feature.monitorAction === "stop"}
            <h3>Stopping monitor</h3>
            <p>Finishing the current capture.</p>
          {:else if status?.awaitingApproval}
            <h3>Approve the Windows prompt</h3>
            <p>Windows needs administrator approval before MYLE can record changes.</p>
          {:else if status?.starting || feature.monitorAction === "start"}
            <h3>Getting ready to record</h3>
            <p>Wait for monitoring to start before running setup.</p>
          {:else if status?.mode === "manual"}
            <h3>Watching one installer</h3>
            <p>Run the selected setup file if you haven’t already. Stop monitoring when setup finishes.</p>
          {:else}
            <h3>Watching for installers</h3>
            <p>MYLE records supported installers as they run. Keep MYLE open during setup.</p>
          {/if}
        </div>
        <div class="activity-actions">
          {#if status?.active}
            <span class="session-tracking"><Activity size={17} />{status.tracking} {status.tracking === 1 ? "installer active" : "installers active"}</span>
          {/if}
          <button class="activity-button stop-monitor" disabled={feature.monitorBusy} onclick={() => feature.stopMonitor()}>
            <Square size={14} /> {status?.starting ? "Cancel startup" : "Stop monitoring"}
          </button>
        </div>
      </div>
    {:else if !status}
      <div class="monitor-session" aria-live="polite">
        <p>{feature.monitorReadError ? "Refresh to check whether monitoring is running." : "Checking monitoring status…"}</p>
      </div>
    {:else}
      <div class="monitor-options">
        <article class="monitor-option manual-option">
          <span class="activity-icon"><FileSearch size={19} /></span>
          <div>
            <h3>Watch one installer</h3>
            <p>Choose an EXE or MSI, then run it once monitoring starts.</p>
          </div>
          <button class="activity-button is-primary" disabled={feature.monitorBusy} onclick={() => feature.startMonitor(false)}>Choose installer</button>
        </article>
        <article class="monitor-option">
          <span class="activity-icon"><Activity size={19} /></span>
          <div>
            <h3>Watch automatically</h3>
            <p>Detect supported installers as they start while MYLE is open.</p>
          </div>
          <button class="activity-button" disabled={feature.monitorBusy} onclick={() => feature.startMonitor(true)}>Start automatic monitoring</button>
        </article>
      </div>
      <p class="monitor-note">Windows may ask for administrator approval. Captures are saved on this PC.</p>
    {/if}
  </div>

  <div class="surface activity-panel" aria-labelledby="uninstall-captures-heading">
    <header class="activity-header">
      <div class="activity-title">
        <span class="activity-icon"><Archive size={20} /></span>
        <div><h2 id="uninstall-captures-heading">Saved captures</h2><p>Open a capture to inspect its recorded changes.</p></div>
      </div>
      <div class="activity-actions">
        {#if feature.logs.length}<span class="activity-count">{feature.logs.length} {feature.logs.length === 1 ? "capture" : "captures"}</span>{/if}
        <button class="activity-button is-icon" title="Refresh captures" aria-label="Refresh captures"
          disabled={feature.monitorRefreshing} onclick={() => feature.refreshMonitor()}><RefreshCw size={16} /></button>
      </div>
    </header>

    {#if feature.monitorReadError}
      <div class="activity-alert" data-tone="danger" role="alert">
        <TriangleAlert size={18} />
        <div><strong>Couldn't refresh Install Monitor</strong><p>{feature.monitorReadError}</p></div>
      </div>
    {/if}

    {#if feature.logs.length}
      <ul class="captures">
        {#each feature.logs.slice(0, captureLimit) as log (log.id)}
          <li class:expanded={expanded === log.id}>
            <button type="button" class="capture-toggle" aria-expanded={expanded === log.id}
              aria-controls={expanded === log.id ? "uninstall-capture-details" : undefined} onclick={() => toggleCapture(log.id)}>
              <span class="capture-title">
                <strong>{log.name}</strong>
                <time datetime={new Date(log.at).toISOString()}>{dateFormat.format(log.at)}</time>
              </span>
              <span class="capture-meta">
                {#if log.incomplete}<span class="activity-status" data-tone="warning">Partial capture</span>{/if}
                <span class="activity-count">{log.events.length} {log.events.length === 1 ? "change" : "changes"}</span>
                <span class="capture-toggle-label">{expanded === log.id ? "Hide details" : "View details"}</span>
              </span>
            </button>
            {#if expanded === log.id}
              <div id="uninstall-capture-details" class="capture-details">
                {#if log.incomplete}<p class="capture-warning">This capture may be missing changes.</p>{/if}
                {#if log.events.length}
                  <div class="activity-toolbar capture-toolbar">
                    <div class="activity-search">
                      <Search size={16} />
                      <input bind:this={searchInput} bind:value={query} oninput={() => eventLimit = eventPage}
                        aria-label="Search captured paths" placeholder="Search captured paths" />
                      {#if query}<button class="activity-icon-button" aria-label="Clear path search" title="Clear search" onclick={clearSearch}><X size={15} /></button>{/if}
                    </div>
                    <div class="activity-switch" role="group" aria-label="Change type">
                      <button aria-pressed={kind === "all"} onclick={() => setKind("all")}>All <span>{log.events.length}</span></button>
                      <button aria-pressed={kind === "file"} onclick={() => setKind("file")}>Files <span>{fileCount}</span></button>
                      <button aria-pressed={kind === "registry"} onclick={() => setKind("registry")}>Registry <span>{log.events.length - fileCount}</span></button>
                    </div>
                  </div>
                {/if}
                {#if events.length}
                  <ul class="captured-paths" aria-label="Captured changes">
                    {#each events.slice(0, eventLimit) as event}
                      <li><span data-kind={event.kind}>{event.kind === "file" ? "File" : "Registry"}</span><code class="selectable">{event.path}</code></li>
                    {/each}
                  </ul>
                  {#if events.length > eventLimit}
                    <div class="activity-more">
                      <span>Showing {eventLimit} of {events.length} changes</span>
                      <button class="activity-button" onclick={() => eventLimit += eventPage}>Show more changes</button>
                    </div>
                  {/if}
                {:else}
                  <p class="capture-empty">{!log.events.length ? "No changes were recorded." : query.trim() ? "No paths match your search." : "No changes of this type."}</p>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
      {#if feature.logs.length > captureLimit}
        <div class="activity-more">
          <span>Showing {captureLimit} of {feature.logs.length} captures</span>
          <button class="activity-button" onclick={() => captureLimit += capturePage}>Show more captures</button>
        </div>
      {/if}
    {:else if !feature.monitorReadError}
      <div class="activity-empty">
        <span class="activity-icon"><Archive size={22} /></span>
        {#if !feature.monitorLogsLoaded}
          <strong role="status">Loading captures…</strong>
        {:else}
          <strong>No captures yet</strong>
          <p>{monitoring ? "Captured details appear when an installer finishes." : "Start monitoring and run an installer to record its changes."}</p>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  .monitor-page { display: grid; gap: 16px; }
  .monitor-page .activity-panel { container: monitor-content / inline-size; }
  .monitor-status > span { width: 7px; height: 7px; background: currentColor; border-radius: 50%; }
  .monitor-options { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; padding: 0 var(--activity-pad); }
  .monitor-option {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 12px;
    align-items: start;
    padding: 15px;
    border: 1px solid var(--glass-border);
    border-radius: 11px;
    background: var(--input-fill);
  }
  .manual-option { border-color: rgb(var(--accent-rgb) / .32); }
  .monitor-option .activity-icon { width: 40px; height: 40px; }
  .monitor-option h3, .session-copy h3 { margin: 0; font-size: 1.07rem; }
  .monitor-option p, .session-copy p { margin: 3px 0 0; color: var(--text-2); font-size: .91rem; }
  .monitor-option > button { grid-column: 2; justify-self: start; align-self: end; text-align: start; }
  .monitor-note { margin: 0; padding: 12px var(--activity-pad) 17px; font-size: .86rem; color: var(--text-3); }
  .monitor-session {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 12px;
    margin: 0 var(--activity-pad) var(--activity-pad);
    padding: 15px;
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    background: var(--input-fill);
  }
  .session-copy { flex: 1 1 210px; min-width: 0; }
  .monitor-session[data-active="true"] { border-inline-start: 3px solid var(--ok); }
  .session-tracking { display: inline-flex; gap: 6px; align-items: center; padding-inline: 5px; font-size: .82rem; color: var(--text-2); }
  .stop-monitor { color: var(--activity-danger); }
  .captures, .captured-paths { list-style: none; margin: 0; padding: 0; }
  .captures { border-block-start: 1px solid var(--glass-border); }
  .captures > li + li { border-block-start: 1px solid var(--glass-border); }
  .capture-toggle {
    display: flex;
    width: 100%;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 9px;
    padding: 15px var(--activity-pad);
    text-align: start;
  }
  .capture-toggle:hover, .expanded > .capture-toggle { background: rgb(var(--accent-rgb) / .07); }
  .capture-toggle:focus-visible { outline-offset: -2px; }
  .capture-title { display: grid; min-width: 0; gap: 2px; overflow-wrap: anywhere; }
  .capture-title time { color: var(--text-3); font-size: .8rem; }
  .capture-meta { display: flex; align-items: center; flex-wrap: wrap; gap: 7px; }
  .capture-toggle-label { min-width: 63px; text-align: end; color: rgb(var(--accent-soft-rgb)); font-size: .82rem; }
  .capture-details { padding: 0 var(--activity-pad) 14px; background: var(--solid-fill-bottom); }
  .capture-details .capture-toolbar { padding-inline: 0; border-top: 0; }
  .capture-warning { padding-top: 10px; color: var(--warn); font-size: .83rem; }
  .capture-empty { padding: 12px 0 0; color: var(--text-2); font-size: .9rem; }
  .capture-details .activity-more { padding-inline: 0; }
  .captured-paths { border: 1px solid var(--glass-border); border-radius: 8px; background: var(--input-fill); }
  .captured-paths li { display: grid; grid-template-columns: 60px minmax(0, 1fr); align-items: baseline; gap: 9px; padding: 9px 11px; }
  .captured-paths li + li { border-top: 1px solid var(--glass-border); }
  .captured-paths li > span { font-size: .79rem; color: var(--text-2); }
  .captured-paths li > span[data-kind="registry"] { color: rgb(var(--accent-soft-rgb)); }
  .captured-paths code { font: .78rem/1.5 var(--font-mono); color: var(--text-1); overflow-wrap: anywhere; }
  @container monitor-content (width < 610px) {
    .monitor-options { grid-template-columns: 1fr; }
    .capture-meta { width: 100%; }
    .capture-toggle-label { margin-inline-start: auto; }
  }
  @container monitor-content (width < 390px) {
    .monitor-option > button { grid-column: 1 / -1; }
  }
</style>
