<script lang="ts">
  /* One thing Software Health found, on a line of its own. Pressed, it says all that is known about it. */
  import { cubicOut } from "svelte/easing";
  import { slide } from "svelte/transition";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Bell from "@lucide/svelte/icons/bell";
  import Camera from "@lucide/svelte/icons/camera";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Copy from "@lucide/svelte/icons/copy";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import Globe from "@lucide/svelte/icons/globe";
  import ListX from "@lucide/svelte/icons/list-x";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import Mic from "@lucide/svelte/icons/mic";
  import PackageOpen from "@lucide/svelte/icons/package-open";
  import Power from "@lucide/svelte/icons/power";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import Badge from "../../../lib/components/Badge.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { formatSize } from "./api";
  import { ACTION_LABELS, health, healthApi, type Finding, type HealthAction } from "./health.svelte";
  import { CLEANUP_MODULES, cleanable } from "./health-model";
  import { programIcon } from "./program-icon";

  let { finding: f, disabled }: { finding: Finding; disabled: boolean } = $props();

  const still = matchMedia("(prefers-reduced-motion: reduce)");
  const id = $props.id();
  let open = $state(false);
  let copied = $state(false);
  let using = $state(false);
  let line = $state<HTMLElement>();
  /** The line under the name has no room for all of it. */
  let cut = $state(false);

  const cleanup = $derived(CLEANUP_MODULES.has(f.module));
  const picture = $derived(f.flags[0] === "Website" || f.flags[0] === "Extension" ? programIcon(f.app) : programIcon(f.title, f.app));
  const flagIcons: Record<string, typeof Folder> = { Camera, Microphone: Mic, Location: MapPin, Website: Globe };
  const moduleIcons: Record<Finding["module"], typeof Folder> = {
    leftovers: Folder, broken: ListX, redundant: FileText, installers: PackageOpen, hibernation: Power, permissions: AppWindow, notifications: Bell, suspicious: ShieldAlert,
  };
  const Icon = $derived(flagIcons[f.flags[0]] ?? (f.flags.includes("Registry") ? ListX : moduleIcons[f.module]));
  const failure = $derived(health.failures[f.id]);
  const evidence = $derived(f.evidence ?? []);
  /** There is more to say than the line does. */
  const more = $derived(!!f.path || evidence.length > 0 || !!f.reviewReason || !!f.cleanupAction);
  const onDisk = $derived(!!f.path && /^[a-z]:[\\/]/i.test(f.path));
  /** The way back or forth of something that is on or off. */
  const turn = $derived(f.enabled === null ? undefined : f.actions.find((action) => ["disable", "enable", "revoke", "allow", "mute", "unmute"].includes(action)));
  const buttons = $derived(cleanup || turn ? [] : f.actions);
  const entryOptions: readonly SelectOption<HealthAction>[] = [
    { value: "deleteKey", label: "Removes the entry only" },
    { value: "forceClean", label: "Removes the entry, and the folders that are left" },
  ];
  const cleaning = $derived(f.cleanupAction === "deleteKey" ? "The Registry entry goes, after a copy of it is kept for the history." : "It goes to the Recycle Bin.");

  function turnOver() {
    if (!more) return;
    cut = !!line && line.scrollWidth > line.clientWidth;
    open = !open;
  }
  async function use(action: HealthAction) {
    using = true;
    await health.use(f, action);
    using = false;
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(f.path!);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch (e) {
      toast.error(errorMessage(e));
    }
  }
  const show = () => healthApi.reveal(f.path!).catch((e) => toast.error(errorMessage(e)));
</script>

