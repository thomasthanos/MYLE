<script lang="ts">
  /* Who is signed in, whether this PC and the account agree, and what goes where. */
  import AppWindow from "@lucide/svelte/icons/app-window";
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import LogOut from "@lucide/svelte/icons/log-out";
  import PackagePlus from "@lucide/svelte/icons/package-plus";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { account } from "../../account/account.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import { ago } from "../../../lib/format";
  import { workingPicture } from "../../../lib/profile-picture";
  import BrandIcon from "./BrandIcon.svelte";
  import Panel from "./Panel.svelte";
  import { CARDS, search } from "./search.svelte";

  const providerNames = { discord: "Discord", google: "Google" } as const;

  /** The pictures that would not load: the next one is tried, or a new one. */
  let failed = $state<string[]>([]);

  const profile = $derived(account.profile);
  const provider = $derived(profile?.provider === "discord" || profile?.provider === "google" ? profile.provider : null);
  const avatar = $derived(workingPicture(profile, failed));
  const displayName = $derived(profile?.name ?? profile?.email?.split("@")[0] ?? "Signed in");
  const initials = $derived(displayName.split(/\s+/).map((part) => part[0]).join("").slice(0, 2).toUpperCase());
  const away = $derived(search.away(CARDS.account));

  const syncText = $derived.by(() => {
    if (account.syncing) return "Syncing…";
    if (account.error) return account.error;
    return account.lastSyncedAt ? `Synced ${ago(account.lastSyncedAt)}` : "Not synced yet";
  });

  const travels = $derived([
    { icon: SlidersHorizontal, name: "Preferences", detail: "Theme, sidebar and how lists look" },
    { icon: PackagePlus, name: "Picked apps", detail: "What you checked and pinned" },
    { icon: Gamepad2, name: "Game Saves setup", detail: "Custom games, folder, schedule" },
    ...(account.owner ? [{ icon: GitBranch, name: "Projects", detail: "Paths, and your AI keys, sealed" }] : []),
    { icon: KeyRound, name: "Passwords", detail: "Sealed with your master password" },
  ]);
  const stays = [
    { icon: AppWindow, name: "How it starts", detail: "With Windows, beside the clock" },
    { icon: Puzzle, name: "Browsers", detail: "Connections, and Windows Hello" },
    { icon: HardDrive, name: "Files", detail: "Apps, scans, saves and backups" },
  ];

  async function refreshPicture() {
    if (provider && await account.signIn(provider, true)) failed = [];
  }
</script>

