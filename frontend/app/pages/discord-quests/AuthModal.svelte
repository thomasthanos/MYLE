<script lang="ts">
  // Setting up the Discord token: what it is, exactly which clicks find it in a
  // browser, what it costs, and one field. Nothing is stored until Discord
  // accepts it.
  import { onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, scale } from "svelte/transition";
  import Check from "@lucide/svelte/icons/check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import Copy from "@lucide/svelte/icons/copy";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import { portal } from "../../../lib/portal";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { toast } from "../../../lib/toast.svelte";
  import { discordQuests } from "./state.svelte";
  import { looksLikeToken, parseTokenInput } from "./model";

  let token = $state("");
  let understood = $state(false);
  let showToken = $state(false);
  let copiedFilter = $state(false);
  let input = $state<HTMLInputElement>();

  const DISCORD = "https://discord.com/channels/@me";
  /** The filter that leaves only Discord's own API calls in the network list. */
  const FILTER = "api/v9";

  const clean = $derived(token.trim());
  const looksToken = $derived(looksLikeToken(clean));
  const ready = $derived(understood && clean.length >= 40 && !discordQuests.authBusy);

  onMount(() => {
    const frame = requestAnimationFrame(() => input?.focus());
    return () => cancelAnimationFrame(frame);
  });

  function onPaste(event: ClipboardEvent) {
    const raw = event.clipboardData?.getData("text") ?? "";
    if (!raw) return;
    // Handle it here so a whole cURL or headers block still becomes one token.
    event.preventDefault();
    token = parseTokenInput(raw);
    if (!looksLikeToken(token)) toast.info("That does not look like a Discord token — the steps above show where it is.");
  }

  async function copyFilter() {
    try {
      await navigator.clipboard.writeText(FILTER);
      copiedFilter = true;
      window.setTimeout(() => (copiedFilter = false), 1600);
    } catch {
      toast.info(`Copy the filter by hand: ${FILTER}`);
    }
  }

  async function openDiscord() {
    await discordQuests.openUrl(DISCORD);
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && !discordQuests.authBusy) {
      event.preventDefault();
      close();
    }
  }

  function close() {
    if (discordQuests.authBusy) return;
    discordQuests.authOpen = false;
    discordQuests.authError = null;
  }

  async function save() {
    if (!ready) return;
    const saved = await discordQuests.saveToken(token);
    if (saved) token = "";
  }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="backdrop" role="presentation" transition:fade={{ duration: 140 }} {@attach portal}>
  <div
    class="dialog glass glass--3"
    role="dialog"
    aria-modal="true"
    aria-labelledby="quest-token-title"
    aria-describedby="quest-token-why"
    tabindex="-1"
    {@attach dialogFocus}
    transition:scale={{ start: 0.97, duration: 170, easing: cubicOut }}
  >
    <div class="dialog-body">
      <header>
        <span class="icon"><ShieldCheck size={19} /></span>
        <span class="heading">
          <h2 id="quest-token-title">Connect your Discord account</h2>
          <p>Four clicks in your browser, and this page can finish your quests.</p>
        </span>
        <button class="icon-btn" aria-label="Close" onclick={close}><X size={16} /></button>
      </header>

      <p id="quest-token-why" class="why">
        No password, ever: this is the same session token your browser already sends to Discord. On this PC it is sealed
        with Windows' own encryption (DPAPI) and never shown again. If you are signed in to MYLE and use MYLE Passwords, a
        copy locked with your vault goes to your account: only you can open it.
      </p>

      <section class="guide" aria-labelledby="guide-title">
        <div class="guide-head">
          <h3 id="guide-title">Where the token is</h3>
          <button class="btn small" type="button" onclick={() => void openDiscord()}>
            <ExternalLink size={12} />Open Discord
          </button>
        </div>

        <ol class="steps">
          <li>
            <span class="step-no">1</span>
            <span class="step-copy">
              <strong>Sign in at discord.com</strong>
              <span>In a browser, not the app — the app hides its network panel.</span>
            </span>
          </li>
          <li>
            <span class="step-no">2</span>
            <span class="step-copy">
              <strong>Press <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>I</kbd></strong>
              <span>Open the <b>Network</b> tab, choose <b>Fetch/XHR</b>, and type this in the filter:</span>
              <button class="mono-chip" type="button" onclick={() => void copyFilter()} title="Copy the filter">
                {FILTER}
                {#if copiedFilter}<Check size={11} />{:else}<Copy size={11} />{/if}
              </button>
            </span>
          </li>
          <li>
            <span class="step-no">3</span>
            <span class="step-copy">
              <strong>Reload the page</strong>
              <span>Press <kbd>F5</kbd>, then click any row that starts with <code>api/v9</code>.</span>
            </span>
          </li>
          <li>
            <span class="step-no">4</span>
            <span class="step-copy">
              <strong>Copy <code>authorization</code></strong>
              <span>On the right: <b>Headers</b> → <b>Request Headers</b> → right-click <code>authorization</code> → Copy value.</span>
            </span>
          </li>
        </ol>

        <p class="tip">
          <strong>Don't sign out of Discord there afterwards.</strong> Signing out ends this token too. Just close the tab.
        </p>

        <p class="tip">
          <strong>Shortcut:</strong> right-click the request → <b>Copy → Copy as cURL</b>, and paste the whole thing below.
          MYLE finds the token inside it.
        </p>
      </section>

      <label class="field">
        <span>Discord token</span>
        <span class="input-row">
          <input
            bind:this={input}
            bind:value={token}
            class="input"
            class:good={looksToken}
            type={showToken ? "text" : "password"}
            autocomplete="off"
            spellcheck="false"
            placeholder="Paste it here — or the whole cURL"
            onpaste={onPaste}
            onkeydown={(event) => event.key === "Enter" && void save()}
          />
          <button
            class="icon-btn"
            type="button"
            aria-label={showToken ? "Hide the token" : "Show the token"}
            onclick={() => (showToken = !showToken)}
          >
            {#if showToken}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
          </button>
        </span>
        {#if clean.length > 0}
          <span class="hint" class:ok={looksToken}>
            {#if looksToken}
              <Check size={11} />Looks like a token.
            {:else}
              <CircleAlert size={11} />That does not look like a token yet — it has three parts, two dots.
            {/if}
          </span>
        {/if}
      </label>

      <details class="risk">
        <summary><TriangleAlert size={13} />Before you paste: what this can cost you</summary>
        <ul>
          <li>Discord's Terms of Service forbid automating quests, and Discord has been acting against quest automation since April 2026.</li>
          <li>A user token is not an app login: pasting one into a program can be treated as a compromised account, and the account can be restricted.</li>
          <li>This is your account and your choice. MYLE never asks for a password, and never claims a reward through a captcha.</li>
        </ul>
      </details>

      <label class="agree">
        <input type="checkbox" class="check" bind:checked={understood} />
        <span>I understand this breaks Discord's rules, and the risk to my account is mine.</span>
      </label>

      {#if discordQuests.authError}
        <p class="error" role="alert"><CircleAlert size={14} />{discordQuests.authError}</p>
      {/if}

      <footer>
        <button class="btn" onclick={close} disabled={discordQuests.authBusy}>Cancel</button>
        <button class="btn primary" disabled={!ready} onclick={() => void save()}>
          {#if discordQuests.authBusy}<LoaderCircle size={14} class="spin" />Checking…{:else}Check &amp; save{/if}
        </button>
      </footer>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 92;
    display: grid;
    place-items: center;
    padding: 22px;
    background: var(--scrim);
  }

  /* No overflow on the glass element: the rim sits 1px outside it. */
  .dialog {
    display: flex;
    flex-direction: column;
    width: min(600px, 100%);
    max-height: calc(var(--modal-viewport-height) - 44px);
    border-radius: var(--radius-xl);
  }

  .dialog-body {
    display: grid;
    gap: 12px;
    min-height: 0;
    padding: 20px;
    overflow: auto;
    border-radius: inherit;
  }

  header {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .icon {
    display: grid;
    place-items: center;
    width: 35px;
    height: 35px;
    flex: none;
    border: 1px solid rgb(var(--accent-rgb) / 0.25);
    border-radius: 10px;
    background: rgb(var(--accent-rgb) / 0.1);
    color: rgb(var(--accent-soft-rgb));
  }

  .heading {
    flex: 1;
  }

  h2 {
    color: var(--text-1);
    font-size: 17px;
  }

  header p {
    margin-top: 3px;
    color: var(--text-3);
    font-size: 11.5px;
  }

  .why {
    color: var(--text-2);
    font-size: 11.5px;
    line-height: 1.55;
  }

  /* The steps are the point of this dialog: numbered, one action each. */
  .guide {
    display: grid;
    gap: 9px;
    padding: 12px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-lg);
    background: rgb(0 0 0 / 0.16);
  }

  .guide-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .guide-head h3 {
    color: var(--text-2);
    font-size: 10.5px;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }

  .steps {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .steps li {
    display: flex;
    align-items: flex-start;
    gap: 9px;
  }

  .step-no {
    display: grid;
    place-items: center;
    width: 19px;
    height: 19px;
    flex: none;
    margin-top: 1px;
    border: 1px solid rgb(var(--accent-rgb) / 0.4);
    border-radius: 50%;
    background: rgb(var(--accent-rgb) / 0.14);
    color: rgb(var(--accent-soft-rgb));
    font-size: 10px;
    font-weight: 700;
  }

  .step-copy {
    display: grid;
    gap: 3px;
    min-width: 0;
    color: var(--text-3);
    font-size: 11px;
    line-height: 1.45;
  }

  .step-copy strong {
    color: var(--text-1);
    font-size: 11.5px;
    font-weight: 600;
  }

  .step-copy b {
    color: var(--text-2);
    font-weight: 600;
  }

  code,
  .mono-chip {
    font-family: var(--font-mono);
    font-size: 10.5px;
  }

  code {
    color: rgb(var(--accent-soft-rgb));
  }

  .mono-chip {
    justify-self: start;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
    padding: 2px 8px;
    border: 1px dashed rgb(255 255 255 / 0.2);
    border-radius: 6px;
    background: rgb(0 0 0 / 0.28);
    color: var(--text-2);
    cursor: pointer;
    transition: border-color var(--dur-fast), color var(--dur-fast);
  }

  .mono-chip:hover {
    border-color: rgb(var(--accent-rgb) / 0.5);
    color: var(--text-1);
  }

  .tip {
    padding-top: 7px;
    border-top: 1px solid rgb(255 255 255 / 0.06);
    color: var(--text-3);
    font-size: 10.75px;
    line-height: 1.45;
  }

  .tip strong {
    color: rgb(var(--accent-soft-rgb));
  }

  kbd {
    padding: 1px 5px;
    border: 1px solid rgb(255 255 255 / 0.14);
    border-radius: 4px;
    background: rgb(0 0 0 / 0.3);
    font-family: var(--font-mono);
    font-size: 10px;
  }

  .field {
    display: grid;
    gap: 6px;
    color: var(--text-2);
    font-size: 11.5px;
  }

  .input-row {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .field .input {
    width: 100%;
    font-family: var(--font-mono);
    font-size: 12px;
    letter-spacing: 0.02em;
  }

  .input.good {
    border-color: rgb(62 207 142 / 0.4);
  }

  .hint {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: #ffd9a8;
    font-size: 10.5px;
  }

  .hint.ok {
    color: #9fe5bd;
  }

  .risk {
    padding: 8px 10px;
    border: 1px solid rgb(229 72 77 / 0.2);
    border-radius: 9px;
    background: rgb(229 72 77 / 0.05);
  }

  .risk summary {
    display: flex;
    align-items: center;
    gap: 6px;
    color: #ff9a9c;
    font-size: 11px;
    cursor: pointer;
    list-style: none;
  }

  .risk summary::-webkit-details-marker {
    display: none;
  }

  .risk ul {
    display: grid;
    gap: 4px;
    margin: 7px 0 0;
    padding-left: 17px;
    color: rgb(255 200 200 / 0.84);
    font-size: 10.75px;
    line-height: 1.45;
  }

  .risk li::marker {
    color: rgb(229 72 77 / 0.9);
  }

  .agree {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    color: var(--text-2);
    font-size: 11.5px;
    line-height: 1.45;
    cursor: pointer;
  }

  .agree .check {
    margin-top: 2px;
  }

  .error {
    display: flex;
    align-items: flex-start;
    gap: 7px;
    color: #ff9a9c;
    font-size: 11.5px;
    line-height: 1.45;
  }

  .error :global(svg) {
    flex: none;
    margin-top: 1px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
