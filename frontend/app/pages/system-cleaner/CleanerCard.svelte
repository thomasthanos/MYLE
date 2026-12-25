<script lang="ts">
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Boxes from "@lucide/svelte/icons/boxes";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import FolderDown from "@lucide/svelte/icons/folder-down";
  import Globe from "@lucide/svelte/icons/globe";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import ImageIcon from "@lucide/svelte/icons/image";
  import Layers from "@lucide/svelte/icons/layers";
  import Lock from "@lucide/svelte/icons/lock";
  import Radar from "@lucide/svelte/icons/radar";
  import Recycle from "@lucide/svelte/icons/recycle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Zap from "@lucide/svelte/icons/zap";
  import Badge from "../../../lib/components/Badge.svelte";
  import { formatSize, type CleanerCategory } from "./api";
  import { DOWNLOADS } from "./downloads";
  import { cleanerState } from "./state.svelte";
  import { health } from "./health.svelte";

  let { category, index, sweeping }: { category: CleanerCategory; index: number; sweeping: boolean } = $props();
  const disabledReasonId = $props.id();
  const isDownloads = $derived(category.id === DOWNLOADS);
  const downloadCount = $derived(cleanerState.downloads?.items.length ?? 0);

  const icons: Record<string, typeof HardDrive> = {
    temp: FileClock, prefetch: Zap, "recycle-bin": Recycle, update: RefreshCw, thumbnails: ImageIcon, errors: TriangleAlert, downloads: FolderDown,
    browser: Globe, "app-cache": AppWindow, "shader-cache": Layers, "developer-cache": Boxes,
  };
  const Icon = $derived(icons[category.icon] ?? HardDrive);
  const measured = $derived(cleanerState.sizes[category.id]);
  const checked = $derived(cleanerState.isTicked(category.id));
  const requiresAdmin = $derived(cleanerState.requiresAdmin(category));
  const scanningSystemFiles = $derived(cleanerState.phase === "scanning-all" && category.mayNeedAdmin);
  const pending = $derived((cleanerState.scanning && !requiresAdmin && !measured) || (scanningSystemFiles && category.adminOnly));
  /** Every card the scan looks at, until all of it is done. */
  const lit = $derived(sweeping && (!requiresAdmin || cleanerState.phase === "scanning-all"));
  const locked = $derived(measured?.locked ?? false);
  const limitedToUser = $derived(category.mayNeedAdmin && !cleanerState.adminGranted && !category.adminOnly);
  /** Emptied since the last scan: off until the next one measures it again. */
  const done = $derived(cleanerState.isCleaned(category.id));
  const disabledReason = $derived.by(() => {
    if (pending || (cleanerState.scanning && !requiresAdmin)) return "Wait for the scan to finish.";
    if (cleanerState.phase === "cleaning") return "Wait for the cleanup to finish.";
    if (health.scanning) return "Wait for the Software Health scan to finish.";
    if (health.busy) return "Wait for the Software Health operation to finish.";
    if (requiresAdmin) return cleanerState.appElevated
      ? "Run Scan to measure this system folder."
      : "Choose Scan everything and approve administrator access to scan this category.";
    if (!cleanerState.scanned) return "Run a scan before selecting this category.";
    if (done) return "This category was already processed. Scan again to select it.";
    if (!measured) return "Scan again to measure this category before selecting it.";
    if (isDownloads && !downloadCount) return "No Downloads items to delete.";
    return "";
  });
  const canTick = $derived(!disabledReason);
</script>

