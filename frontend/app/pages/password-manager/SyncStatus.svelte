<script lang="ts">
  import Cloud from "@lucide/svelte/icons/cloud";
  import CloudAlert from "@lucide/svelte/icons/cloud-alert";
  import CloudOff from "@lucide/svelte/icons/cloud-off";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { nav } from "../../../lib/nav.svelte";
  import { DEVICE, MOBILE } from "../../../lib/platform";
  import { shell } from "../../../mobile/shell.svelte";
  import { passwords as p } from "./state.svelte";
  import { ago } from "../../../lib/format";

  /** On a phone's narrow row only what needs the user is in words. */
  const wordless = MOBILE;
</script>

{#if p.sync.kind === "signedOut"}
  <button
    class="sync off"
    title={MOBILE ? "Sign in to keep your passwords the same here and on your PC." : "Sign in on the Settings page to keep your passwords on all your PCs."}
    onclick={() => (MOBILE ? (shell.settingsOpen = true) : nav.go("settings"))}
  >
    <CloudOff size={14} /> {MOBILE ? "Sign in to sync" : `Only on this ${DEVICE}`}
  </button>
{:else if p.sync.kind === "syncing"}
  <span class="sync"><LoaderCircle size={14} class="spin" /> <span class:sr-only={wordless}>Syncing…</span></span>
{:else if p.sync.kind === "error"}
  <button class="sync bad" title={p.sync.message} onclick={() => p.syncNow()}><CloudAlert size={14} /> Sync failed. Try again</button>
{:else if p.sync.kind === "synced"}
  <button class="sync ok" title="Synced with your account. Click to sync now." onclick={() => p.syncNow()}>
    <Cloud size={14} /> <span class:sr-only={wordless}>Synced {ago(p.sync.at)}{p.sync.pending ? ` · ${p.sync.pending} waiting` : ""}</span>
  </button>
{/if}

<style>
  .sync {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    color: var(--text-3);
    font-size: var(--fs-sm);
    white-space: nowrap;
  }


  button.sync:hover {
    background: var(--hover);
    color: var(--text-1);
  }

  .ok {
    color: var(--ok);
  }

  .bad {
    color: var(--danger);
  }
</style>
