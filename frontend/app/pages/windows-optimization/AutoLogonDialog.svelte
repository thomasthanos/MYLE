<script lang="ts">
  import { onMount } from "svelte";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Copy from "@lucide/svelte/icons/copy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import type { AutoLogonResult, AutoLogonStage } from "./api";
  import { windowsOptimizationState as tools } from "./state.svelte";

  const stageLabels: Record<AutoLogonStage, string> = {
    inspectAccount: "Inspect the current Windows account",
    prepareRequest: "Prepare the administrator request",
    administratorApproval: "Ask Windows for administrator approval",
    administratorApproved: "Administrator helper started",
    helperLock: "Lock the Auto-Logon operation",
    readRequest: "Read the Auto-Logon request",
    verifyCaller: "Verify the requesting account",
    checkConfiguration: "Check the existing configuration",
    passwordDialog: "MYLE password dialog",
    verifyPassword: "Verify the password with Windows",
    verifyAccount: "Match the authenticated account SID",
    recheckConfiguration: "Recheck the Auto-Logon configuration",
    openSignInSettings: "Open Windows sign-in settings",
    saveConfiguration: "Save the Auto-Logon configuration",
  };
  const resultTitles: Record<AutoLogonResult, string> = {
    enabled: "Auto-Logon enabled",
    disabled: "Auto-Logon disabled",
    cancelled: "Auto-Logon cancelled",
    needsAdmin: "Administrator approval required",
    conflict: "Auto-Logon configuration conflict",
    unsupported: "Auto-Logon unavailable",
    failed: "Auto-Logon failed",
  };

  let dialog = $state<HTMLDialogElement>();
  let copyStatus = $state("");
  const account = $derived(tools.snapshot?.autoLogon);
  const report = $derived(tools.autoLogonReport);
  const diagnostics = $derived(report?.diagnostics);
  const isReport = $derived(tools.autoLogonDialog === "report");
  const isEnable = $derived(tools.autoLogonDialog === "enable");
  const busy = $derived(tools.autoLogonRequest !== null);
  const title = $derived(isReport
    ? report ? resultTitles[report.result] : "Updating Auto-Logon"
    : isEnable ? "Enable Windows Auto-Logon" : "Disable Windows Auto-Logon");

  onMount(() => {
    dialog?.showModal();
    return () => dialog?.close();
  });

  function cancel(event: Event) {
    event.preventDefault();
    tools.dismissAutoLogonDialog();
  }

  async function copyDiagnostics() {
    if (!report || !diagnostics) return;
    const { operation, startedAt, result } = report;
    try {
      await navigator.clipboard.writeText(JSON.stringify({ operation, startedAt, result, ...diagnostics }, null, 2));
      copyStatus = "Diagnostics copied.";
    } catch {
      copyStatus = "Could not copy diagnostics.";
    }
  }
</script>

