<script lang="ts">
  /* The fans on the board, as they turn now, each with the name the user knows it by (backend/src/touch_dashboard/fans.rs). A name counts as soon as it is typed. */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import FanIcon from "@lucide/svelte/icons/fan";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { plug } from "../../../touch-dashboard/readings";
  import { rounds, type Fan } from "./model";

  let { onclose }: { onclose: () => void } = $props();

  const EVERY = 1000;
  let fans = $state.raw<Fan[]>();
  let error = $state("");

  async function look() {
    try {
      fans = await invoke<Fan[]>("touch_dashboard_fans");
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  async function name(plug: number, name: string) {
    error = "";
    try {
      await invoke("touch_dashboard_name_fan", { plug, name });
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  onMount(() => {
    void look();
    const timer = setInterval(() => void look(), EVERY);
    return () => clearInterval(timer);
  });
</script>

<Dialog title="Your fans" icon={FanIcon} width={520} onsubmit={onclose} {onclose}>
  <p>Give each the name you know it by. What stands under it is printed on the board, beside its plug.</p>
  {#if fans?.length}
    <ul>
      {#each fans as fan (fan.plug)}
        {@const { print, name: usual } = plug(fan.plug)}
        <li>
          <label><input class="input" value={fan.name ?? ""} placeholder={usual} maxlength="24" autocomplete="off" spellcheck="false" aria-label={`The name of the fan at ${print}`} onchange={(event) => void name(fan.plug, event.currentTarget.value)} /><small>{print}</small></label>
          <b>{rounds(fan)}</b>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="none" role="status">{fans ? "No fan turns yet. This takes a moment." : ""}</p>
  {/if}
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}<button type="submit" class="btn primary">Done</button>{/snippet}
</Dialog>

<style>
  p { color: var(--text-2); font-size: var(--fs-sm); line-height: 1.5; }

  ul { display: grid; gap: 10px; margin: 4px 0; padding: 0; list-style: none; }

  li { display: grid; grid-template-columns: minmax(0, 1fr) 90px; align-items: start; gap: 14px; }

  label { display: grid; gap: 3px; }

  small { padding-left: 2px; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); }

  b { padding-top: 7px; font-variant-numeric: tabular-nums; text-align: end; white-space: nowrap; }

  .none { min-height: 3em; }
</style>
