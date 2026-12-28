<script lang="ts">
  import { onMount } from "svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { DEVICE, MOBILE } from "../../../lib/platform";
  import ConfirmEntry from "./ConfirmEntry.svelte";
  import LockNotice from "./LockNotice.svelte";
  import SetupVault from "./SetupVault.svelte";
  import { passwords as p } from "./state.svelte";
  import UnlockVault from "./UnlockVault.svelte";
  import VaultView from "./VaultView.svelte";
  import VerifyPasskey from "./VerifyPasskey.svelte";

  onMount(() => {
    p.error = null;
    p.pageOpened();
    void p.load();
  });
</script>

<!-- Only the user's own hand on this page keeps the vault open. -->
<svelte:window onpointerdown={p.used} onkeydown={p.used} onwheel={p.used} />

{#if !MOBILE}
  <PageHeader title="Password Manager" subtitle="Your logins, cards and notes, encrypted on this {DEVICE} before they are saved or synced." />
{/if}

{#if p.status === null && p.error}
  <Banner tone="bad" title="The vault could not be opened">
    {p.error}
    {#snippet actions()}<button class="btn small" onclick={() => { p.error = null; void p.load(); }}>Try again</button>{/snippet}
  </Banner>
{:else if p.status === null || (p.status === "new" && (!p.checkedAccount || p.sync.kind === "syncing"))}
  <Skeleton shape="panes" label={p.status === "new" ? "Checking your account for a vault" : "Opening the vault"} />
{:else if p.status === "new"}
  {#if p.mishap?.kind === "lost"}
    <Banner tone="bad" title="The vault on this {DEVICE} was damaged and could not be put back">
      MYLE keeps the damaged file beside the new one.
      {MOBILE ? "Sign in, and your vault comes back from your account." : "Sign in on the Settings page to get your vault back from your account, or make a new one here and import a backup into it."}
    </Banner>
  {/if}
  {#if p.removed}
    <Banner tone="warn" title="This {DEVICE} was removed from your vault" ondismiss={() => (p.removed = false)}>
      It was taken off the list on another device, so MYLE deleted the copy here and signed out. Sign in again to have your vault here.
    </Banner>
  {/if}
  <SetupVault />
{:else if p.status === "locked"}
  <UnlockVault />
{:else}
  <VaultView />
{/if}
<LockNotice />
{#if p.confirming}{#key p.confirming}<ConfirmEntry request={p.confirming} />{/key}{/if}

<!-- Passkeys sign in through the browser extension, on Windows only. -->
{#if !MOBILE}<VerifyPasskey />{/if}

