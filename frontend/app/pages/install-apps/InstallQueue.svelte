<script lang="ts">
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import ListOrdered from "@lucide/svelte/icons/list-ordered";
  import Popover from "../../../lib/components/Popover.svelte";
  import JobProgress from "./JobProgress.svelte";
  import { appsState } from "./state.svelte";

  const active = $derived(appsState.activeInstall);
  const waiting = $derived(appsState.waitingInstalls);
  const next = $derived(waiting[0]);
  const panelId = $props.id();
</script>

{#if active}
  {@const action = active.job.mode === "upgrade" ? "Updating" : "Installing"}
  <div class="queue">
    <Popover placement="top">
      {#snippet trigger({ toggle, open })}
        <button
          type="button"
          class="btn queue-trigger"
          aria-expanded={open}
          aria-controls={open ? panelId : undefined}
          onclick={toggle}
        >
          <span class="queue-icon" aria-hidden="true"><ListOrdered size={15} /></span>
          <span class="queue-summary">
            <span class="queue-name" title={active.entry.name} aria-live="polite">{action} <strong>{active.entry.name}</strong></span>
            {#if next}
              <span class="queue-next">
                <span class="queue-name" title={next.name}>Next: {next.name}</span>
                {#if waiting.length > 1}<span>+{waiting.length - 1}</span>{/if}
              </span>
            {/if}
          </span>
          <ChevronUp size={13} aria-hidden="true" />
        </button>
      {/snippet}
      {#snippet children()}
        <section id={panelId} class="queue-panel" aria-label="Install and update queue">
          <div class="queue-active">
            <h3>{action} {active.entry.name}</h3>
            <JobProgress job={active.job} />
          </div>
          {#if next}
            <h4 id="{panelId}-next" class="queue-heading">Up next <span>{waiting.length}</span></h4>
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users can focus and scroll the queue) -->
            <ol class="queue-list" aria-labelledby="{panelId}-next" tabindex="0">
              {#each waiting as app (app.id)}
                <li title={app.name}><span class="queue-name">{app.name}</span></li>
              {/each}
            </ol>
          {/if}
        </section>
      {/snippet}
    </Popover>
  </div>
{/if}

<style>
  .queue { min-width: 0; max-width: 15rem; }
  .queue :global(.popover) { max-width: 100%; }
  .queue-trigger {
    height: auto;
    min-height: 34px;
    min-width: 0;
    max-width: 100%;
    padding: 3px 7px 3px 4px;
    gap: 6px;
    border-color: var(--glass-border);
    background: var(--bar-fill);
    box-shadow: none;
    color: var(--text-2);
    text-align: left;
  }
  .queue-trigger:hover, .queue-trigger[aria-expanded="true"] { background: var(--hover); box-shadow: none; }
  .queue-trigger :global(svg) { flex: none; }
  .queue-icon {
    display: grid;
    place-items: center;
    flex: none;
    width: 25px;
    height: 25px;
    border-radius: var(--radius-xs);
    background: var(--tile-fill); box-shadow: var(--tile-shadow);
    color: rgb(var(--accent-soft-rgb));
  }
  .queue-summary { display: grid; gap: 1px; min-width: 0; font-size: var(--fs-sm); line-height: 1.25; }
  .queue-summary strong { color: var(--text-1); }
  .queue-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .queue-next { display: flex; gap: 4px; min-width: 0; color: var(--text-3); font-size: var(--fs-xs); }
  .queue-panel {
    width: min(20rem, calc(100vw - 24px));
    padding: 12px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-md);
    background: var(--float-bg);
    box-shadow: var(--elev-2);
  }
  .queue-active { display: grid; gap: 6px; overflow-wrap: anywhere; }
  .queue-active h3 { margin: 0; color: var(--text-1); font-size: var(--fs-md); }
  .queue-heading { margin: 12px 0 4px; padding-top: 9px; border-top: 1px solid var(--glass-border); font-size: var(--fs-sm); }
  .queue-heading span { margin-left: 4px; color: var(--text-3); }
  .queue-list {
    max-block-size: min(15rem, 36vh);
    overflow-y: auto;
    overscroll-behavior-y: contain;
    margin: 0;
    padding-inline: 21px 4px;
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .queue-list:focus-visible { outline-offset: -2px; }
  .queue-list li { padding-block: 2px; }
  .queue-list .queue-name { display: block; }
  .queue-list li::marker { color: var(--text-3); }
</style>
