<script lang="ts" module>
  export interface Fact {
    label: string;
    value: string;
    /** A light before the value: fine, waiting, wrong, or not there. */
    tone?: "good" | "warn" | "bad" | "off";
    title?: string;
    /** A path. */
    mono?: boolean;
  }
</script>

<script lang="ts">
  /* How things stand, side by side: a few names, each with its value. */
  let { facts, label }: { facts: readonly Fact[]; label: string } = $props();
</script>

<dl class="facts surface" aria-label={label}>
  {#each facts as fact (fact.label)}
    <div class:mono={fact.mono} title={fact.title}>
      <dt>{fact.label}</dt>
      <dd>{#if fact.tone}<i class={fact.tone} aria-hidden="true"></i>{/if}<span>{fact.value}</span></dd>
    </div>
  {/each}
</dl>

<style>
  .facts { display: flex; flex-wrap: wrap; margin: 0 0 14px; overflow: hidden; }

  .facts > div { display: grid; flex: 1 1 130px; gap: 2px; min-width: 0; margin: 0 -1px -1px 0; padding: 11px 16px; border-right: 1px solid var(--line); border-bottom: 1px solid var(--line); }

  .facts > .mono { flex: 2.5 1 260px; }

  dt { color: var(--text-3); font-size: var(--fs-sm); }

  dd { display: flex; align-items: center; gap: 8px; min-width: 0; margin: 0; font-size: var(--fs-md); font-weight: 600; font-variant-numeric: tabular-nums; }

  dd span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .mono dd { font-family: var(--font-mono); font-size: var(--fs-sm); font-weight: 400; }

  i { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--idle); }

  .good { background: var(--ok); }
  .warn { background: var(--warn); }
  .bad { background: var(--danger); }
  .off { background: none; box-shadow: inset 0 0 0 1.5px var(--idle); }
</style>