{#snippet picture()}
  <span class="avatar">
    {#if avatar}
      <img src={avatar} alt="" referrerpolicy="no-referrer" onerror={() => (failed = [...failed, avatar])} />
    {:else if provider}
      <button class="initials" title="Read my picture again" onclick={refreshPicture}><span aria-hidden="true">{initials}</span><RefreshCw size={16} /></button>
    {:else}
      <span class="initials" aria-hidden="true">{initials}</span>
    {/if}
    {#if provider}<span class="provider {provider}" aria-hidden="true"><BrandIcon brand={provider} size={11} /></span>{/if}
  </span>
{/snippet}

{#snippet signOut()}
  <button class="btn small" disabled={account.syncing} onclick={() => account.signOut()}><LogOut size={13} /> Sign out</button>
{/snippet}

{#snippet browserWait(signingIn: "discord" | "google")}
  <Banner title="Continue in your browser">
    Finish signing in with {providerNames[signingIn]} in the tab that just opened.
    {#snippet actions()}<button class="btn small" type="button" onclick={() => account.cancelSignIn()}>Cancel</button>{/snippet}
  </Banner>
{/snippet}

{#snippet things(title: string, list: typeof stays)}
  <div class="group" style:--rows={list.length}>
    <h3>{title}</h3>
    <ul>
      {#each list as { icon: Icon, name, detail } (name)}
        <li title={`${name}\n${detail}`}><Icon size={14} /><b>{name}</b><small>{detail}</small></li>
      {/each}
    </ul>
  </div>
{/snippet}

{#if profile}
  <Panel lead={picture} title={displayName} detail={profile.email ?? (provider ? `Signed in with ${providerNames[provider]}` : "Signed in")} aside={signOut} area="account" {away}>
    {#if account.signingIn}{@render browserWait(account.signingIn)}{/if}
    <div class="sync" class:error={!!account.error && !account.syncing}>
      {#if account.syncing}<LoaderCircle size={14} class="spin" />{:else if account.error}<TriangleAlert size={14} />{:else}<i class:waiting={!account.lastSyncedAt} aria-hidden="true"></i>{/if}
      <span role="status">{syncText}</span>
      <button class="btn small" disabled={account.syncing} onclick={() => account.sync(true)}>Sync now</button>
    </div>
    <div class="lists">
      {@render things("In your account", travels)}
      {@render things("Only on this PC", stays)}
    </div>
  </Panel>
{:else}
  <Panel icon={CloudUpload} title="Your account" detail="Sign in, and MYLE is the same on every PC." area="account" {away}>
    {#if account.signingIn}
      {@render browserWait(account.signingIn)}
    {:else}
      <div class="providers">
        <button class="btn discord" aria-label="Sign in with Discord" onclick={() => account.signIn("discord")}><BrandIcon brand="discord" size={17} /> Discord</button>
        <button class="btn" aria-label="Sign in with Google" onclick={() => account.signIn("google")}><BrandIcon brand="google" size={15} /> Google</button>
      </div>
    {/if}
    <div class="lists alone">{@render things("An account keeps", travels)}</div>
    <p><LockKeyhole size={13} /> You sign in on Discord's or Google's own page: MYLE never sees your password.</p>
  </Panel>
{/if}

<style>
  .avatar { position: relative; flex: none; width: 44px; height: 44px; }

  .avatar img,
  .initials { width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }

  .initials { display: grid; place-items: center; background: var(--accent-grad); color: var(--btn-primary-text); font-size: var(--fs-lg); font-weight: 700; }

  .initials > :global(*) { grid-area: 1 / 1; transition: opacity var(--dur-fast); }

  .initials > :global(svg) { opacity: 0; }

  button.initials:is(:hover, :focus-visible) > :global(svg) { opacity: 1; }

  button.initials:is(:hover, :focus-visible) > span { opacity: 0; }

  .provider { position: absolute; right: -3px; bottom: -3px; display: grid; place-items: center; width: 20px; height: 20px; border: 2px solid var(--solid-fill-top); border-radius: 50%; background: #fff; pointer-events: none; }

  .provider.discord { background: #5865f2; color: #fff; }

  .sync { display: flex; align-items: center; gap: 10px; padding: 6px 6px 6px 13px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-md); }

  .sync > :global(svg) { flex: none; }

  .sync span { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .sync.error { color: var(--danger); }

  .sync.error span { padding-block: 4px; font-size: var(--fs-sm); line-height: 1.35; white-space: normal; }

  i { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--ok); }

  .waiting { background: var(--idle); }

  .providers { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }

  .discord.btn { background: #5865f2; color: #fff; }

  .discord.btn:hover { background: #4c58dc; }

  /* In a low window only their names, beside each other. */
  .lists { display: grid; grid-auto-columns: minmax(0, 1fr); grid-auto-flow: column; gap: 14px; }

  h3 { margin-bottom: 4px; color: var(--text-3); font-size: var(--fs-sm); font-weight: 600; }

  ul { display: grid; gap: 0 14px; margin: 0; padding: 0; list-style: none; }

  .alone ul { grid-template-columns: 1fr 1fr; }

  li { display: flex; align-items: center; gap: 9px; min-width: 0; height: 22px; color: var(--text-2); font-size: var(--fs-sm); }

  li > :global(svg) { flex: none; color: var(--text-3); }

  b { overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }

  li small { display: none; }

  @media (min-height: 840px) {
    /* What height is left goes to the lines, up to a point. */
    .lists { display: flex; flex: 1; flex-direction: column; }

    .group { display: flex; flex: var(--rows) 1 auto; flex-direction: column; max-height: calc(20px + var(--rows) * 40px); }

    ul { flex: 1; grid-auto-rows: minmax(32px, 1fr); }

    h3 { margin-bottom: 2px; }

    .alone ul { grid-template-columns: minmax(0, 1fr); }

    li { gap: 11px; height: auto; }

    li + li { border-top: 1px solid var(--line); }

    b { flex: 0 0 118px; font-weight: 600; }

    li small { display: block; flex: 1; min-width: 0; overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }
  }

  p { display: flex; gap: 8px; margin-top: auto; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  p :global(svg) { flex: none; margin-top: 2px; }
</style>