<li class:open>
  <div class="line">
    {#if cleanup && f.actions.length}
      <input type="checkbox" aria-label="Choose {f.title}" title={cleanable(f) ? undefined : "Only an administrator can clean it"} disabled={disabled || !cleanable(f)} checked={health.selected.has(f.id) && cleanable(f)} onchange={() => health.toggle(f.id)} />
    {/if}
    <svelte:element this={more ? "button" : "div"} type={more ? "button" : undefined} class="main" aria-expanded={more ? open : undefined} aria-controls={more ? `${id}-more` : undefined} role={more ? undefined : "presentation"} onclick={turnOver}>
      <span class="tile" aria-hidden="true">{#if using}<LoaderCircle size={16} class="spin" />{:else if picture}<img src={picture} alt="" draggable="false" />{:else}<Icon size={16} strokeWidth={1.8} />{/if}</span>
      <span class="text">
        <span class="title"><strong>{f.title}</strong>{#if cleanup && f.blocked?.kind === "program" && !failure}<Badge tone="warn">{f.blocked.name} is open</Badge>{/if}</span>
        {#if failure}<small class="failure">{failure}</small>{:else if f.detail || f.path}<small bind:this={line}>{f.detail || f.path}</small>{/if}
      </span>
      {#if f.path && f.detail}<code class="path" title={f.path}>{f.path}</code>{/if}
      {#if f.size !== null}<span class="size">{formatSize(f.size)}</span>{/if}
    </svelte:element>
    {#if turn}
      <input type="checkbox" class="switch" role="switch" aria-label="{ACTION_LABELS[turn]} {f.title}" title={f.blocked?.kind === "admin" ? "Only an administrator can change it" : ACTION_LABELS[turn]} checked={f.enabled} disabled={disabled || f.blocked?.kind === "admin"}
        onchange={(event) => { event.currentTarget.checked = !!f.enabled; void use(turn); }} />
    {/if}
    {#each buttons as action (action)}<button type="button" class="btn small" {disabled} onclick={() => use(action)}>{ACTION_LABELS[action]}</button>{/each}
    <button type="button" class="icon-btn chevron" class:none={!more} tabindex="-1" aria-hidden="true" onclick={turnOver}><ChevronDown size={16} /></button>
  </div>

  {#if open}
    <div id="{id}-more" class="more" class:cleanup transition:slide={{ duration: still.matches ? 0 : 180, easing: cubicOut }}>
      <dl class="selectable">
        {#if f.path}
          <dt>Where</dt>
          <dd class="where"><code>{f.path}</code>
            <button type="button" class="icon-btn" title="Copy the path" aria-label="Copy the path" onclick={copy}>{#if copied}<Check size={14} />{:else}<Copy size={14} />{/if}</button>
            {#if onDisk}<button type="button" class="icon-btn" title="Show it in File Explorer" aria-label="Show it in File Explorer" onclick={show}><ExternalLink size={14} /></button>{/if}
          </dd>
        {/if}
        {#if f.detail && (cut || failure)}<dt>What it is</dt><dd>{f.detail}</dd>{/if}
        {#if evidence.length}<dt>{cleanup ? "Why it is here" : "More"}</dt><dd class="evidence">{#each evidence as line, index (index)}<p>{line}</p>{/each}</dd>{/if}
        {#if f.reviewReason}<dt>{f.actions.length ? "Careful" : "Why it stays"}</dt><dd>{f.reviewReason}</dd>{/if}
        {#if f.actions.includes("forceClean")}
          <dt>Cleaning it</dt>
          <dd><Select value={(health.overrides[f.id] ?? f.cleanupAction) as HealthAction} options={entryOptions} {disabled} size="sm" ariaLabel="What cleaning does" onchange={(value) => (health.overrides = { ...health.overrides, [f.id]: value })} /></dd>
        {:else if f.cleanupAction}<dt>Cleaning it</dt><dd>{cleaning}</dd>{/if}
      </dl>
    </div>
  {/if}
</li>

<style>
  li { position: relative; content-visibility: auto; contain-intrinsic-size: auto 52px; }

  /* A line between two of them, from where the words begin. */
  :global(li) + li::before { content: ""; position: absolute; inset: 0 0 auto 14px; height: 1px; background: var(--line); }

  .line { display: flex; align-items: center; gap: 12px; padding: 0 8px 0 14px; transition: background var(--dur-fast); }

  .line:hover { background: var(--hover); }

  .main { display: flex; flex: 1; align-items: center; gap: 12px; min-width: 0; min-height: 52px; padding: 7px 0; text-align: left; }

  .main:focus-visible { outline-offset: -3px; }

  .tile { display: grid; flex: none; place-items: center; width: 34px; height: 34px; overflow: hidden; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .tile img { width: 100%; height: 100%; object-fit: cover; }

  .text { display: grid; flex: 1; min-width: 0; }

  .title { display: flex; align-items: center; gap: 8px; min-width: 0; }

  strong { overflow: hidden; font-size: var(--fs-md); line-height: 1.4; text-overflow: ellipsis; white-space: nowrap; }

  small { overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; text-overflow: ellipsis; white-space: nowrap; }

  .failure { color: var(--danger); white-space: normal; }

  /* Only where the line would be empty in the middle. */
  .path { display: none; }

  @container results (min-width: 1360px) {
    .path { display: block; flex: 0 1 42%; min-width: 0; margin: 0; overflow: hidden; color: var(--text-3); text-overflow: ellipsis; white-space: nowrap; }
  }

  .size { flex: none; min-width: 64px; font-size: var(--fs-md); font-weight: 600; font-variant-numeric: tabular-nums; text-align: right; }

  .chevron { flex: none; color: var(--text-3); }

  .none { visibility: hidden; }

  .chevron :global(svg) { transition: rotate var(--dur-med) var(--ease-out); }

  .open .chevron :global(svg) { rotate: 180deg; }

  .line:hover .chevron { color: var(--text-1); }

  .more { padding: 0 14px 14px 60px; }

  .more.cleanup { padding-left: 90px; }

  dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 7px 18px; margin: 0; padding: 12px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); font-size: var(--fs-sm); line-height: 1.5; }

  dt { color: var(--text-3); }

  dd { min-width: 0; margin: 0; color: var(--text-2); overflow-wrap: anywhere; }

  .where { display: flex; align-items: center; gap: 2px; min-height: 0; margin-block: -4px; }

  .where .icon-btn { width: 26px; height: 26px; }

  code { margin-right: 6px; font-family: var(--font-mono); font-size: var(--fs-xs); }

  .evidence { display: grid; gap: 3px; max-height: 13rem; overflow-y: auto; }

  @media (max-width: 760px) {
    .more, .more.cleanup { padding-left: 14px; }
    dl { grid-template-columns: minmax(0, 1fr); gap: 2px; }
    dd { margin-bottom: 7px; }
  }
</style>
