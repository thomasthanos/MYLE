<script lang="ts">
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import LogOut from "@lucide/svelte/icons/log-out";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { account } from "../../account/account.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import { workingPicture } from "../../../lib/profile-picture";
  import BrandIcon from "./BrandIcon.svelte";
  import { ago } from "../../../lib/format";

  const providerNames = { discord: "Discord", google: "Google" } as const;

  /** The pictures that would not load: the next one is tried, or a new one. */
  let failed = $state<string[]>([]);

  const profile = $derived(account.profile);
  const provider = $derived(profile?.provider === "discord" || profile?.provider === "google" ? profile.provider : null);
  const avatar = $derived(workingPicture(profile, failed));

  async function refreshPicture() {
    if (provider && await account.signIn(provider, true)) failed = [];
  }
  const displayName = $derived(profile?.name ?? profile?.email?.split("@")[0] ?? "Signed in");
  const initials = $derived(displayName.split(/\s+/).map((part) => part[0]).join("").slice(0, 2).toUpperCase());

  const syncText = $derived.by(() => {
    if (account.syncing) return "Syncing…";
    if (account.error) return account.error;
    if (!account.lastSyncedAt) return "Not synced yet";
    return `Synced ${ago(account.lastSyncedAt)}`;
  });
</script>

{#snippet browserWait(signingIn: "discord" | "google")}
  <Banner title="Continue in your browser">
    Finish signing in with {providerNames[signingIn]} in the tab that just opened.
    {#snippet actions()}<button class="btn small" type="button" onclick={() => account.cancelSignIn()}>Cancel</button>{/snippet}
  </Banner>
{/snippet}

<section class="surface card" aria-labelledby="account-title">
  {#if profile}
    <div class="line">
      <span class="avatar">
        {#if avatar}
          <img src={avatar} alt="" referrerpolicy="no-referrer" onerror={() => (failed = [...failed, avatar])} />
        {:else}
          <span class="initials" aria-hidden="true">{initials}</span>
        {/if}
        {#if provider}<span class="provider-dot {provider}" title="Signed in with {providerNames[provider]}"><BrandIcon brand={provider} size={11} /></span>{/if}
      </span>
      <div class="who">
        <strong id="account-title" class="selectable">{displayName}</strong>
        <span class="selectable">{profile.email ?? (provider ? `Signed in with ${providerNames[provider]}` : "")}</span>
      </div>
      <button class="btn small" disabled={account.syncing} onclick={() => account.signOut()}><LogOut size={13} /> Sign out</button>
    </div>

    {#if provider && !avatar}
      {#if account.signingIn}
        {@render browserWait(account.signingIn)}
      {:else}
        <div><button class="btn small" type="button" onclick={refreshPicture}><RefreshCw size={13} /> Read my picture again</button></div>
      {/if}
    {/if}

    <div class="line sync" class:error={!!account.error && !account.syncing}>
      {#if account.syncing}<LoaderCircle size={14} class="spin" />{:else if account.error}<TriangleAlert size={14} />{:else}<span class="light" aria-hidden="true"></span>{/if}
      <span class="words" title={syncText}>{syncText}</span>
      <button class="btn small" disabled={account.syncing} onclick={() => account.sync(true)}><RefreshCw size={13} class={account.syncing ? "spin" : ""} /> Sync now</button>
    </div>
  {:else}
    <div class="line">
      <span class="tile" aria-hidden="true"><CloudUpload size={19} /></span>
      <div class="who">
        <strong id="account-title">The same MYLE on every PC</strong>
        <span>Sign in to keep your preferences, app picks and Game Saves setup in your account.</span>
      </div>
    </div>

    {#if account.signingIn}
      {@render browserWait(account.signingIn)}
    {:else}
      <div class="providers">
        <button class="btn discord" onclick={() => account.signIn("discord")}><BrandIcon brand="discord" size={18} /> Continue with Discord</button>
        <button class="btn" onclick={() => account.signIn("google")}><BrandIcon brand="google" size={16} /> Continue with Google</button>
      </div>
    {/if}

    <p>
      <LockKeyhole size={13} />
      You sign in on Discord's or Google's own page, so MYLE never sees your password. The sign-in is kept encrypted for your Windows account on this PC.
    </p>
  {/if}
</section>

<style>
  .card { display: grid; gap: 14px; padding: 16px; }

  .line { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 13px; min-width: 0; }

  .tile { display: grid; flex: none; place-items: center; width: 44px; height: 44px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .avatar { position: relative; flex: none; width: 46px; height: 46px; }

  .avatar img,
  .initials { width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }

  .initials { display: grid; place-items: center; background: var(--accent-grad); color: var(--on-ink); font-size: var(--fs-lg); font-weight: 700; }

  .provider-dot { position: absolute; right: -3px; bottom: -3px; display: grid; place-items: center; width: 20px; height: 20px; border: 2px solid var(--solid-fill-bottom); border-radius: 50%; background: #fff; }

  .provider-dot.discord { background: #5865f2; color: #fff; }

  .who { display: grid; flex: 1 1 160px; min-width: 0; }

  .who strong { font-size: var(--fs-lg); }

  .who span { color: var(--text-3); font-size: var(--fs-md); }

  .who .selectable,
  .words { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .sync { flex-wrap: nowrap; gap: 10px; padding: 8px 8px 8px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-md); }

  .sync > :global(svg) { flex: none; }

  .sync.error { color: var(--danger); }

  .words { flex: 1; min-width: 0; }

  .light { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--ok); }

  .providers { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 8px; }

  .btn.discord { background: #5865f2; color: #fff; }

  .btn.discord:hover { background: #4c58dc; }

  p { display: flex; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; }

  p :global(svg) { flex: none; margin-top: 2px; }
</style>
