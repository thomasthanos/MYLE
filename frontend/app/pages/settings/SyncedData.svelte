<script lang="ts">
  import FolderSync from "@lucide/svelte/icons/folder-sync";
  import Gift from "@lucide/svelte/icons/gift";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import Info from "@lucide/svelte/icons/info";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Monitor from "@lucide/svelte/icons/monitor";
  import PackagePlus from "@lucide/svelte/icons/package-plus";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import { account } from "../../account/account.svelte";

  const saved = [
    {
      icon: SlidersHorizontal,
      title: "App preferences",
      detail: "Theme, sidebar layout, System Cleaner selections, and Disk Analyzer view and size mode.",
      scope: "Account sync",
    },
    {
      icon: PackagePlus,
      title: "Install & Update Apps",
      detail: "Your checked apps, pinned picks, filters, and sort order.",
      scope: "Account sync",
    },
    {
      icon: Gamepad2,
      title: "Game Saves setup",
      detail: "Custom game paths, backup folder location, schedule, per-game auto-backup, tab, and filter.",
      scope: "Account sync",
    },
    {
      icon: Gift,
      title: "Discord Quests",
      detail: "Auto-Pilot and the page's settings. The Discord sign-in only if you use MYLE Passwords, locked with your vault.",
      scope: "Account sync",
    },
    {
      icon: GitBranch,
      title: "GitHub Releases",
      detail: "Project paths on local drives.",
      scope: "Account sync",
      ownerOnly: true,
    },
    {
      icon: LockKeyhole,
      title: "Password Manager",
      detail: "Vault items use separate, encrypted account sync.",
      scope: "Vault sync",
    },
    {
      icon: Monitor,
      title: "Device settings",
      detail: "Windows startup, system tray, browser autofill setup, and Windows Hello.",
      scope: "This PC",
    },
    {
      icon: HardDrive,
      title: "Installed apps and files",
      detail: "Installed software and scan results stay on this PC. Game saves and backup files stay in their selected folders.",
      scope: "This PC",
    },
  ] as const;
</script>

<section class="panel" aria-labelledby="synced-title">
  <header class="head">
    <div class="head-left">
      <span class="card-icon"><FolderSync size={16} /></span>
      <div>
        <h2 id="synced-title">What's saved</h2>
        <p class="sub">Account sync and local storage</p>
      </div>
    </div>
    <span class="scope" class:on={account.signedIn}>
      {account.signedIn ? "Account connected" : "Signed out"}
    </span>
  </header>

  <ul>
    {#each saved as item (item.title)}
      {#if !("ownerOnly" in item) || account.owner}
        <li class:local={item.scope === "This PC"}>
          <span class="icon"><item.icon size={16} /></span>
          <span class="text">
            <strong>{item.title}</strong>
            <small>{item.detail}</small>
          </span>
          <span class="storage-badge" class:account-scope={item.scope !== "This PC" && account.signedIn}>
            {account.signedIn ? item.scope : "This PC"}
          </span>
        </li>
      {/if}
    {/each}
  </ul>

  <p class="note">
    <Info size={13} />
    <span>
      For app settings, the most recent change wins. Game Saves imports custom games whose save folders exist on this PC.
    </span>
  </p>
</section>

<style>
  .panel { display: grid; gap: 14px; padding: 16px; border: 1px solid var(--glass-border); border-radius: var(--radius-md); background: var(--surface-fill); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.04); }

  .head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; }

  .head-left { display: flex; align-items: center; gap: 11px; min-width: 0; }

  .card-icon { display: grid; place-items: center; width: 34px; height: 34px; flex: none; border: 1px solid rgb(var(--accent-rgb) / 0.22); border-radius: 10px; background: linear-gradient(160deg, rgb(var(--accent-rgb) / 0.16), rgb(var(--accent-rgb) / 0.04)); color: rgb(var(--accent-soft-rgb)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.1); }

  h2 { font-size: 14.5px; line-height: 1.2; }

  .sub { margin-top: 2px; color: var(--text-3); font-size: 11.5px; }

  .scope { padding: 3px 10px; border: 1px solid rgb(255 255 255 / 0.08); border-radius: 999px; background: rgb(255 255 255 / 0.03); color: var(--text-3); font-size: 11px; font-weight: 500; }

  .scope.on { border-color: rgb(var(--accent-rgb) / 0.28); background: rgb(var(--accent-rgb) / 0.1); color: rgb(var(--accent-soft-rgb)); box-shadow: 0 0 8px rgb(var(--accent-rgb) / 0.18); }

  ul { display: grid; gap: 8px; margin: 0; padding: 0; list-style: none; }

  li { display: flex; align-items: center; gap: 12px; padding: 11px 13px; border: 1px solid var(--glass-border); border-radius: 11px; background: var(--input-fill); }

  li.local { border-style: dashed; border-color: var(--glass-border); background: var(--input-fill); opacity: 0.85; }

  .icon { display: grid; place-items: center; width: 32px; height: 32px; flex: none; border: 1px solid rgb(var(--accent-rgb) / 0.18); border-radius: 9px; background: rgb(var(--accent-rgb) / 0.08); color: rgb(var(--accent-soft-rgb) / 0.92); }

  .local .icon { border-color: rgb(255 255 255 / 0.09); background: rgb(255 255 255 / 0.035); color: var(--text-3); }

  .text { display: grid; gap: 1px; flex: 1; min-width: 0; }

  strong { font-size: 12.5px; font-weight: 600; }

  small { color: var(--text-3); font-size: 11.5px; line-height: 1.45; }

  .storage-badge { flex: none; white-space: nowrap; padding: 2px 9px; border: 1px solid rgb(255 255 255 / 0.08); border-radius: 999px; color: var(--text-3); font-size: 10.5px; font-weight: 600; }

  .storage-badge.account-scope { border-color: rgb(62 207 142 / 0.3); background: rgb(62 207 142 / 0.09); color: rgb(110 225 175); box-shadow: 0 0 8px rgb(62 207 142 / 0.15); }

  .note { display: flex; align-items: flex-start; gap: 8px; padding-top: 10px; border-top: 1px solid rgb(255 255 255 / 0.05); color: var(--text-3); font-size: 11px; line-height: 1.5; }

  .note :global(svg) { flex: none; margin-top: 2px; color: var(--text-3); }
</style>
