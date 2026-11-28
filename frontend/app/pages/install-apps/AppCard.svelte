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
   * A Discord mod is judged by the channel that matters — the main Discord — and
   * only that is written out. PTB is a small chip that patches on click, shown
   * only when PTB is actually installed, instead of a second status line and two
   * more buttons on every card.
   */
  const modState = $derived.by(() => {
    if (!supportsPtb) return null;
    if (!info || info.activated === undefined) return { label: "Checking…", tone: "unknown" as const };
    if (info.activated) return { label: "Patched", tone: "ok" as const };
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
  const statusText = $derived.by(() => {
    switch (status) {
      case "update": return `Update ${info?.version ?? ""} → ${info?.available ?? ""}`.replace("  ", " ");
      case "installed": return info?.version ? `Installed · ${info.version}` : "Installed";
      case "missing": return app.version ? `Not installed · ${app.version}` : "Not installed";
      default: return "Checking…";
    }
  });
</script>

<div class="card surface" class:selected class:working={!!job}>
  <input id="{uid}-check" type="checkbox" class="check" checked={selected} disabled={appsState.externallyLocked} onchange={() => appsState.toggle(app)} />
  <label class="main" for="{uid}-check">
    <AppIcon {app} {status} size={32} />
    <span class="names">
      <span class="name">{app.name}</span>
      <span class="id">{app.id}</span>
    </span>
  </label>
  <div class="foot">
    {#if job}
      <JobProgress {job} />
    {:else if modState}
      {#if ptb}
        <!-- One badge, two facts: the main Discord's state, and PTB after the
             dot. Clicking the badge itself patches (or unpatches) PTB, which is
             the only thing PTB ever needed on this card. -->
        <button
          type="button"
          class="status {status} mod-state clickable"
          class:ok={modState.tone === "ok"}
          class:warn={modState.tone === "warn"}
          title={ptb === "patched"
            ? "The main Discord is patched, and so is PTB — click to undo PTB"
            : "The main Discord is patched — click to patch Discord PTB as well"}
          disabled={appsState.externallyLocked}
          onclick={() => (ptb === "patched" ? appsState.unpatchDiscordPtb(app) : appsState.patchDiscordPtb(app))}
        >
          {modState.label}<span class="ptb-part">PTB{ptb === "patched" ? " ✓" : ""}</span>
        </button>
      {:else}
        <span class="status {status} mod-state" class:ok={modState.tone === "ok"} class:warn={modState.tone === "warn"}>{modState.label}</span>
      {/if}
    {:else}
      <span class="status {status}">{statusText}</span>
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

<style>
  /* Off-screen cards skip layout and paint: the catalog is well over a thousand elements. */
  .card { position: relative; display: grid; grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: "main check" "foot actions"; gap: 12px 8px; min-width: 0; padding: 13px 13px 11px; content-visibility: auto; contain-intrinsic-size: auto 118px; transition: border-color var(--dur-fast), background var(--dur-fast); }
  .card:hover { border-color: rgb(255 255 255 / 0.12); }
  .card.selected { border-color: rgb(var(--accent-rgb) / 0.45); background: var(--selected); }
  .check { grid-area: check; justify-self: end; }
  .main { grid-area: main; display: flex; align-items: center; gap: 11px; min-width: 0; }
  .names { display: grid; min-width: 0; }
  .name, .id { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .name { font-weight: 600; }
  .id { color: var(--text-3); font-family: var(--font-mono); font-size: 11px; }
  .foot { grid-area: foot; align-self: stretch; display: flex; align-items: center; min-width: 0; }
  .status { display: inline-flex; align-items: center; max-width: 100%; height: 20px; padding: 0 7px; overflow: hidden; border: 1px solid rgb(255 255 255 / 0.035); border-radius: 999px; background: rgb(255 255 255 / 0.015); color: var(--text-3); font-size: 11.25px; font-weight: 500; line-height: 18px; white-space: nowrap; text-overflow: ellipsis; font-variant-numeric: tabular-nums; }
  .mod-state.ok { color: rgb(62 207 142 / 0.92); }

  .mod-state.warn { color: #ffd9a8; }

  /* The badge is also the PTB control when PTB is present: same pill, clickable. */
  .mod-state.clickable {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font: inherit;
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
    padding-left: 7px;
    border-left: 1px solid rgb(255 255 255 / 0.16);
    color: var(--danger);
    opacity: 0.85;
  }

  .mod-state.clickable:hover:not(:disabled) .ptb-part {
    opacity: 1;
  }

  .status.installed { border-color: rgb(62 207 142 / 0.1); background: rgb(62 207 142 / 0.035); color: rgb(80 220 158 / 0.78); }
  .status.update { border-color: rgb(var(--accent-rgb) / 0.12); background: linear-gradient(180deg, rgb(var(--accent-rgb) / 0.07), rgb(var(--accent-rgb) / 0.03)); color: rgb(var(--accent-soft-rgb) / 0.9); }
  .status.missing, .status.unknown { color: var(--text-3); }
  .status.mod-state.clickable { color: var(--ok); }
  .actions { grid-area: actions; display: flex; align-items: center; justify-content: flex-end; gap: 6px; }
</style>
