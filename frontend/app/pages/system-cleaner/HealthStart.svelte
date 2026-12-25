<script lang="ts">
  /* Before the first scan: what Software Health looks for. The same lines say how far each one is while it looks. */
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Bell from "@lucide/svelte/icons/bell";
  import Check from "@lucide/svelte/icons/check";
  import FileText from "@lucide/svelte/icons/file-text";
  import FolderX from "@lucide/svelte/icons/folder-x";
  import ListX from "@lucide/svelte/icons/list-x";
  import PackageOpen from "@lucide/svelte/icons/package-open";
  import Power from "@lucide/svelte/icons/power";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import { health, type HealthModule } from "./health.svelte";
  import { MODULES } from "./health-model";

  let { disabled, onscan }: { disabled: boolean; onscan: (module: HealthModule) => void } = $props();

  const parts = [{ id: "cleanup", title: "What can be cleaned" }, { id: "controls", title: "What apps may do" }] as const;
  const icons: Record<HealthModule, typeof FolderX> = {
    leftovers: FolderX, broken: ListX, redundant: FileText, installers: PackageOpen, hibernation: Power, permissions: AppWindow, notifications: Bell, suspicious: ShieldAlert,
  };
</script>

<div class="start">
  {#each parts as part (part.id)}
    <section class="surface" aria-label={part.title}>
      <h3>{part.title}</h3>
      {#each MODULES.filter((m) => m.part === part.id) as m (m.id)}
        {@const Icon = icons[m.id]}
        {@const at = health.scanning ? health.progress[m.id] : undefined}
        <button type="button" {disabled} title={at === undefined ? "Look only for these" : undefined} onclick={() => onscan(m.id)}>
          <span class="tile" aria-hidden="true"><Icon size={16} strokeWidth={1.8} /></span>
          <span class="text"><strong>{m.title}</strong><small>{m.hint}</small></span>
          {#if at === 1}<span class="found"><Check size={15} /> {health.reports[m.id]?.findings.length || "None"}</span>
          {:else if at !== undefined}<span class="bar"><i style:scale="{Math.max(0.04, at)} 1"></i></span>{/if}
        </button>
      {/each}
    </section>
  {/each}
</div>

<style>
  .start { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr)); align-content: start; gap: 12px; min-height: 0; overflow-y: auto; }

  section { padding: 12px 8px 8px; }

  h3 { padding: 0 10px 6px; font-size: var(--fs-lg); font-weight: 700; }

  button { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 54px; padding: 8px 10px; border-radius: var(--radius-sm); text-align: left; transition: background var(--dur-fast); }

  button:hover:not(:disabled) { background: var(--hover); }

  .tile { display: grid; flex: none; place-items: center; width: 34px; height: 34px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1; min-width: 0; }

  strong { font-size: var(--fs-md); line-height: 1.4; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .found { display: flex; flex: none; align-items: center; gap: 6px; color: var(--ok); font-size: var(--fs-sm); font-weight: 600; font-variant-numeric: tabular-nums; }

  .bar { flex: none; width: 74px; height: 5px; overflow: hidden; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); }

  .bar i { display: block; height: 100%; border-radius: inherit; background: var(--accent-grad); transform-origin: left; transition: scale 200ms linear; }
</style>
