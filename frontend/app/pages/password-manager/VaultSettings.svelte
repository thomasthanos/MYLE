<script lang="ts">
  /* Everything about the vault itself, in one place: how it locks, how it is kept safe, and what fills from it. */
  import type { Component, Snippet } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import AtSign from "@lucide/svelte/icons/at-sign";
  import BellRing from "@lucide/svelte/icons/bell-ring";
  import ClipboardX from "@lucide/svelte/icons/clipboard-x";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import Fingerprint from "@lucide/svelte/icons/fingerprint";
  import Globe from "@lucide/svelte/icons/globe";
  import History from "@lucide/svelte/icons/history";
  import Image from "@lucide/svelte/icons/image";
  import Keyboard from "@lucide/svelte/icons/keyboard";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import MonitorSmartphone from "@lucide/svelte/icons/monitor-smartphone";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Users from "@lucide/svelte/icons/users";
  import Timer from "@lucide/svelte/icons/timer";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Banner from "../../../lib/components/Banner.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { ago } from "../../../lib/format";
  import { QUICK_UNLOCK } from "../../../lib/platform";
  import { passwords as p, spanOf } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";
  import type { DialogKind } from "./VaultDialog.svelte";

  let { hotkey, ondialog, onbrowser }: {
    /** The keys that fill Windows programs; null when others hold them, undefined until known. */
    hotkey: string | null | undefined;
    ondialog: (dialog: DialogKind) => void;
    onbrowser: () => void;
  } = $props();

  type Icon = Component<{ size?: number | string; strokeWidth?: number | string }>;
  const lockTimes = [1, 5, 15, 60, 0].map((minutes) => ({ value: String(minutes), label: minutes === 0 ? "Never" : minutes === 60 ? "1 hour" : `${minutes} ${minutes === 1 ? "minute" : "minutes"}` }));
  const clipboardTimes = [10, 30, 60, 120].map((seconds) => ({ value: String(seconds), label: spanOf(seconds) }));
  const reminders = [30, 90, 180, 365, 0].map((days) => ({ value: String(days), label: days === 0 ? "Never" : days === 365 ? "Every year" : `Every ${days} days` }));
  let helloBusy = $state(false);

  async function toggleHello() {
    helloBusy = true;
    await p.setHello(!p.hello.enabled);
    helloBusy = false;
  }
</script>

