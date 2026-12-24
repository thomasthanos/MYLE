<script lang="ts">
  import ArrowUpRight from "@lucide/svelte/icons/arrow-up-right";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import X from "@lucide/svelte/icons/x";
  import Popover from "../../../lib/components/Popover.svelte";
  import AppIcon from "./AppIcon.svelte";
  import JobProgress from "./JobProgress.svelte";
  import { appsState, type AppEntry } from "./state.svelte";

  let { app }: { app: AppEntry } = $props();

  const uid = $props.id();
  const status = $derived(appsState.statusOf(app));
  const info = $derived(appsState.statusInfo(app));
  const job = $derived(appsState.jobs[app.id.toLowerCase()]);
  const selected = $derived(appsState.isSelected(app));
  const betterDiscord = $derived(app.id === "Custom.BetterDiscord");
  const vencord = $derived(app.id === "Custom.Vencord");
  const betterDiscordChannels = $derived([
    { key: "stable" as const, label: "Stable", available: info?.stableAvailable, patched: info?.activated },
    { key: "ptb" as const, label: "PTB", available: info?.ptbAvailable, patched: info?.ptbPatched },
  ]);
  const canPatch = $derived(betterDiscordChannels.some((channel) => channel.available && !channel.patched));
  const showActivate = $derived(
    !betterDiscord && !!app.activateLabel && status !== "missing" && status !== "unknown" && !info?.activated && !job &&
      (!vencord || info?.stableAvailable === true),
  );
  const stable = $derived.by(() => {
    if (!vencord) return null;
    if (info?.activated === undefined) return { label: "Checking…", tone: "idle" };
    if (!info.installed) return { label: "Not installed", tone: "idle" };
    if (info.stableAvailable === undefined) return { label: "Checking Stable…", tone: "idle" };
    if (!info.stableAvailable) {
      return { label: "Stable unavailable", tone: "idle", title: "MYLE checks for a classic Discord Stable installation." };
    }
    if (info.activated) return { label: "Stable ✓", tone: "ok", title: "Patch files detected in classic Discord Stable." };
    return { label: "Stable unpatched", tone: "warn", title: "Classic Discord Stable is available to patch." };
  });
  const showPtb = $derived(
    // PTB only means something once the mod is actually here: on a card that
    // says "Not installed", a PTB segment offers something that cannot work.
    vencord && status !== "missing" && status !== "unknown" && info?.ptbAvailable === true,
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

<div class="card surface" class:selected class:working={!!job} class:better-discord={betterDiscord}>
  <input id="{uid}-check" type="checkbox" class="check" checked={selected} disabled={appsState.externallyLocked} onchange={() => appsState.toggle(app)} />
  <label class="main" for="{uid}-check">
    <AppIcon {app} {status} size={32} />
    <span class="names">
      <span class="name" title={app.name}>{app.name}</span>
      {#if betterDiscord}
        <span class="client-type">Classic Discord</span>
      {:else}
        <span class="id" title={app.id}>{app.id}</span>
      {/if}
    </span>
  </label>
  <div class="bottom">
    <div class="foot">
      {#if job}
        <JobProgress {job} />
      {:else if betterDiscord}
        <div class="mod-states" role="group" aria-label="BetterDiscord channels">
          {#each betterDiscordChannels as channel (channel.key)}
            {@const patched = channel.available && channel.patched}
            {@const state = channel.available === undefined ? "checking" : !channel.available ? "not found" : patched ? "patched" : "ready to patch"}
            <span class="status mod-state channel-chip" class:installed={patched} class:ok={patched} class:warn={channel.available && !patched} title={`Discord ${channel.label} ${state}`}>
              {channel.label}
              <span class="channel-indicator" aria-hidden="true">
                {#if patched}<Check size={12} />{:else if channel.available}·{:else if channel.available === undefined}…{:else}–{/if}
              </span>
              <span class="channel-state"> {state}</span>
            </span>
          {/each}
        </div>
      {:else if stable}
        <div class="mod-states">
          <span class="status {status} mod-state" class:ok={stable.tone === "ok"} class:warn={stable.tone === "warn"} title={stable.title}>{stable.label}</span>
          {#if showPtb && info?.ptbPatched === true}
            <span class="status {status} mod-state ok" title="Discord PTB is patched.">PTB ✓</span>
          {:else if showPtb && info?.ptbPatched === false}
            <button
              type="button"
              class="status {status} mod-state warn clickable"
              disabled={appsState.externallyLocked}
              onclick={() => appsState.patchDiscordPtb(app)}
            >
              Patch PTB
            </button>
          {/if}
        </div>
      {:else}
        <span class="status {status}" title={statusTitle}><span class="status-text">{statusText}</span></span>
      {/if}
    </div>
    <div class="actions">
      {#if showActivate}<button class="btn small" disabled={appsState.externallyLocked} onclick={() => appsState.activate(app)}>{vencord ? "Patch Stable" : app.activateLabel}</button>{/if}
      {#if job}
        {#if job.cancellable !== false}
          <button class="icon-btn" title="Cancel" aria-label="Cancel {app.name}" onclick={() => appsState.cancel(app)}><X size={16} /></button>
        {/if}
      {:else if betterDiscord}
        <Popover align="end">
          {#snippet trigger({ toggle, open })}
            {#if canPatch && !appsState.externallyLocked}
              <button type="button" class="btn small patch-trigger" aria-label="BetterDiscord patch actions" aria-expanded={open} aria-controls={open ? `${uid}-actions` : undefined} onclick={toggle}>
                Patch <ChevronDown size={12} />
              </button>
            {:else}
              <button type="button" class="icon-btn" class:active={open} title="BetterDiscord actions" aria-label="BetterDiscord actions" aria-expanded={open} aria-controls={open ? `${uid}-actions` : undefined} onclick={toggle}>
                <Ellipsis size={16} />
              </button>
            {/if}
          {/snippet}
          {#snippet children({ close })}
            <div class="menu patch-menu" id="{uid}-actions" role="group" aria-label="BetterDiscord actions">
              {#each betterDiscordChannels as channel (channel.key)}
                {#if channel.available}
                  <button type="button" class="menu-item" disabled={appsState.externallyLocked} onclick={() => { close(); void appsState.patchBetterDiscord(app, channel.key); }}>
                    <RotateCw size={14} /> {channel.patched ? "Repatch" : "Patch"} Discord {channel.label}
                  </button>
                {/if}
              {/each}
              <button type="button" class="menu-item" onclick={() => { close(); void appsState.openSite(app); }}>
                <ArrowUpRight size={14} /> Open website
              </button>
            </div>
          {/snippet}
        </Popover>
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
  .client-type { color: var(--text-3); font-size: 11px; }
  .bottom { grid-area: bottom; display: flex; flex-wrap: wrap; align-items: center; gap: 6px 8px; min-width: 0; }
  .foot { display: flex; flex: 1 1 128px; align-items: center; min-width: 0; }
  .better-discord:not(.working) .foot { flex-basis: 0; }
  .mod-states { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; min-width: 0; }
  .status { max-width: 100%; min-height: 20px; padding: 2px 7px; border: 1px solid rgb(255 255 255 / 0.035); border-radius: 10px; background: rgb(255 255 255 / 0.015); color: var(--text-3); font-size: 11.25px; font-weight: 500; line-height: 1.35; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
  .mod-state.ok { color: rgb(var(--good-rgb, 62 207 142) / 0.92); }

  .mod-state.warn { color: var(--notice, #ffd9a8); }
  .channel-chip { display: inline-flex; align-items: center; gap: 4px; white-space: nowrap; }
  .channel-indicator { display: grid; width: 12px; place-items: center; font-weight: 700; }
  .channel-state { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .patch-trigger.btn { gap: 4px; padding-inline: 8px; white-space: nowrap; }
  .patch-menu .menu-item { white-space: nowrap; }
  .patch-menu .menu-item:disabled { opacity: 0.55; }

  .mod-state.clickable {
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

  .status.installed { border-color: rgb(var(--good-rgb, 62 207 142) / 0.1); background: rgb(var(--good-rgb, 62 207 142) / 0.035); }
  .status.installed:not(.mod-state) { color: rgb(var(--good-rgb, 80 220 158) / 0.78); }
  .status.update:not(.mod-state) {
    border-color: var(--glass-border);
    background: color-mix(in srgb, var(--text-1) 4%, transparent);
    color: var(--text-2);
  }
  .status.missing, .status.unknown { color: var(--text-3); }
  .actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 6px; max-width: 100%; margin-left: auto; }
  .actions .btn { max-width: 100%; min-height: 26px; height: auto; white-space: normal; overflow-wrap: anywhere; }
</style>
