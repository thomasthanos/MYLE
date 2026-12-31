<script lang="ts">
  /* Discord on the dashboard: connected here, where there is a keyboard. The secret goes to MYLE and never comes back. */
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Banner from "../../../lib/components/Banner.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { CHANGED } from "../../shell/dashboard.svelte";
  import SettingRow from "../settings/SettingRow.svelte";
  import ConnectDiscord from "./ConnectDiscord.svelte";
  import { discord, type Connection, type Remedy } from "./model";

  let connection = $state.raw<Connection>();
  let busy = $state(false);
  let typing = $state(false);
  let error = $state("");
  const now = $derived(connection && discord(connection));
  const old = $derived(connection?.old);

  async function refresh() {
    try {
      connection = await invoke<Connection>("touch_dashboard_discord");
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  async function attempt(command: string) {
    if (busy) return;
    busy = true;
    error = "";
    try {
      await invoke(command);
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      await refresh();
      busy = false;
    }
  }
  const LABELS: Record<Remedy, string> = { old: "Take it over", set: "Connect…", ask: "Ask me", forget: "Disconnect" };
  async function press(remedy: Remedy) {
    if (remedy === "set") typing = true;
    else if (remedy === "old") await attempt("touch_dashboard_discord_use_old");
    else if (remedy === "ask") await attempt("touch_dashboard_discord_ask");
    else if (await confirm({ title: "Disconnect Discord?", message: "MYLE forgets your application, its secret and your OK. The volumes you chose stay.", confirmLabel: "Disconnect", danger: true })) await attempt("touch_dashboard_discord_forget");
  }

  onMount(() => {
    const again = () => void refresh();
    const stop = listen(CHANGED, again);
    // The old Touch may have been closed meanwhile.
    window.addEventListener("focus", again);
    again();
    return () => {
      window.removeEventListener("focus", again);
      void stop.then((off) => off());
    };
  });
</script>

{#if now}
  <section class="glass" aria-label="Discord">
    {#if error}<div class="problem"><Banner tone="bad" title="That did not work" ondismiss={() => { error = ""; }}>{error}</Banner></div>{/if}
    <SettingRow icon={MessageCircle} title={now.title} detail={now.detail} {busy}>
      {#each now.remedies as remedy, index (remedy)}
        <button class="btn small" class:primary={!index && remedy !== "forget"} disabled={busy} onclick={() => press(remedy)}>{remedy === "set" && index ? "Another application…" : LABELS[remedy]}</button>
      {/each}
    </SettingRow>
    {#if old?.runs || old?.starts}
      <SettingRow icon={TriangleAlert} title={old.runs ? "The old Touch is running" : "The old Touch starts with Windows"}
        detail={`${old.runs ? "Close it: only" : "Only"} one program at a time may change volumes and mute in Discord, and both would answer the touch screen. Its files stay.`}>
        {#if old.starts}<button class="btn small" disabled={busy} onclick={() => attempt("touch_dashboard_old_off")}>Do not start it any more</button>{/if}
      </SettingRow>
    {/if}
  </section>
{/if}
{#if typing}<ConnectDiscord onclose={() => { typing = false; void refresh(); }} />{/if}

<style>
  section { margin-top: 14px; padding: 10px 20px; }

  .problem { margin-block: 4px 8px; }
</style>