{#snippet row(Icon: Icon, title: string, text: string, control: Snippet)}
  <div class="row">
    <span class="tile" aria-hidden="true"><Icon size={16} strokeWidth={1.9} /></span>
    <span class="text"><strong>{title}</strong><small>{text}</small></span>
    <span class="control">{@render control()}</span>
  </div>
{/snippet}

<SubScreen title="Vault settings">
  {#if p.autoLockMinutes === 0}
    <Banner tone="warn" title="The vault never locks by itself">Anyone at this PC can open your passwords. It still locks with Windows (Win+L) and when the PC sleeps.</Banner>
  {/if}

  <h3>Locking and signing in</h3>
  <section class="rows glass">
    {@render row(Timer, "Lock after", "When you have not touched it for this long. It also locks with Windows and when the PC sleeps.", lock)}
    {#snippet lock()}<Select ariaLabel="Lock after" align="end" minWidth="130px" options={lockTimes} value={String(p.autoLockMinutes)} onchange={(minutes) => p.setAutoLock(Number(minutes))} />{/snippet}
    {#if p.hello.available}
      {@render row(Fingerprint, `Open with ${QUICK_UNLOCK}`, "Your PIN, fingerprint or face opens the vault on this PC.", hello)}
      {#snippet hello()}<input type="checkbox" class="switch" role="switch" aria-label="Open with {QUICK_UNLOCK}" checked={p.hello.enabled} disabled={helloBusy} onclick={(event) => { event.preventDefault(); void toggleHello(); }} />{/snippet}
    {/if}
    {@render row(KeyRound, "Master password", "The one password you have to remember.", master)}
    {#snippet master()}<button class="btn" onclick={() => ondialog({ kind: "master" })}>Change…</button>{/snippet}
    {@render row(LifeBuoy, "Recovery code", "The way back in if you forget your master password. A new one replaces the one you have.", recovery)}
    {#snippet recovery()}<button class="btn" onclick={() => ondialog({ kind: "recovery" })}>Make a new one…</button>{/snippet}
    {@render row(ClipboardX, "Clear the clipboard after", "A copied password does not stay there, nor in Windows' clipboard history.", clipboard)}
    {#snippet clipboard()}<Select ariaLabel="Clear the clipboard after" align="end" minWidth="130px" options={clipboardTimes} value={String(p.clipboardSeconds)} onchange={(seconds) => p.setClipboardSeconds(Number(seconds))} />{/snippet}
  </section>

  <h3>Watching over it</h3>
  <section class="rows glass">
    {@render row(ShieldCheck, "Check for leaks every week", "Whether a password of yours was stolen from some website. MYLE tells you only when it finds something new.", weekly)}
    {#snippet weekly()}<input type="checkbox" class="switch" role="switch" aria-label="Check for leaks every week" checked={p.weeklyLeakCheck} onchange={(event) => p.setWeeklyLeakCheck(event.currentTarget.checked)} />{/snippet}
    {@render row(History, "Activity", p.keepActivity ? "When each password was shown, copied or filled in on this PC." : "Off: nothing is written down.", activity)}
    {#snippet activity()}<button class="btn" onclick={() => p.show({ kind: "none" }, "activity")}>Open</button>{/snippet}
    {@render row(Users, "Shared vaults", "Entries you have together with your family or your team.", shared)}
    {#snippet shared()}<button class="btn" onclick={() => p.show({ kind: "none" }, "shared")}>Open</button>{/snippet}
    {@render row(LifeBuoy, "Emergency access", "Someone you trust can ask for your passwords, and you have days to say no.", emergency)}
    {#snippet emergency()}<button class="btn" onclick={() => p.show({ kind: "none" }, "emergency")}>Open</button>{/snippet}
    {@render row(MonitorSmartphone, "Devices", "Where your vault is, and taking it off one you lost or no longer use.", devices)}
    {#snippet devices()}<button class="btn" onclick={() => p.show({ kind: "none" }, "devices")}>Open</button>{/snippet}
  </section>

  <h3>Backup and moving</h3>
  <section class="rows glass">
    {@render row(Archive, "Encrypted backup", p.lastBackupAt ? `Last saved ${ago(p.lastBackupAt)}.` : "None saved yet. One file with everything in the vault, under a password of its own.", backup)}
    {#snippet backup()}<button class="btn" class:primary={p.backupDue !== null} onclick={() => ondialog({ kind: "export" })}>Save a backup…</button>{/snippet}
    {@render row(BellRing, "Remind me", "When the last backup gets this old.", reminder)}
    {#snippet reminder()}<Select ariaLabel="Remind me of a backup" align="end" minWidth="130px" options={reminders} value={String(p.backupReminderDays)} onchange={(days) => p.setBackupReminder(Number(days))} />{/snippet}
    {@render row(Download, "Import passwords", "From your browser, another password manager, or a MYLE backup.", importing)}
    {#snippet importing()}<button class="btn" onclick={() => p.show({ kind: "none" }, "import")}>Import…</button>{/snippet}
    {@render row(FileText, "Export as CSV", "Your logins, for another password manager. Not encrypted: anyone who opens the file can read it.", csv)}
    {#snippet csv()}<button class="btn" onclick={() => ondialog({ kind: "csv" })}>Export…</button>{/snippet}
  </section>

  <h3>Filling in</h3>
  <section class="rows glass">
    {@render row(Globe, "Browser filling", "MYLE's extension fills and saves logins on websites.", browser)}
    {#snippet browser()}<button class="btn" onclick={onbrowser}>Set up…</button>{/snippet}
    {@render row(AtSign, "Email aliases", "A new address for each website that forwards to yours, from your account with addy.io or SimpleLogin.", aliases)}
    {#snippet aliases()}<button class="btn" onclick={() => p.show({ kind: "none" }, "aliases")}>Set up…</button>{/snippet}
    {@render row(Keyboard, "Windows programs", hotkey === null ? "Off: other programs hold both Ctrl+Shift+L and Ctrl+Alt+Shift+L." : "Press the keys in a program's sign-in to fill the login linked to it.", keys)}
    {#snippet keys()}{#if hotkey}<span class="keys">{#each hotkey.split("+") as key (key)}<kbd>{key}</kbd>{/each}</span>{/if}{/snippet}
    {@render row(SquareTerminal, "SSH agent", "ssh and Git use the SSH keys in your vault, asking you each time.", agent)}
    {#snippet agent()}<button class="btn" onclick={() => p.show({ kind: "none" }, "ssh")}>Set up…</button>{/snippet}
    {@render row(Image, "Website icons", "Each website is asked for its own icon. Off, MYLE shows its first letter.", icons)}
    {#snippet icons()}<input type="checkbox" class="switch" role="switch" aria-label="Website icons" checked={p.websiteIcons} onchange={(event) => p.setWebsiteIcons(event.currentTarget.checked)} />{/snippet}
  </section>

  <h3>Deleting</h3>
  <section class="rows glass">
    {@render row(Undo2, "Recently deleted", "What you delete stays here for 30 days before it goes for good.", deleted)}
    {#snippet deleted()}<button class="btn" onclick={() => p.show({ kind: "none" }, "deleted")}>Open</button>{/snippet}
    {@render row(Trash2, "Delete everything", "From this PC, your account and every device that syncs with it.", all)}
    {#snippet all()}<button class="btn" disabled={!p.entries.length} onclick={() => ondialog({ kind: "deleteAll" })}>Delete all…</button>{/snippet}
  </section>
</SubScreen>

<style>
  h3 { margin: 8px auto -6px; padding-left: 4px; color: var(--text-2); font-size: var(--fs-md); }

  .rows { display: grid; padding: 4px; }

  .row { display: flex; align-items: center; gap: 13px; min-width: 0; padding: 10px 12px 10px 10px; }

  .row + .row { border-top: 1px solid var(--line); }

  .tile { display: grid; place-items: center; flex: none; width: 34px; height: 34px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { font-size: var(--fs-md); }

  .text small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; text-wrap: pretty; }

  .control { display: flex; flex: none; justify-content: flex-end; }

  .keys { display: flex; gap: 3px; }

  @media (max-width: 560px) {
    .row { flex-wrap: wrap; }
    .text { flex-basis: calc(100% - 60px); }
    .control { width: 100%; }
  }
</style>
