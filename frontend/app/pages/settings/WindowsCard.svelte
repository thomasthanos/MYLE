<script lang="ts">
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Minimize2 from "@lucide/svelte/icons/minimize-2";
  import PanelBottomClose from "@lucide/svelte/icons/panel-bottom-close";
  import Power from "@lucide/svelte/icons/power";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import Panel from "./Panel.svelte";
  import SettingRow from "./SettingRow.svelte";
  import { CARDS, search, WORDS } from "./search.svelte";
  import { settingsState as s } from "./state.svelte";

  const starting = $derived(s.busy === "startup");
</script>

<Panel icon={AppWindow} title="Starting and closing" detail="With Windows, and beside the clock." area="windows" away={search.away(CARDS.windows)}>
  <div>
    <SettingRow icon={Power} title="Start with Windows" detail={s.startup.canChange ? "Opens when you sign in." : "Only in the installed MYLE."} away={search.away(WORDS.startup)}
      checked={s.startup.enabled} disabled={!s.startup.canChange || starting} onchange={(on) => void s.setStartup("enabled", on)} />
    <SettingRow icon={Minimize2} title="Start minimized" detail={s.startup.enabled ? "Waits beside the clock." : "When it starts with Windows."} away={search.away(WORDS.minimized)}
      checked={s.startup.enabled && s.startup.minimized} disabled={!s.startup.canChange || !s.startup.enabled || starting} onchange={(on) => void s.setStartup("minimized", on)} />
    <SettingRow icon={PanelBottomClose} title="Stay beside the clock when closed" detail={s.keepInTray ? "Ctrl+Shift+L still fills in your logins." : "Closing the window closes MYLE."} away={search.away(WORDS.tray)}
      checked={s.keepInTray} onchange={(on) => void s.setKeepInTray(on)} />
    {#if s.publisher && !s.publisher.machine}
      <SettingRow icon={ShieldCheck} title="Let Windows know {s.publisher.name}" detail="Shown in Windows prompts." busy={s.busy === "publisher"} away={search.away(WORDS.publisher)}>
        <button class="btn small" title={"For every account on this PC\nIt stays if you uninstall MYLE."} disabled={!!s.busy} onclick={() => void s.trustPublisher()}>{s.busy === "publisher" ? "Waiting…" : "Approve"}</button>
      </SettingRow>
    {/if}
    {#if s.oldService}
      <SettingRow icon={ShieldCheck} title="Old cleanup service" detail="MYLE does not use it any more." busy={s.busy === "service"} away={search.away(WORDS.service)}>
        <button class="btn small" title="Windows asks for your approval" disabled={!!s.busy} onclick={() => void s.removeOldService()}>{s.busy === "service" ? "Removing…" : "Remove"}</button>
      </SettingRow>
    {/if}
  </div>
</Panel>
