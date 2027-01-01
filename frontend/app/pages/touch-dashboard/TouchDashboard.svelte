<script lang="ts">
  /* Opens the dashboard on the touch screen (backend/src/touch_dashboard/), and holds the settings that are easier with a mouse. */
  import Hand from "@lucide/svelte/icons/hand";
  import Monitor from "@lucide/svelte/icons/monitor";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import Power from "@lucide/svelte/icons/power";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { dashboardState as dashboard } from "../../shell/dashboard.svelte";
  import SettingRow from "../settings/SettingRow.svelte";
  import Discord from "./Discord.svelte";
  import Profiles from "./Profiles.svelte";
  import Temperatures from "./Temperatures.svelte";
  import { AUTOMATIC, choices, standing } from "./model";

  const status = $derived(dashboard.status);
  const now = $derived(standing(status));
</script>

<PageHeader title="Touch Dashboard" subtitle="A second window for a small touch screen, to use while you play." />

{#if dashboard.error}
  <div class="problem"><Banner tone="bad" title="That did not work" ondismiss={() => { dashboard.error = ""; }}>{dashboard.error}</Banner></div>
{/if}

<section class="glass open">
  <span class="tile" aria-hidden="true"><MonitorSmartphone size={30} strokeWidth={1.6} /></span>
  <div class="words">
    <h2>{now.title}</h2>
    <p>{now.detail}</p>
  </div>
  <div class="actions">
    {#if status?.open}<button class="btn" disabled={!!dashboard.busy} onclick={() => dashboard.close()}>Close</button>{/if}
    <button class="btn primary" disabled={!!dashboard.busy} onclick={() => dashboard.open()}>
      {!status?.open ? "Open dashboard" : status.away ? "Bring it back" : "Bring to front"}
    </button>
  </div>
</section>

{#if status}
  <section class="glass settings" aria-label="Settings">
    <SettingRow icon={Power} title="Open with Windows" detail={status.canOpenWithWindows ? "MYLE starts with Windows and stays out of the way. Only the dashboard opens." : "Only in the installed MYLE."} busy={dashboard.busy === "startup"}
      checked={status.openWithWindows} disabled={!!dashboard.busy || !(status.canOpenWithWindows || status.openWithWindows)} onchange={(on) => void dashboard.setOpenWithWindows(on)} />
    <SettingRow icon={Monitor} title="Screen" detail="Where the dashboard goes." busy={dashboard.busy === "screen"}>
      <Select value={status.chosen ?? AUTOMATIC} options={choices(status)} ariaLabel="The dashboard's screen" align="end" minWidth="290px" disabled={!!dashboard.busy}
        onchange={(value) => void dashboard.setScreen(value === AUTOMATIC ? null : value)} />
    </SettingRow>
    <SettingRow icon={Hand} title="Touches land on another screen?" detail="Windows decides which screen a touch belongs to. In its setting, press Setup and follow the screen.">
      <button class="btn small" disabled={!!dashboard.busy} onclick={() => dashboard.openTouchSettings()}>Open the Windows setting</button>
    </SettingRow>
  </section>
  <Profiles page={status.page} />
  <Discord />
  <Temperatures />
{/if}

<style>
  .problem { margin-bottom: 12px; }

  .open { display: flex; flex-wrap: wrap; align-items: center; gap: 14px 18px; padding: 20px; }

  .settings { margin-top: 14px; padding: 10px 20px; }

  .tile { display: grid; flex: none; place-items: center; width: 58px; height: 58px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .words { flex: 1; min-width: 220px; }

  h2 { font-size: var(--fs-xl); }

  p { min-height: 1.45em; color: var(--text-2); font-size: var(--fs-md); line-height: 1.45; }

  .actions { display: flex; gap: 8px; }

  .actions .btn { height: 42px; padding: 0 20px; font-size: var(--fs-lg); }
</style>
