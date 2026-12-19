<script lang="ts">
  // The confirmation before any uninstall, one app or many: what goes, how big
  // it is, and the two remembered choices (restore point, automatic cleanup).
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import { portal } from "../../../lib/portal";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { formatBytes } from "../../../lib/format";
  import InstalledIcon from "./InstalledIcon.svelte";
  import { installationDetails, type InstalledApp } from "./api";
  import { uninstallActionLabel, uninstallState as feature, type UninstallOperation } from "./state.svelte";

  let { request, onCancel, onConfirm }: {
    request: NonNullable<UninstallOperation["request"]>;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();
  let cancelButton = $state<HTMLButtonElement>();

  const count = $derived(request.apps.length);
  const single = $derived(count === 1);
  // A Steam entry or a folder removal keeps its own wording for one app.
  const question = $derived(single && request.label !== "Uninstall" ? request.title
    : single ? "Uninstall the selected program?" : `Uninstall the selected ${count} programs?`);
  const sized = $derived(request.apps.filter(app => typeof app.sizeBytes === "number"));
  const totalSize = $derived(sized.reduce((total, app) => total + (app.sizeBytes ?? 0), 0));
  const path = $derived(single ? request.apps[0].location ?? request.apps[0].filesLocation : null);

  $effect(() => {
    const frame = requestAnimationFrame(() => cancelButton?.focus({ preventScroll: true }));
    return () => cancelAnimationFrame(frame);
  });

  function sizeOf(app: InstalledApp) {
    if (typeof app.sizeBytes === "number") return formatBytes(app.sizeBytes, app.sizeSource === "steamEstimate" ? 1000 : 1024);
    return app.sizePending ? "Measuring…" : "Size unknown";
  }

  function actionTag(app: InstalledApp) {
    const label = uninstallActionLabel(app);
    if (label !== "Uninstall") return label;
    return app.steamStatus ? "Steam" : "";
  }
</script>

<svelte:window onkeydown={(event) => {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  onCancel();
}} />

<div class="backdrop" role="presentation" transition:fade={{ duration: 140 }} {@attach portal}>
  <div class="dialog glass glass--3" role="dialog" aria-modal="true" aria-labelledby="uninstall-confirm-title" tabindex="-1"
    {@attach dialogFocus} transition:scale={{ start: 0.96, duration: 180, easing: cubicOut }}>
    <header>
      <span class="head-icon" aria-hidden="true"><Trash2 size={19} /></span>
      <h2 id="uninstall-confirm-title">{question}</h2>
      <button class="icon-btn" type="button" aria-label="Close" title="Close" onclick={onCancel}><X size={16} /></button>
    </header>

    <div class="body">
      <ul class="apps" class:single aria-label="Programs selected for removal">
        {#each request.apps as app (app.id)}
          {@const tag = actionTag(app)}
          <li>
            <InstalledIcon {app} />
            <span class="tile-text">
              <strong class="name" title={app.name}>{app.name}</strong>
              {#if single}<small class="details" title={installationDetails(app)}>{installationDetails(app)}</small>{/if}
              {#if tag}<span class="tag">{tag}</span>{/if}
            </span>
            <span class="size">{sizeOf(app)}</span>
          </li>
        {/each}
      </ul>

      {#if !single && sized.length}
        <p class="total">
          <span>{sized.length === count ? "Total size" : `Known size (${sized.length} of ${count})`}</span>
          <strong>{formatBytes(totalSize)}</strong>
        </p>
      {/if}
      {#if path}<p class="path" title={path}>{path}</p>{/if}
      {#if request.notices.length}
        <div class="notes">{#each request.notices as notice}<p>{notice}</p>{/each}</div>
      {/if}
      {#if request.queued}
        <p class="path">MYLE asks for administrator approval once if this queue needs it. Some apps need to be uninstalled on their own.</p>
      {/if}

      <fieldset class="options">
        <legend class="visually-hidden">Uninstall options</legend>
        <label>
          <input type="checkbox" checked={request.options.restorePoint}
            onchange={(event) => feature.setOperationOption("restorePoint", event.currentTarget.checked)} />
          <span><strong>Create a restore point before uninstall</strong><small>Uses Windows System Protection, once, before the first uninstaller runs.</small></span>
        </label>
        <label>
          <input type="checkbox" checked={request.options.autoCleanup}
            onchange={(event) => feature.setOperationOption("autoCleanup", event.currentTarget.checked)} />
          <span><strong>Automatically remove residual files</strong><small>Includes verified app data and settings. Registry entries are backed up, and files can be recovered from the Recycle Bin or a MYLE backup.</small></span>
        </label>
      </fieldset>
    </div>

    <footer>
      <button class="btn" type="button" bind:this={cancelButton} onclick={onCancel}>Cancel</button>
      <button class="btn danger" type="button" disabled={feature.locked} onclick={onConfirm}><Trash2 size={14} /> {request.label}</button>
    </footer>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 91; display: grid; place-items: center; padding: 24px; background: var(--scrim); }
  .dialog {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    gap: 14px;
    width: min(640px, 100%);
    max-height: calc(var(--modal-viewport-height, 100vh) - 48px);
    padding: 20px;
    border-radius: var(--radius-xl);
  }
  header { display: flex; align-items: center; gap: 11px; }
  .head-icon {
    display: grid; place-items: center; flex: none; width: 38px; height: 38px; border-radius: 10px;
    color: color-mix(in srgb, var(--danger) 70%, var(--text-1));
    background: color-mix(in srgb, var(--danger) 13%, transparent);
  }
  h2 { flex: 1; min-width: 0; margin: 0; font-size: 17px; line-height: 1.3; overflow-wrap: anywhere; }
  .body { display: grid; align-content: start; gap: 12px; min-height: 0; overflow: auto; overscroll-behavior: contain; padding: 2px; }
  .apps {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
    gap: 8px;
    max-height: 292px;
    margin: 0;
    padding: 0;
    overflow: auto;
    list-style: none;
  }
  .apps li {
    display: grid;
    justify-items: center;
    align-content: start;
    gap: 7px;
    min-width: 0;
    padding: 13px 9px 11px;
    border: 1px solid var(--glass-border);
    border-radius: 10px;
    background: var(--input-fill);
    text-align: center;
  }
  .apps :global(.app-icon) { width: 44px; height: 44px; border-radius: 11px; }
  .apps :global(.app-icon img) { width: 30px; height: 30px; }
  .tile-text { display: grid; justify-items: inherit; gap: 4px; width: 100%; min-width: 0; }
  .name, .details { display: block; width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .name { font-size: 13px; font-weight: 650; }
  .details { color: var(--text-2); font-size: 12px; }
  .size { color: var(--text-2); font-size: 12px; font-variant-numeric: tabular-nums; white-space: nowrap; }
  .tag {
    max-width: 100%;
    padding: 1px 7px;
    overflow: hidden;
    border-radius: 6px;
    color: rgb(var(--accent-soft-rgb));
    background: rgb(var(--accent-rgb) / .13);
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .apps.single { grid-template-columns: minmax(0, 1fr); }
  .apps.single li { grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; justify-items: start; gap: 12px; text-align: left; }
  .total { display: flex; justify-content: space-between; gap: 10px; margin: 0; padding: 0 2px; color: var(--text-2); font-size: 13px; }
  .total strong { color: var(--text-1); font-variant-numeric: tabular-nums; }
  .path, .notes { margin: 0; color: var(--text-2); font-size: 12.5px; overflow-wrap: anywhere; }
  .path { font-family: var(--font-mono); font-size: 11.5px; }
  .notes p { margin: 0; }
  .notes p + p { margin-top: 6px; }
  .options { display: grid; gap: 10px; min-width: 0; margin: 0; padding: 12px 0 0; border: 0; border-top: 1px solid var(--glass-border); }
  .options label { display: flex; align-items: flex-start; gap: 10px; cursor: pointer; }
  .options input { margin-top: 1px; }
  .options span { display: grid; gap: 2px; min-width: 0; }
  .options strong { font-size: 13px; }
  .options small { color: var(--text-3); font-size: 12px; line-height: 1.35; }
  footer { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; }
  footer .btn { max-width: 100%; height: auto; min-height: 32px; white-space: normal; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; margin: -1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  @media (max-width: 420px) {
    .backdrop { padding: 12px; }
    .dialog { padding: 16px; }
    .apps { grid-template-columns: repeat(auto-fill, minmax(100px, 1fr)); }
  }
</style>