<dialog bind:this={dialog} oncancel={cancel} class="autologon-dialog glass glass--3" aria-labelledby="autologon-title">
  <div class="body">
    <header>
      <span class="mark"><img src="/icons/Windows-AutoLogon.svg" alt="" width="40" height="40" /></span>
      <div>
        <h2 id="autologon-title">{title}</h2>
        <p>Windows Optimization</p>
      </div>
    </header>

    {#if busy}
      <div class="notice" role="status">
        <LoaderCircle size={17} class="spin" />
        <p>{tools.autoLogonRequest === "enable"
          ? "Approve the Windows administrator request, then continue in the MYLE password window."
          : "Approve the Windows administrator request to remove automatic sign-in."}</p>
      </div>
    {:else if isReport && report}
      <div class="notice" class:success={report.result === "enabled" || report.result === "disabled"} role="status">
        {#if report.result === "enabled" || report.result === "disabled"}<ShieldCheck size={17} />{:else}<CircleAlert size={17} />{/if}
        <p>{report.note}</p>
      </div>
      {#if diagnostics}
        <section class="diagnostics surface" aria-labelledby="autologon-diagnostics-title">
          <div class="diagnostics-header">
            <h3 id="autologon-diagnostics-title">Diagnostics</h3>
            <time datetime={report.startedAt}>{new Date(report.startedAt).toLocaleTimeString()}</time>
          </div>
          <dl>
            <div><dt>Operation</dt><dd>{report.operation}</dd></div>
            <div><dt>Starting status</dt><dd>{diagnostics.initialStatus ?? "Unknown"}</dd></div>
            <div><dt>Account type</dt><dd>{diagnostics.accountType ?? "Unknown"}</dd></div>
            {#if diagnostics.credentialFormat}<div><dt>Sign-in name type</dt><dd>{diagnostics.credentialFormat}</dd></div>{/if}
            {#if diagnostics.accountType === "microsoft"}
              <div><dt>Windows Hello-only</dt><dd>{diagnostics.helloOnly === null ? "Unknown" : diagnostics.helloOnly ? "On" : "Off"}</dd></div>
            {/if}
            {#if diagnostics.win32Error !== null}<div><dt>Win32 error</dt><dd>{diagnostics.win32Error}</dd></div>{/if}
            {#if diagnostics.helperExitCode !== null}
              <div><dt>Helper exit code</dt><dd>0x{diagnostics.helperExitCode.toString(16).padStart(8, "0").toUpperCase()}</dd></div>
            {/if}
            <div><dt>Elapsed</dt><dd>{diagnostics.elapsedMs.toLocaleString()} ms</dd></div>
          </dl>
          <ol aria-label="Auto-Logon checkpoints">
            {#each diagnostics.checkpoints as { stage, elapsedMs }}
              <li><span>{stageLabels[stage]}</span><code>+{elapsedMs.toLocaleString()} ms</code></li>
            {/each}
          </ol>
        </section>
      {/if}
    {:else if isEnable}
      <div class="account surface">
        <strong>{account?.displayName || "Current Windows account"}</strong>
        <span>{account?.accountName}</span>
      </div>
      <div class="notice">
        <CircleAlert size={17} />
        <p>Windows will sign in to this account automatically after startup. Anyone with physical access to this PC may be able to access the account.</p>
      </div>
    {:else}
      <div class="notice">
        <CircleAlert size={17} />
        <p>{account?.status === "conflict"
          ? `This removes the automatic sign-in configuration for ${account.configuredUser ?? "another Windows account"}.`
          : "Windows will ask you to sign in after startup. MYLE will remove the stored Auto-Logon password."}</p>
      </div>
    {/if}

    {#if !busy}
      <footer>
        {#if isReport}
          <span class="copy-status" aria-live="polite">{copyStatus}</span>
          {#if diagnostics}<button class="btn" onclick={copyDiagnostics}><Copy size={14} /> Copy diagnostics</button>{/if}
          <button class="btn primary" onclick={() => tools.dismissAutoLogonDialog()}>Close</button>
        {:else}
          <button class="btn" onclick={() => tools.dismissAutoLogonDialog()}>Cancel</button>
          <button class="btn primary" disabled={tools.locked} onclick={() => tools.confirmAutoLogon()}>
            {isEnable ? "Continue" : "Disable Auto-Logon"}
          </button>
        {/if}
      </footer>
    {/if}
  </div>
</dialog>

<style>
  dialog { width: min(545px, calc(100vw - 32px)); max-height: calc(var(--modal-viewport-height, 100dvh) - 32px); margin: auto; padding: 0; overflow: hidden; color: var(--text-1); border-radius: var(--radius-xl); }
  dialog::backdrop { background: rgb(5 8 15 / 0.65); }
  .body { display: grid; gap: 14px; padding: 20px; overflow: auto; max-height: inherit; border-radius: inherit; }
  header { display: flex; align-items: center; gap: 10px; }
  .mark { flex: 0 0 40px; }
  h2 { font-size: 17px; }
  header p { margin-top: 2px; color: var(--text-3); font-size: 11px; }
  .account { display: grid; gap: 3px; padding: 10px 12px; overflow-wrap: anywhere; }
  .account span { color: var(--text-2); font-size: 11px; }
  .notice { display: flex; align-items: flex-start; gap: 9px; padding: 10px 12px; border: 1px solid rgb(var(--accent-rgb) / 0.15); border-radius: 10px; background: rgb(var(--accent-rgb) / 0.06); font-size: 12px; line-height: 1.5; }
  .notice :global(svg) { flex: none; margin-top: 1px; color: rgb(var(--accent-soft-rgb)); }
  .notice.success { border-color: rgb(70 207 156 / 0.2); background: rgb(70 207 156 / 0.065); }
  .notice.success :global(svg) { color: rgb(100 221 175); }
  .diagnostics { display: grid; gap: 9px; padding: 11px 12px; }
  .diagnostics-header { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .diagnostics h3 { font-size: 12px; }
  time, dt, code { color: var(--text-3); font-size: 10.5px; }
  dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(136px, 1fr)); gap: 8px; margin: 0; }
  dd { margin: 2px 0 0; font-size: 11px; overflow-wrap: anywhere; }
  ol { display: grid; gap: 6px; margin: 0; padding: 8px 0 0; list-style: none; border-top: 1px solid rgb(255 255 255 / 0.075); }
  li { display: flex; justify-content: space-between; align-items: baseline; gap: 10px; color: var(--text-2); font-size: 11px; }
  code { flex: none; font-family: var(--font-mono); }
  footer { display: flex; align-items: center; justify-content: flex-end; flex-wrap: wrap; gap: 8px; }
  .copy-status { margin-right: auto; color: var(--text-3); font-size: 11px; }
</style>
