<script lang="ts">
  /* In the title bar, for the owner: the Touch Dashboard in one press, from any page. */
  import { isTauri } from "@tauri-apps/api/core";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import { toast } from "../../lib/toast.svelte";
  import { account } from "../account/account.svelte";
  import { dashboardState } from "./dashboard.svelte";

  const owner = $derived(account.accessKnown && account.owner);

  $effect(() => {
    if (isTauri() && owner) return dashboardState.watch();
  });

  async function open() {
    await dashboardState.open();
    if (dashboardState.error) toast.error({ title: "The Touch Dashboard did not open", detail: dashboardState.error });
  }
</script>

{#if owner && dashboardState.wanted}
  <button class="dashboard" class:on={dashboardState.status?.open} disabled={!!dashboardState.busy} aria-label="Touch Dashboard" title={dashboardState.status?.open ? "Bring the Touch Dashboard to the front" : "Open the Touch Dashboard"} onclick={open}>
    <MonitorSmartphone size={16} strokeWidth={2} />
  </button>
{/if}

<style>
  .dashboard { display: grid; flex: none; place-items: center; width: 34px; height: 28px; margin-right: 6px; border-radius: var(--radius-sm); color: var(--text-3); transition: background var(--dur-fast), color var(--dur-fast); }

  .dashboard:hover:not(:disabled) { background: var(--hover); color: var(--text-1); }

  .on { color: var(--ok); }
</style>
