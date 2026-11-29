<script lang="ts">
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import X from "@lucide/svelte/icons/x";
  import AppIcon from "./AppIcon.svelte";
  import JobProgress from "./JobProgress.svelte";
  import { appsState, type AppEntry } from "./state.svelte";

  let { app }: { app: AppEntry } = $props();

  const uid = $props.id();
  const status = $derived(appsState.statusOf(app));
  const info = $derived(appsState.statusInfo(app));
  const job = $derived(appsState.jobs[app.id.toLowerCase()]);
  const selected = $derived(appsState.isSelected(app));
  const showActivate = $derived(!!app.activateLabel && status !== "missing" && status !== "unknown" && !info?.activated && !job);
  const supportsPtb = $derived(app.id === "Custom.BetterDiscord" || app.id === "Custom.Vencord");
  /**
   * Show whether the mod is active in either detected Discord channel.
   * The separate PTB segment shows and controls the PTB patch.
   */
  const modState = $derived.by(() => {
    if (!supportsPtb) return null;
    if (!info || info.activated === undefined) return { label: "Checking…", tone: "unknown" as const };
    if (info.activated || info.ptbPatched) return { label: "Patched", tone: "ok" as const };
    if (info.installed !== false) return { label: "Needs a patch", tone: "warn" as const };
    return { label: "Not installed", tone: "idle" as const };
  });
  const ptb = $derived(
    // PTB only means something once the mod is actually here: on a card that
    // says "Not installed", a PTB segment offers something that cannot work.
    supportsPtb && status !== "missing" && status !== "unknown" && info?.ptbAvailable === true
      ? info.ptbPatched
        ? "patched"
        : "plain"
      : null,
  );
  const installedVersion = $derived.by(() => {
    const version = info?.version?.trim();
    return version?.toLowerCase() === "unknown" ? undefined : version;
  });
  const offeredVersion = $derived(info?.available?.trim());
  const statusText = $derived.by(() => {
    switch (status) {
      case "update":
        if (!offeredVersion) return "Update available";
        return installedVersion ? `Update ${installedVersion} → ${offeredVersion}` : `WinGet offers ${offeredVersion}`;
      case "installed": return installedVersion ? `Installed · ${installedVersion}` : "Installed";
      case "missing": return app.version ? `Not installed · ${app.version}` : "Not installed";
      default: return "Checking…";
    }
  });
  const statusTitle = $derived(
    status === "update" && !installedVersion ? `${statusText}. Installed version unavailable.` : statusText,
  );
</script>

