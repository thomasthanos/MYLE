<script lang="ts">
  /* What Windows tells administrators only, temperatures and fans: approved once, turned off, or removed (backend/src/touch_dashboard/sensors.rs). */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import FanIcon from "@lucide/svelte/icons/fan";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Thermometer from "@lucide/svelte/icons/thermometer";
  import Banner from "../../../lib/components/Banner.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { CHANGED } from "../../shell/dashboard.svelte";
  import SettingRow from "../settings/SettingRow.svelte";
  import Fans from "./Fans.svelte";
  import { temperatures, type Temperatures } from "./model";

  type Work = "approve" | "remove" | "use";
  let found = $state.raw<Temperatures>();
  let busy = $state<Work>();
  let error = $state("");
  let naming = $state(false);
  const now = $derived(found && temperatures(found));
  const asking = $derived(busy === "approve" || busy === "remove");

  async function refresh() {
    try {
      found = await invoke<Temperatures>("touch_dashboard_sensors");
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  async function attempt(work: Work, given?: { on: boolean }) {
    if (busy) return;
    busy = work;
    error = "";
    try {
      await invoke(`touch_dashboard_sensors_${work}`, given);
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      await refresh();
      busy = undefined;
    }
  }
  async function remove() {
    if (await confirm({ title: "Remove MYLE Sensors?", message: "The temperatures of processor, board and memory go with it, and the speeds of your fans. Windows asks for your approval.", confirmLabel: "Remove", danger: true })) await attempt("remove");
  }

  onMount(() => {
    const again = () => void refresh();
    const stop = listen(CHANGED, again);
    window.addEventListener("focus", again);
    again();
    return () => {
      window.removeEventListener("focus", again);
      void stop.then((off) => off());
    };
  });
</script>

{#if now}
  <section class="glass" aria-label="Temperatures">
    {#if error}<div class="problem"><Banner tone="bad" title="That did not work" ondismiss={() => { error = ""; }}>{error}</Banner></div>{/if}
    {#if now.button}
      <SettingRow icon={Thermometer} title="All temperatures" detail={now.detail} busy={busy === "approve"}>
        <button class="btn small primary" disabled={!!busy} onclick={() => attempt("approve")}>{now.button}</button>
      </SettingRow>
    {:else}
      <SettingRow icon={Thermometer} title="All temperatures" detail={now.detail} busy={busy === "use"} checked={now.on} disabled={!!busy} onchange={(on) => void attempt("use", { on })} />
    {/if}
    {#if now.on}
      <SettingRow icon={FanIcon} title="Your fans" detail="The dashboard shows how fast they turn, by the names you give them.">
        <button class="btn small" disabled={!!busy} onclick={() => { naming = true; }}>Name them…</button>
      </SettingRow>
    {/if}
    {#if now.installed}
      <SettingRow icon={ShieldCheck} title="MYLE Sensors is installed" detail="In Program Files, where only an administrator can change it. Updates of MYLE leave it as it is." busy={busy === "remove"}>
        <button class="btn small" disabled={!!busy} onclick={remove}>Remove…</button>
      </SettingRow>
    {/if}
    {#if asking}<p role="status">Windows is asking for your approval. The question may be waiting in the taskbar.</p>{/if}
  </section>
{/if}
{#if naming}<Fans onclose={() => { naming = false; }} />{/if}

<style>
  section { margin-top: 14px; padding: 10px 20px; }

  .problem { margin-block: 4px 8px; }

  p { padding: 4px 0 6px 34px; color: var(--text-2); font-size: var(--fs-sm); }
</style>
