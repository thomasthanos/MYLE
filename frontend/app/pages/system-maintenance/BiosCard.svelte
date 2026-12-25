<script lang="ts">
  import Cpu from "@lucide/svelte/icons/cpu";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import AdminShield from "./AdminShield.svelte";
  import { biosState as bios } from "./bios.svelte";
  import Tile from "./Tile.svelte";

  const blocked = $derived(bios.error ?? bios.snapshot?.blockedReason ?? null);
</script>

<Tile
  row
  title="BIOS / UEFI"
  summary={bios.busy ? "Processing…"
    : blocked ? "Not available on this PC"
    : !bios.snapshot ? "Checking this PC…"
    : bios.externallyLocked ? "Another app task is running"
    : "Restart straight into it"}
  description={blocked ?? "Restarts this PC straight into its firmware settings, without a key to press as it starts."}
  tone={bios.busy ? "working" : blocked || bios.externallyLocked ? "warn" : "idle"}
>
  {#snippet icon()}<Cpu size={18} strokeWidth={1.7} />{/snippet}
  {#snippet actions()}
    <button class="btn" title="Asks for administrator approval" disabled={bios.locked || !bios.snapshot?.available} onclick={() => bios.openDialog()}>
      {#if bios.busy}<LoaderCircle size={13} class="spin" />{:else}<AdminShield />{/if}
      Restart
    </button>
  {/snippet}
</Tile>
