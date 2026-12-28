<script lang="ts" module>
  import type { ImportPreview } from "./api";

  export type DialogKind =
    | { kind: "import"; preview: ImportPreview }
    | { kind: "export" }
    | { kind: "csv" }
    | { kind: "master" }
    | { kind: "recovery" }
    | { kind: "deleteAll" }
    | { kind: "apple" };
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import Archive from "@lucide/svelte/icons/archive";
  import Download from "@lucide/svelte/icons/download";
  import FileText from "@lucide/svelte/icons/file-text";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { formatBytes } from "../../../lib/format";
  import { ANDROID, DEVICE, IOS, MOBILE } from "../../../lib/platform";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api } from "./api";
  import NewPassword from "./NewPassword.svelte";
  import PasswordInput from "./PasswordInput.svelte";
  import RecoveryCode from "./RecoveryCode.svelte";
  import { passwords as p } from "./state.svelte";

  let { dialog, onclose }: { dialog: DialogKind; onclose: () => void } = $props();

  /** The master password, asked again before anything that opens or replaces it. */
  let master = $state("");
  /** A new password: the master password's, or a backup's. */
  let fresh = $state("");
  let freshReady = $state(false);
  /** The password of the backup being imported. */
  let backupPassword = $state("");
  /** The new recovery code, once made, and whether the user has it. */
  let code = $state<string | null>(null);
  let codeSaved = $state(false);
  /** The readable file just written. */
  let exported = $state<string | null>(null);
  let working = $state(false);
  let error = $state<string | null>(null);
  /** "Delete all": the word typed, and whether passkeys go too. */
  let typed = $state("");
  let withPasskeys = $state(false);

  const looks: Record<DialogKind["kind"], { title: string; icon: Component<{ size?: number | string; strokeWidth?: number | string }>; action: string }> = {
    import: { title: "Import passwords", icon: Download, action: "Import" },
    export: { title: "Save an encrypted backup", icon: Archive, action: "Save backup…" },
    csv: { title: "Export as CSV", icon: FileText, action: "Export…" },
    master: { title: "Change master password", icon: KeyRound, action: "Change" },
    recovery: { title: "New recovery code", icon: LifeBuoy, action: "Make a new code" },
    deleteAll: { title: "Delete everything in the vault", icon: Trash2, action: "Delete all" },
    apple: { title: "Export for Apple Passwords", icon: FileText, action: "Export" },
  };
  const look = $derived(looks[dialog.kind]);
  const ready = $derived.by(() => {
    switch (dialog.kind) {
      case "import": return !dialog.preview.backup ? dialog.preview.count > 0 : !!backupPassword;
      case "export":
      case "master": return !!master && freshReady;
      case "recovery": return code === null ? !!master : codeSaved;
      case "deleteAll": return typed.trim().toUpperCase() === "DELETE" && !!master;
      default: return !!master;
    }
  });
  /** The files on entries, for a backup to take along or not. */
  let withFiles = $state(true);
  const filesHere = $derived(p.entries.filter((entry) => !entry.vault).flatMap((entry) => entry.files).reduce((all, file) => ({ count: all.count + 1, size: all.size + file.size }), { count: 0, size: 0 }));
  const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;
  /** What the file holds: "42 logins", "40 logins and 2 other items". */
  const holds = $derived.by(() => {
    if (dialog.kind !== "import") return "";
    const { count, logins } = dialog.preview;
    const others = count - logins;
    return [logins && plural(logins, "login"), others && plural(others, logins ? "other item" : "item")].filter(Boolean).join(" and ");
  });
  /** Whether anything is left behind by a file that has room only for logins. */
  const onlyLogins = $derived(p.things === "logins" ? "" : " Nor are cards, notes and anything else that is not a login.");
  /** What comes along with the logins, for the preview. */
  const brings = $derived(
    dialog.kind === "import"
      ? new Intl.ListFormat("en").format([
          dialog.preview.withTotp && plural(dialog.preview.withTotp, "2FA key"),
          dialog.preview.withPasskeys && `passkeys for ${plural(dialog.preview.withPasskeys, "login")}`,
          dialog.preview.withHistory && `earlier passwords of ${plural(dialog.preview.withHistory, "login")}`,
        ].filter((part): part is string => !!part))
      : "",
  );

  async function submit() {
    if (working || !ready) return;
    working = true;
    error = null;
    try {
      if (dialog.kind === "import") {
        const done = await api.importFile(dialog.preview.path, dialog.preview.backup ? backupPassword : undefined);
        await p.refresh();
        void p.syncNow();
        const parts = [
          done.added && `${plural(done.added, dialog.preview.logins === dialog.preview.count && !dialog.preview.backup ? "login" : "item")} added`,
          done.completed && `${done.completed} completed with what they lacked`,
          done.same && `${done.same} already there`,
        ].filter((part): part is string => !!part);
        const title = parts.length ? `${parts.join(", ")}.` : "There was nothing in the file.";
        if (done.added || done.completed) toast.success({ title: "Import done", detail: title });
        else toast.info(title);
        void p.show({ kind: "none" });
        onclose();
      } else if (dialog.kind === "export") {
        const saved = await api.exportBackup(fresh, master, withFiles && filesHere.count > 0);
        if (saved) {
          p.backedUp();
          const missing = saved.filesMissing;
          if (missing) toast.info({ title: `Backup saved, without ${plural(missing, "file")}`, detail: `${missing === 1 ? "It is" : "They are"} neither here nor in your account yet: open MYLE where ${missing === 1 ? "it was" : "they were"} added.` });
          else toast.success({ title: "Backup saved, and checked that it opens", detail: "Keep its password: it is not your master password." });
          onclose();
        }
      } else if (dialog.kind === "csv") {
        exported = await api.exportCsv(master);
        master = "";
      } else if (dialog.kind === "master") {
        if (await p.changeMaster(master, fresh)) onclose();
        else error = p.error;
      } else if (dialog.kind === "recovery") {
        if (code === null) {
          code = await api.recoveryNew(master);
          master = "";
        } else {
          await api.recoveryUse();
          void p.syncNow();
          toast.success({ title: "The new recovery code is in use", detail: "The old one no longer opens your vault." });
          onclose();
        }
      } else if (dialog.kind === "deleteAll") {
        if (await p.deleteAll(master, withPasskeys)) onclose();
        else error = p.error;
      } else if (await api.exportApple(master)) {
        toast.success("Exported. Import it in Passwords, then delete the file from Files.");
        onclose();
      }
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      working = false;
    }
  }

  async function deleteExported() {
    try {
      await api.exportCsvDelete();
      toast.success("The file is deleted.");
      onclose();
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
</script>

<Dialog title={look.title} icon={look.icon} busy={working} {onclose} onsubmit={submit}>
  {#if dialog.kind === "import"}
    <p class="path selectable">{dialog.preview.path}</p>
    {#if dialog.preview.backup}
      <p>A MYLE backup. Type the password it was saved with.</p>
      <PasswordInput label="Backup password" data-autofocus bind:value={backupPassword} />
    {:else if dialog.preview.count}
      <p>
        <strong>{holds}</strong>{brings && `, with ${brings}`}. Those you have already are not added twice; they only get what they lack.
      </p>
      <ul class="sample">
        {#each dialog.preview.sample as [title, user], i (i)}<li><span>{title}</span><small>{user}</small></li>{/each}
        {#if dialog.preview.count > dialog.preview.sample.length}<li class="rest"><span>and {dialog.preview.count - dialog.preview.sample.length} more</span></li>{/if}
      </ul>
      {#if dialog.preview.leftOut.length}
        <Banner tone="info" title="Left out">{dialog.preview.leftOut.join(", ")}: the vault has no place for them.</Banner>
      {/if}
    {:else}
      <Banner tone="warn" title="There is nothing to import in this file">{dialog.preview.leftOut.join(", ")}</Banner>
    {/if}
  {:else if dialog.kind === "export"}
    <p>Everything in your vault in one file, encrypted with a password you choose now. Import it in MYLE on any PC to get them back.{#if p.spaces.length}{" "}Shared vaults are not in it: everyone in them has a copy.{/if}</p>
    <PasswordInput label="Your master password" autocomplete="current-password" data-autofocus bind:value={master} />
    <NewPassword label="Password for this backup" hint="Different from your master password, and one you will still find in a few years." bind:value={fresh} bind:ready={freshReady} />
    {#if filesHere.count}
      <label class="with"><input type="checkbox" bind:checked={withFiles} /> <span>With the {plural(filesHere.count, "file")} on your entries <small>({formatBytes(filesHere.size)}, encrypted too)</small></span></label>
    {/if}
  {:else if dialog.kind === "csv"}
    {#if exported}
      <Banner tone="warn" title="Delete it as soon as you have imported it">Anyone who opens this file can read every password.</Banner>
      <p class="path selectable">{exported}</p>
    {:else}
      <p>For moving to another password manager: nearly all of them import it. Passkeys are not in it.{onlyLogins}</p>
      <Banner tone="warn" title="The file is not encrypted">Anyone who opens it can read every password. To keep a copy of your vault, save an encrypted backup instead.</Banner>
      <PasswordInput label="Your master password" autocomplete="current-password" data-autofocus bind:value={master} />
    {/if}
  {:else if dialog.kind === "master"}
    <p>What is in the vault stays as it is, and every device of yours takes the new password with its next sync.</p>
    <PasswordInput label="Current master password" autocomplete="current-password" data-autofocus bind:value={master} />
    <NewPassword label="New master password" bind:value={fresh} bind:ready={freshReady} />
  {:else if dialog.kind === "recovery"}
    {#if code === null}
      <p>The recovery code opens your vault if you forget your master password. If yours is lost, or someone may have seen it, make a new one here.</p>
      <PasswordInput label="Your master password" autocomplete="current-password" data-autofocus bind:value={master} />
    {:else}
      <p>Write it down, save it or print it. It is shown only now. The old code works until you press “Use this code”.</p>
      <RecoveryCode {code} bind:saved={codeSaved} />
    {/if}
  {:else if dialog.kind === "deleteAll"}
    <p>
      Removes everything in the vault from this {DEVICE}, your account and every device that syncs with it. They stay in Recently deleted for 30 days.{#if p.spaces.length}{" "}What is in shared vaults stays: it is the others' too.{/if}
      {#if !withPasskeys && p.counts.passkeys}Logins with a passkey stay, with the passkey; their password goes for good.{/if}
    </p>
    {#if !MOBILE}
      <button type="button" class="btn first" onclick={() => (dialog = { kind: "export" })}><Archive size={14} /> Save an encrypted backup first…</button>
    {:else if IOS}
      <button type="button" class="btn first" onclick={() => (dialog = { kind: "apple" })}><FileText size={14} /> Export for Apple Passwords first…</button>
    {/if}
    {#if !ANDROID && p.counts.passkeys}
      <label class="option">
        <input type="checkbox" class="check" bind:checked={withPasskeys} />
        <span>Delete the {plural(p.counts.passkeys, "passkey")} too<small>Not recommended: a website where you sign in with one may lock you out until you make a new one there. An encrypted backup keeps them.</small></span>
      </label>
    {/if}
    <PasswordInput label="Your master password" autocomplete="current-password" bind:value={master} />
    <label class="typed">Type DELETE to confirm<input class="input" bind:value={typed} autocapitalize="characters" autocomplete="off" spellcheck="false" /></label>
  {:else}
    <p>Makes a CSV in the layout Apple Passwords imports and opens the share sheet. Choose <strong>Save to Files</strong>, then in the Passwords app: <strong>⋯ › Import Passwords</strong> (or Settings › Apps › Passwords › Import) and pick the file.{onlyLogins}</p>
    <Banner tone="warn" title="The file is not encrypted">Delete it from Files right after the import. Passkeys are not included: iOS only moves passkeys between password managers itself.</Banner>
    <PasswordInput label="Your master password" autocomplete="current-password" data-autofocus bind:value={master} />
  {/if}

  {#if error}<Banner tone="bad">{error}</Banner>{/if}

  {#snippet actions()}
    {#if exported}
      <button type="button" class="btn" onclick={onclose}>I will delete it later</button>
      <button type="button" class="btn primary" onclick={deleteExported}><Trash2 size={14} /> Delete it now</button>
    {:else}
      <button type="button" class="btn" onclick={onclose} disabled={working}>Cancel</button>
      <button type="submit" class="btn" class:primary={dialog.kind !== "deleteAll"} class:danger={dialog.kind === "deleteAll"} disabled={working || !ready}>
        {#if working}<LoaderCircle size={14} class="spin" />{/if}
        {dialog.kind === "recovery" && code !== null ? "Use this code" : dialog.kind === "import" && !dialog.preview.backup ? `Import ${plural(dialog.preview.count, dialog.preview.logins === dialog.preview.count ? "login" : "item")}` : look.action}
      </button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .with { display: flex; align-items: center; gap: 10px; color: var(--text-2); font-size: var(--fs-md); cursor: pointer; }

  .with small { color: var(--text-3); font-size: var(--fs-sm); }

  p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .path { overflow: hidden; color: var(--text-3); font: var(--fs-xs) / 1.5 var(--font-mono); text-overflow: ellipsis; white-space: nowrap; }

  .sample { display: grid; gap: 1px; margin: 0; padding: 4px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  .sample li { display: flex; justify-content: space-between; gap: 12px; padding: 6px 10px; font-size: var(--fs-md); }

  .sample li > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .sample small,
  .rest { color: var(--text-3); font-size: var(--fs-sm); }

  .first { justify-self: start; }

  .option { display: flex; align-items: flex-start; gap: 11px; padding: 10px 12px; border: 1px solid var(--line); border-radius: var(--radius-sm); font-size: var(--fs-md); }

  .option small { display: block; margin-top: 2px; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; }

  .typed { display: grid; gap: 5px; font-size: var(--fs-sm); font-weight: 600; }

  .input { height: var(--field-h); }

  :global(html.mobile) .input { height: 50px; font-size: 16px; }
</style>
