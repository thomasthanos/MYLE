<script lang="ts">
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { creativeState } from "./state.svelte";

  const app = $derived(creativeState.pendingInstall);
</script>

{#if app}
  <Dialog title="Turn off your antivirus first" icon={ShieldAlert} width={460} onclose={() => creativeState.cancelPendingInstall()}>
    <p>Windows Security, or another antivirus, often takes parts of {app.name}'s setup away while it installs. That is a false alarm, and it leaves the program half-installed.</p>
    <p>Turn real-time protection off, or leave this folder out of it, before you go on. Turn it on again when the setup is done.</p>
    {#snippet actions()}
      <button type="button" class="btn" data-autofocus onclick={() => creativeState.cancelPendingInstall()}>Cancel</button>
      <button type="button" class="btn primary" onclick={() => creativeState.confirmPendingInstall()}>It is off, go on</button>
    {/snippet}
  </Dialog>
{/if}
