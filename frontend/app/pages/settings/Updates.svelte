<script lang="ts">
  /* Which version this is, whether there is a newer one, and what to do about it. The state is the updater's own (lib/updater.svelte.ts), so leaving the page changes nothing. */
  import CircleArrowUp from "@lucide/svelte/icons/circle-arrow-up";
  import CloudDownload from "@lucide/svelte/icons/cloud-download";
  import UpdateProgress from "../../../lib/components/UpdateProgress.svelte";
  import { formatBytes } from "../../../lib/format";
  import { detail, fraction, headline, isWorking } from "../../../lib/update-text";
  import { updater } from "../../../lib/updater.svelte";
  import { whatsNew } from "../../../lib/whats-new.svelte";
  import SettingRow from "./SettingRow.svelte";

  const update = $derived(updater.state);
  const moving = $derived(update.step === "downloading" || isWorking(update.step));
  const waits = $derived(update.step === "ready" || update.step === "installed");
</script>

<div class="surface rows" aria-live="polite">
  <SettingRow icon={CircleArrowUp} title={headline(update)} detail={update.problem?.text ?? (moving ? undefined : detail(update))} problem={!!update.problem} busy={update.checking || isWorking(update.step)} below={moving ? progress : undefined}>
    {#if update.release && !moving}<button class="btn small" onclick={() => whatsNew.showUpcoming()}>What changes</button>{/if}
    {#if update.step === "downloading"}
      <button class="btn small" onclick={updater.cancel}>Cancel</button>
    {:else if moving}
      <!-- Nothing to press: it goes on by itself. -->
    {:else if update.waitingFor.length}
      <button class="btn small" onclick={updater.later}>At next start</button>
    {:else if waits}
      <button class="btn small primary" onclick={updater.install}>{update.problem ? "Try again" : "Restart now"}</button>
    {:else if update.step === "available"}
      <button class="btn small primary" onclick={updater.retry}>{update.problem ? "Try again" : `Download (${formatBytes(update.release?.size ?? 0)})`}</button>
    {:else}
      <button class="btn small" disabled={update.checking} onclick={updater.look}>{update.problem ? "Try again" : "Check now"}</button>
    {/if}
  </SettingRow>
  <SettingRow icon={CloudDownload} title="Download updates by itself" detail="Not on a metered connection. You choose when to restart." checked={update.automatic} onchange={(on) => void updater.setAutomatic(on)} />
</div>

{#snippet progress()}
  <UpdateProgress value={update.step === "downloading" ? fraction(updater.progress) : null} label={headline(update)} note={detail(update, updater.progress)} />
{/snippet}

<style>
  .rows { padding: 4px; }
</style>
