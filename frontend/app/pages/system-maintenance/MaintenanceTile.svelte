<script lang="ts">
  import Bluetooth from "@lucide/svelte/icons/bluetooth";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Globe from "@lucide/svelte/icons/globe";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Network from "@lucide/svelte/icons/network";
  import Router from "@lucide/svelte/icons/router";
  import Stethoscope from "@lucide/svelte/icons/stethoscope";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import WandSparkles from "@lucide/svelte/icons/wand-sparkles";
  import Popover from "../../../lib/components/Popover.svelte";
  import AdminShield from "./AdminShield.svelte";
  import type { MaintenanceAction, MaintenanceCard } from "./api";
  import { maintenanceState as s, type MaintenanceStatusKind } from "./state.svelte";
  import Tile from "./Tile.svelte";

  let { card, row = false }: { card: MaintenanceCard; row?: boolean } = $props();

  const icons: Record<string, typeof Globe> = {
    dns: Globe, ip: Router, bluetooth: Bluetooth, network: Network, repair: Stethoscope, disk: HardDrive, audio: Volume2, tweaks: WandSparkles,
  };
  const tones: Record<MaintenanceStatusKind, "idle" | "working" | "ok" | "warn" | "error"> = {
    ready: "idle", running: "working", completed: "ok", restartRequired: "warn", stopped: "idle", needsAdmin: "warn", error: "error",
  };
  const Icon = $derived(icons[card.icon] ?? Stethoscope);
  const status = $derived(s.statusOf(card));
  const ready = $derived(status.state === "ready");
  /** The title already names the only action, so its status needs no name and fits a small tile. */
  const outcome = $derived.by(() => {
    if (card.actions.length > 1) return status.label;
    switch (status.state) {
      case "running": return s.stopping ? "Stopping…" : s.phase === "waiting" ? "Waiting for approval…" : "Running…";
      case "completed": return "Completed";
      case "error": return "Failed";
      default: return status.label;
    }
  });
  /** One button per action, and one for each menu of them. */
  const buttons = $derived.by(() => {
    const list: { label: string; menu: boolean; actions: MaintenanceAction[] }[] = [];
    for (const action of card.actions) {
      const group = action.menu && list.find((button) => button.menu && button.label === action.menu);
      if (group) group.actions.push(action);
      else list.push({ label: action.menu ?? action.label, menu: action.menu !== null, actions: [action] });
    }
    return list;
  });
  const tip = $derived(card.admin ? "Asks for administrator approval" : "Asks for administrator approval only if Windows refuses without it");
</script>

<Tile
  title={card.title}
  summary={ready ? card.summary : outcome}
  description={card.description}
  tone={ready && card.caution ? "warn" : tones[status.state]}
  {row}
>
  {#snippet icon()}<Icon size={18} strokeWidth={1.7} />{/snippet}
  {#snippet actions()}
    {#each buttons as button (button.label)}
      {@const working = button.actions.some((action) => s.isRunning(action.id))}
      {#if button.menu}
        <Popover align="end">
          {#snippet trigger({ toggle, open })}
            <button class="btn" title={tip} disabled={s.locked} aria-haspopup="menu" aria-expanded={open} onclick={toggle}>
              {#if working}<LoaderCircle size={13} class="spin" />{:else if card.admin}<AdminShield />{/if}
              {button.label}
              <ChevronDown size={13} />
            </button>
          {/snippet}
          {#snippet children({ close })}
            <div class="menu" role="menu">
              {#each button.actions as action (action.id)}
                <button class="menu-item" role="menuitem" onclick={() => (close(), s.run(card, action))}>{action.label}</button>
              {/each}
            </div>
          {/snippet}
        </Popover>
      {:else}
        <button class="btn" title={tip} disabled={s.locked} onclick={() => s.run(card, button.actions[0])}>
          {#if working}<LoaderCircle size={13} class="spin" />{:else if card.admin}<AdminShield />{/if}
          {button.label}
        </button>
      {/if}
    {/each}
  {/snippet}
</Tile>
