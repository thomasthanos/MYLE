<script lang="ts">
  // The top of the page: what this does, whether Discord's client is there,
  // which account is in use, and the two switches that matter.
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LogOut from "@lucide/svelte/icons/log-out";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import IconDiscordQuests from "../../../lib/icons/IconDiscordQuests.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import { discordQuests } from "./state.svelte";

  const account = $derived(discordQuests.account);
  const presence = $derived(discordQuests.presence);
  const hasToken = $derived(discordQuests.hasToken);
  const initial = $derived((account?.displayName ?? account?.username ?? "?").slice(0, 1).toUpperCase());
  const pillTone = $derived(presence?.ipc ? "ok" : presence?.running ? "warn" : "off");
  /** Where a copy of the sign-in is, in one line. */
  const backup = $derived({
    saved: "Saved in your MYLE account, locked with your vault",
    vaultLocked: "Unlock MYLE Passwords to save it in your account",
    noVault: "On this PC only. Set up MYLE Passwords to keep a copy",
    signedOut: "On this PC only. Sign in to MYLE to keep a copy",
  }[discordQuests.status?.tokenBackup ?? "signedOut"]);
  const pillText = $derived(presence?.ipc ? "Discord connected" : presence?.running ? "Discord open" : "Discord closed");
</script>

