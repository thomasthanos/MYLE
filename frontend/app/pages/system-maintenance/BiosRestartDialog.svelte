<script lang="ts">
  import Cpu from "@lucide/svelte/icons/cpu";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { biosState as bios } from "./bios.svelte";
</script>

<Dialog title="Restart to the BIOS" icon={Cpu} width={500} busy={bios.busy} onclose={() => bios.dismissDialog()}>
  <p>Windows restarts, and the BIOS / UEFI settings open by themselves. Save your work and close what you have open first.</p>
  <Banner tone="warn">Windows asks for administrator approval and restarts as soon as you give it. No program is closed by force.</Banner>
  <p class="key"><KeyRound size={15} /> Have your BitLocker recovery key at hand before you change TPM, Secure Boot or the boot order. Windows may ask for it.</p>
  {#snippet actions()}
    <button type="button" class="btn" data-autofocus disabled={bios.busy} onclick={() => bios.dismissDialog()}>Cancel</button>
    <button type="button" class="btn danger" disabled={bios.busy} onclick={() => bios.restart()}>
      {#if bios.busy}<LoaderCircle size={15} class="spin" /> Restarting…{:else}<RotateCw size={15} /> Restart to the BIOS{/if}
    </button>
  {/snippet}
</Dialog>

<style>
  .key { display: flex; gap: 10px; }

  .key :global(svg) { flex: none; margin-top: 2px; }
</style>
