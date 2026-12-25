<script lang="ts">
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Monitor from "@lucide/svelte/icons/monitor";
  import PackagePlus from "@lucide/svelte/icons/package-plus";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Badge from "../../../lib/components/Badge.svelte";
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
      icon: GitBranch,
      title: "GitHub Releases",
      detail: "Project paths, and your AI keys sealed with your vault.",
      scope: "Account sync",
      ownerOnly: true,
    },
    {
      icon: LockKeyhole,
      title: "Password Manager",
      detail: "Everything in the vault, readable only with your master password.",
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

<ul>
  {#each saved as item (item.title)}
    {#if !("ownerOnly" in item) || account.owner}
      {@const here = item.scope === "This PC" || !account.signedIn}
      <li>
        <item.icon size={16} />
        <span class="text"><strong>{item.title}</strong><small>{item.detail}</small></span>
        <Badge tone={here ? "plain" : "good"}>{here ? "This PC" : item.scope === "Vault sync" ? "Account, encrypted" : "Account"}</Badge>
      </li>
    {/if}
  {/each}
</ul>
<p>When two PCs changed the same setting, the newer change stays. Game Saves takes in custom games whose save folder is on this PC.</p>

<style>
  ul { display: grid; margin: 0; padding: 4px 14px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: flex; align-items: center; gap: 13px; padding: 10px 0; color: var(--text-3); }

  li + li { border-top: 1px solid var(--line); }

  li > :global(svg) { flex: none; }

  .text { display: grid; flex: 1; min-width: 0; }

  strong { color: var(--text-1); font-size: var(--fs-md); }

  small,
  p { font-size: var(--fs-sm); line-height: 1.4; }

  p { padding: 10px 14px 0; color: var(--text-3); }
</style>