<header class="top">
  <div class="titles">
    <div class="title">
      <span class="title-icon"><IconDiscordQuests size={18} /></span>
      <h1>Discord Quests</h1>
    </div>
    <p>Finish Discord's sponsored quests from here: PC video, mobile-only video, and the ones that ask for a game.</p>
  </div>

  <div class="status">
    {#if hasToken}
      <span class="pill {pillTone}" title={presence?.note ?? (presence?.ipc ? "Discord answered its IPC pipe." : "Discord is not running.")}>
        <span class="dot" class:installed={presence?.ipc} class:update={!presence?.ipc && presence?.running}></span>
        {pillText}
      </span>

      <Popover align="end">
        {#snippet trigger({ toggle, open })}
          <button class="chip account" class:open onclick={toggle} aria-haspopup="menu" aria-expanded={open}>
            {#if account?.avatarUrl}
              <img class="avatar" src={account.avatarUrl} alt="" referrerpolicy="no-referrer" />
            {:else}
              <span class="avatar fallback">{initial}</span>
            {/if}
            <span class="name">{account?.displayName ?? "Discord account"}</span>
            <ChevronDown size={13} class="chevron" />
          </button>
        {/snippet}
        {#snippet children({ close })}
          <div class="menu account-menu" role="menu">
            <div class="menu-handle">{discordQuests.tokenRefused ? "Signed out by Discord" : account ? `@${account.username}` : "Connected"}</div>
            {#if !discordQuests.tokenRefused}<p class="menu-note">{backup}</p>{/if}
            <div class="menu-sep" role="separator"></div>
            <button class="menu-item" role="menuitem" onclick={() => { close(); void discordQuests.checkAccount(); }}>
              <ShieldCheck size={14} />Verify connection
            </button>
            <button class="menu-item" role="menuitem" onclick={() => { close(); discordQuests.authOpen = true; }}>
              <KeyRound size={14} />Switch account
            </button>
            <div class="menu-sep" role="separator"></div>
            <button class="menu-item danger" role="menuitem" disabled={discordQuests.authBusy} onclick={() => { close(); void discordQuests.forgetToken(); }}>
              <LogOut size={14} />Disconnect
            </button>
          </div>
        {/snippet}
      </Popover>

      <button
        class="icon-btn"
        aria-label="Refresh quests"
        title="Refresh quests"
        disabled={discordQuests.refreshing}
        onclick={() => void discordQuests.refreshQuests()}
      >
        <RefreshCw size={15} class={discordQuests.refreshing ? "spin" : ""} />
      </button>

      <label class="autopilot" title="Runs every quest it can by itself, also after MYLE restarts">
        <span>Auto-Pilot</span>
        <input
          type="checkbox"
          class="switch"
          checked={discordQuests.autoPilot}
          disabled={discordQuests.settingsBusy}
          onchange={(event) => void discordQuests.setAutoPilot(event.currentTarget.checked)}
        />
      </label>
    {:else}
      <button class="btn primary" onclick={() => (discordQuests.authOpen = true)}>
        <KeyRound size={14} />Set up token
      </button>
    {/if}

    {#if discordQuests.loading}
      <span class="loading"><LoaderCircle size={14} class="spin" />Checking…</span>
    {/if}
  </div>
</header>

<style>
  .top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 18px;
    margin-bottom: 16px;
  }

  .titles {
    min-width: 0;
  }

  .title {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .title-icon {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    flex: none;
    border: 1px solid rgb(var(--accent-rgb) / 0.2);
    border-radius: 9px;
    background: rgb(var(--accent-rgb) / 0.08);
    color: rgb(var(--accent-soft-rgb) / 0.9);
  }

  h1 {
    margin: 0;
    font-family: var(--font-handwritten);
    font-size: 26px;
    font-weight: 700;
    font-synthesis: none;
    line-height: 1.25;
    background: linear-gradient(180deg, var(--text-1) 15%, var(--text-2) 100%);
    -webkit-background-clip: text;
    background-clip: text;
    -webkit-text-fill-color: transparent;
    filter: drop-shadow(0 2px 8px rgb(0 0 0 / 0.45));
  }

  .titles p {
    margin-top: 4px;
    color: var(--text-2);
    font-size: 12.5px;
    max-width: 62ch;
  }

  .status {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }

  .pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding: 0 10px;
    border: 1px solid rgb(255 255 255 / 0.08);
    border-radius: 999px;
    background: rgb(255 255 255 / 0.03);
    color: var(--text-3);
    font-size: 10.5px;
    white-space: nowrap;
  }

  .pill.ok {
    border-color: rgb(16 185 129 / 0.28);
    color: rgb(120 226 180 / 0.9);
  }

  .pill.warn {
    border-color: rgb(245 180 84 / 0.26);
    color: rgb(255 205 126 / 0.88);
  }

  .pill .dot {
    width: 7px;
    height: 7px;
  }

  .account {
    height: 30px;
    gap: 7px;
    padding: 0 9px 0 4px;
    border-radius: 999px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text-1);
  }

  .account .avatar {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    object-fit: cover;
  }

  .account .avatar.fallback {
    display: grid;
    place-items: center;
    background: rgb(var(--accent-rgb) / 0.35);
    color: #fff;
    font-size: 11px;
  }

  .account .name {
    max-width: 130px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .account :global(.chevron) {
    color: var(--text-3);
    flex: none;
  }

  .account.open :global(.chevron) {
    color: rgb(var(--accent-soft-rgb));
    transform: rotate(180deg);
  }

  .autopilot {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 0 4px 0 10px;
    height: 30px;
    border: 1px solid rgb(255 255 255 / 0.08);
    border-radius: 999px;
    background: rgb(255 255 255 / 0.025);
    color: var(--text-2);
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
  }

  .autopilot:hover {
    border-color: rgb(var(--accent-rgb) / 0.35);
    color: var(--text-1);
  }

  .autopilot .switch {
    width: 34px;
    height: 19px;
  }

  .autopilot .switch::before {
    width: 13px;
    height: 13px;
  }

  .autopilot .switch:checked::before {
    transform: translateX(15px);
  }

  .loading {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-3);
    font-size: 11px;
  }

  .menu-handle {
    padding: 5px 10px 4px;
    color: var(--text-3);
    font-size: 11px;
    font-weight: 500;
    text-align: center;
  }

  .account-menu .menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .account-menu .menu-item :global(svg) {
    flex: none;
    opacity: 0.8;
  }

  .account-menu .menu-note {
    margin: 0;
    padding: 0 10px 7px;
    max-width: 230px;
    color: var(--text-3);
    font-size: 11px;
    line-height: 1.35;
  }

  .account-menu .menu-sep {
    height: 1px;
    margin: 4px 6px;
    background: rgb(255 255 255 / 0.08);
  }

  .account-menu .menu-item.danger {
    color: #fca5a5;
  }

  .account-menu .menu-item.danger:hover {
    background: rgb(239 68 68 / 0.14);
    color: #fecaca;
  }

  @media (max-width: 980px) {
    .top {
      flex-direction: column;
      gap: 12px;
    }

    .status {
      justify-content: flex-start;
    }
  }
</style>