<article class="card surface" class:blocked={!canTick} class:on={checked} class:done class:admin={requiresAdmin} class:scanning={lit} class:working={cleanerState.phase === "cleaning" && checked} style:--scan-delay="{index * 45}ms" data-tip-override={disabledReason}>
  <!-- The whole head ticks the box: a big target, and the cursor shows when it cannot. -->
  <label class="head">
    <span class="icon"><Icon size={18} strokeWidth={1.7} /></span>
    <span class="titles">
      <span class="name">{category.title} {#if category.adminOnly}<Badge tone="warn">Administrator</Badge>{/if}</span>
      <span class="desc">{category.description}</span>
    </span>
    {#if pending}
      <span class="scan-state" role="img" aria-label="Scanning" title="Scanning"><Radar size={15} /></span>
    {:else if measured && !requiresAdmin}
      <strong class="size measured">{formatSize(measured.bytes)}</strong>
    {:else}
      <span class="size unread">—</span>
    {/if}
    <input class="check" type="checkbox" aria-label="Include {category.title}" aria-describedby={canTick ? undefined : disabledReasonId} {checked} disabled={!canTick} onchange={() => cleanerState.toggle(category.id)} />
  </label>
  <div class="foot">
    {#if done}
      <span class="hint cleaned"><CheckCheck size={13} /> Cleaned{measured?.bytes ? " · what is left could not go" : ""}</span>
    {:else}
      <span class="hint" data-tip={limitedToUser && measured ? "Scan everything also counts the shared Windows files." : category.hint}>
        {#if scanningSystemFiles && !category.adminOnly}
          {#if measured}{measured.files.toLocaleString()} user files <span aria-hidden="true">·</span>{/if}
          <span class="scan-state"><Radar size={12} /> Scanning system files</span>
        {:else if requiresAdmin && !pending}
          <Lock size={11} /> System folder · not scanned
        {:else if !pending && measured && limitedToUser}
          {measured.files.toLocaleString()} user files
        {:else if !pending && locked}
          <Lock size={11} /> Some files could not be read
        {:else if isDownloads && cleanerState.scanned}
          {#if downloadCount}
            {downloadCount.toLocaleString()} {downloadCount === 1 ? "item" : "items"} to delete permanently
          {:else}
            No items eligible for cleanup
          {/if}
        {:else if measured?.files}
          {measured.files.toLocaleString()} files · {category.hint}
        {:else}
          {category.hint}
        {/if}
      </span>
    {/if}
  </div>
  {#if disabledReason}<span id={disabledReasonId} hidden>{disabledReason}</span>{/if}
</article>

<style>
  .card { position: relative; isolation: isolate; display: flex; flex-direction: column; gap: 10px; min-width: 0; padding: 14px 16px; transition: border-color var(--dur-fast); }
  .card:where(:not(.blocked)):hover { border-color: rgb(255 255 255 / 0.14); }
  .card.blocked, .card.blocked .head { cursor: not-allowed; }
  .card.on:not(.blocked) { border-color: rgb(var(--accent-rgb) / 0.44); background: linear-gradient(120deg, rgb(var(--accent-rgb) / 0.075), transparent 65%), var(--surface-fill); }
  .card.on:not(.blocked):hover { border-color: rgb(var(--accent-rgb) / 0.62); }
  .card:has(.check:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  .card.working { border-color: rgb(var(--accent-rgb) / 0.55); }
  .card.scanning { border-color: rgb(var(--accent-rgb) / 0.42); overflow: hidden; }
  .card.scanning::before { content: ""; position: absolute; z-index: -1; inset: 0; opacity: 0; pointer-events: none; background: linear-gradient(110deg, transparent 31%, rgb(var(--accent-rgb) / 0.16) 50%, transparent 68%); animation: scan-sweep 1.7s linear var(--scan-delay) infinite; }
  .scan-state { display: inline-flex; align-items: center; gap: 5px; flex: none; color: rgb(var(--accent-soft-rgb)); font-size: var(--fs-sm); font-weight: 600; }
  .scan-state :global(svg) { animation: scan-radar 1.7s linear infinite; }
  .size.measured { animation: scan-result 420ms var(--ease-out) both; }
  .size.unread { color: var(--text-3); }
  @keyframes scan-sweep { 0% { transform: translateX(-75%); opacity: 0; } 20%, 80% { opacity: 1; } 100% { transform: translateX(75%); opacity: 0; } }
  @keyframes scan-radar { to { transform: rotate(1turn); } }
  @keyframes scan-result { from { opacity: 0; transform: translateY(4px); color: rgb(var(--accent-soft-rgb)); } }
  @media (prefers-reduced-motion: reduce) {
    .card.scanning::before { display: none; }
    .scan-state :global(svg), .size.measured { animation: none; }
  }
  .card.done .desc { color: var(--text-3); }
  /* System folders without administrator approval stay fainter until an enabled card is hovered or a control receives focus. */
  .card.admin:where(:not(.scanning)) { opacity: 0.58; transition: border-color var(--dur-fast), opacity var(--dur-med) var(--ease-out); }
  .card.admin:where(:not(.blocked)):hover, .card.admin:where(:not(.scanning)):focus-within { opacity: 0.92; }
  .head { display: flex; align-items: flex-start; gap: 10px; cursor: pointer; }
  .head .check { margin-top: 1px; }
  .icon { display: grid; place-items: center; width: 32px; height: 32px; flex: none; border-radius: var(--radius-sm); background: var(--tile-fill); color: var(--tile-ink); box-shadow: var(--tile-shadow); }
  .titles { flex: 1; min-width: 0; }
  .name { display: flex; flex-wrap: wrap; align-items: center; gap: 2px 8px; overflow-wrap: anywhere; font-size: var(--fs-md); font-weight: 600; line-height: 1.25; }
  .desc { display: block; margin-top: 2px; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.3; }
  /* As wide for a sign as for a size: the words beside it do not wrap anew while a scan runs. */
  .size, .head .scan-state { min-width: 58px; justify-content: flex-end; text-align: right; }
  .size { flex: none; font-size: var(--fs-md); font-weight: 600; font-variant-numeric: tabular-nums; }
  .foot { display: flex; align-items: center; margin-top: auto; padding-top: 8px; border-top: 1px solid var(--line); }
  .hint { display: flex; align-items: center; gap: 4px; color: var(--text-2); font-size: var(--fs-sm); flex-wrap: wrap; }
  .cleaned :global(svg) { color: var(--ok); }
</style>
