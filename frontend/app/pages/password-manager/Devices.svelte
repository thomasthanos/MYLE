<script lang="ts">
  /* The devices that have this vault, and taking it off one of them. */
  import { onMount } from "svelte";
  import Laptop from "@lucide/svelte/icons/laptop";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { ago } from "../../../lib/format";
  import { DEVICE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type VaultDevice } from "./api";
  import SubScreen from "./SubScreen.svelte";

  let devices = $state<VaultDevice[] | null>(null);
  let signedOut = $state(false);
  let error = $state<string | null>(null);
  let loading = $state(true);

  async function load() {
    loading = true;
    error = null;
    try {
      const list = await api.devices();
      signedOut = list === null;
      devices = list;
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      loading = false;
    }
  }
  onMount(() => void load());

  async function remove(device: VaultDevice) {
    const sure = await confirm({
      title: `Remove the vault from “${device.name}”?`,
      message: "It deletes its copy and signs out the next time it is online. Until then, and if it never comes online again, it keeps the copy it has: locked, but openable with your master password. If it was stolen while the vault was open, change your important passwords as well.",
      confirmLabel: "Remove",
      danger: true,
    });
    if (!sure) return;
    try {
      await api.deviceRemove(device.id);
      toast.success(`“${device.name}” deletes its copy when it is next online.`);
      await load();
    } catch (failure) {
      toast.error(errorMessage(failure));
    }
  }
</script>

<SubScreen title="Devices" subtitle="Where your vault is. Their names are encrypted too: your account does not know them.">
  {#if error}
    <Banner tone="warn" title="The list could not be read">
      {error}
      {#snippet actions()}<button class="btn small" onclick={load}>Try again</button>{/snippet}
    </Banner>
  {:else if loading && !devices}
    <Skeleton shape="list" label="Reading the list of devices" />
  {:else if signedOut}
    <EmptyState icon={MonitorSmartphone} title="Only on this {DEVICE}">Your vault is not synced. Sign in to have it on your other devices, and to see them here.</EmptyState>
  {:else if devices}
    <ul class="glass">
      {#each devices as device (device.id)}
        {@const Icon = device.system === "Windows" ? Laptop : Smartphone}
        <li>
          <span class="tile" aria-hidden="true"><Icon size={18} strokeWidth={1.8} /></span>
          <span class="text">
            <strong>{device.name}{#if device.this}<span class="this">This one</span>{/if}</strong>
            <small>
              {#if device.removedAt}Removed {ago(device.removedAt)}. It has not been online since.
              {:else}{device.system} · MYLE {device.version} · {device.this ? "here now" : `last here ${ago(device.seen)}`}{/if}
            </small>
          </span>
          {#if !device.this && !device.removedAt}<button class="btn small" onclick={() => remove(device)}>Remove…</button>{/if}
        </li>
      {/each}
    </ul>
    <p class="hint">A device shows up once its MYLE is new enough to say it is there, and its vault was opened.</p>
  {/if}
</SubScreen>

<style>
  ul { display: grid; margin: 0; padding: 6px; list-style: none; }

  li { display: flex; align-items: center; gap: 14px; min-width: 0; padding: 10px 10px 10px 10px; border-radius: var(--radius-sm); }

  .tile { display: grid; place-items: center; flex: none; width: 40px; height: 40px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { display: flex; align-items: center; gap: 8px; font-size: var(--fs-lg); }

  .this { padding: 1px 8px; border-radius: 999px; background: color-mix(in srgb, var(--ok) 14%, transparent); color: var(--ok); font-size: var(--fs-xs); font-weight: 600; }

  small,
  .hint { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .hint { padding-left: 4px; }
</style>