<div class="card surface" class:selected class:working={!!job}>
  <input id="{uid}-check" type="checkbox" class="check" checked={selected} disabled={appsState.externallyLocked} onchange={() => appsState.toggle(app)} />
  <label class="main" for="{uid}-check">
    <AppIcon {app} {status} size={32} />
    <span class="names">
      <span class="name" title={app.name}>{app.name}</span>
      <span class="id" title={app.id}>{app.id}</span>
    </span>
  </label>
  <div class="bottom">
    <div class="foot">
      {#if job}
        <JobProgress {job} />
      {:else if modState}
        {#if ptb}
          <!-- Clicking the badge changes only the PTB patch. -->
          <button
            type="button"
            class="status {status} mod-state clickable"
            class:ok={modState.tone === "ok"}
            class:warn={modState.tone === "warn"}
            title={ptb === "patched"
              ? "Discord PTB is patched. Click to undo the PTB patch."
              : "Click to patch Discord PTB."}
            disabled={appsState.externallyLocked}
            onclick={() => (ptb === "patched" ? appsState.unpatchDiscordPtb(app) : appsState.patchDiscordPtb(app))}
          >
            {modState.label}<span class="ptb-part">PTB{ptb === "patched" ? " ✓" : ""}</span>
          </button>
        {:else}
          <span class="status {status} mod-state" class:ok={modState.tone === "ok"} class:warn={modState.tone === "warn"}>{modState.label}</span>
        {/if}
      {:else}
        <span class="status {status}" title={statusTitle}><span class="status-text">{statusText}</span></span>
      {/if}
    </div>
    <div class="actions">
      {#if showActivate}<button class="btn small" disabled={appsState.externallyLocked} onclick={() => appsState.activate(app)}>{app.activateLabel}</button>{/if}
      {#if job}
        <button class="icon-btn" title="Cancel" aria-label="Cancel {app.name}" onclick={() => appsState.cancel(app)}><X size={16} /></button>
      {:else}
        <button class="icon-btn" title="Open website" aria-label="Open the {app.name} website" onclick={() => appsState.openSite(app)}><ArrowUpRight size={16} /></button>
      {/if}
    </div>
  </div>
</div>

<style>
  /* Off-screen cards skip layout and paint: the catalog is well over a thousand elements. */
  .card { position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: "main check" "bottom bottom"; grid-template-rows: 1fr auto; gap: 12px 8px; min-width: 0; padding: 13px 13px 11px; content-visibility: auto; contain-intrinsic-size: auto 118px; transition: border-color var(--dur-fast), background var(--dur-fast); }
  .card:hover { border-color: rgb(255 255 255 / 0.12); }
  .card.selected {
    --selection-tint: color-mix(in srgb, var(--text-1) 4%, transparent);
    border-color: color-mix(in srgb, var(--text-3) 48%, var(--solid-fill-top));
    background: linear-gradient(var(--selection-tint), var(--selection-tint)), var(--surface-fill);
  }
  .check { grid-area: check; justify-self: end; }
  .check:checked { border-color: rgb(var(--accent-rgb) / 0.55); background: var(--control-face), color-mix(in srgb, rgb(var(--accent-rgb)) 42%, color-mix(in srgb, var(--text-1) 12%, var(--bg-1))); }
  .check:checked:hover:not(:disabled) { background: var(--control-face), color-mix(in srgb, rgb(var(--accent-rgb)) 48%, color-mix(in srgb, var(--text-1) 12%, var(--bg-1))); }
  .main { grid-area: main; align-self: start; display: flex; align-items: center; gap: 11px; min-width: 0; }
  .names { display: grid; min-width: 0; }
  .name, .status-text {
    display: -webkit-box;
    overflow: hidden;
    overflow-wrap: anywhere;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
  }
  .name { font-weight: 600; }
  .id { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-3); font-family: var(--font-mono); font-size: 11px; }
  .bottom { grid-area: bottom; display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; min-width: 0; }
  .foot { display: flex; flex: 1 1 128px; align-items: center; min-width: 0; }
  .status { max-width: 100%; min-height: 20px; padding: 2px 7px; border: 1px solid rgb(255 255 255 / 0.035); border-radius: 10px; background: rgb(255 255 255 / 0.015); color: var(--text-3); font-size: 11.25px; font-weight: 500; line-height: 1.35; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
  .mod-state.ok { color: rgb(62 207 142 / 0.92); }

  .mod-state.warn { color: #ffd9a8; }

  /* The badge is also the PTB control when PTB is present: same pill, clickable. */
  .mod-state.clickable {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    text-align: left;
    cursor: pointer;
    transition: border-color var(--dur-fast), background var(--dur-fast), color var(--dur-fast);
  }

  .mod-state.clickable:hover:not(:disabled) {
    border-color: rgb(var(--accent-rgb) / 0.45);
    color: var(--ok);
  }

  .mod-state.clickable:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .mod-state .ptb-part {
    flex: none;
    padding-left: 7px;
    border-left: 1px solid rgb(255 255 255 / 0.16);
    color: var(--danger);
    opacity: 0.85;
  }

  .mod-state.clickable:hover:not(:disabled) .ptb-part {
    opacity: 1;
  }

  .status.installed { border-color: rgb(62 207 142 / 0.1); background: rgb(62 207 142 / 0.035); color: rgb(80 220 158 / 0.78); }
  .status.update:not(.mod-state) {
    border-color: var(--glass-border);
    background: color-mix(in srgb, var(--text-1) 4%, transparent);
    color: var(--text-2);
  }
  .status.missing, .status.unknown { color: var(--text-3); }
  .status.mod-state.clickable { color: var(--ok); }
  .actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 6px; max-width: 100%; margin-left: auto; }
  .actions .btn { max-width: 100%; min-height: 26px; height: auto; white-space: normal; overflow-wrap: anywhere; }
</style>
