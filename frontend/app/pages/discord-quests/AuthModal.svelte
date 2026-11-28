<script lang="ts">
  // Setting up the Discord token: what it is, where to find it, what it costs,
  // and one field. Nothing is stored until Discord accepts it.
  import { onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, scale } from "svelte/transition";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import X from "@lucide/svelte/icons/x";
  import { portal } from "../../../lib/portal";
  import { discordQuests } from "./state.svelte";

  let token = $state("");
  let understood = $state(false);
  let input = $state<HTMLInputElement>();

  const ready = $derived(understood && token.trim().length >= 40 && !discordQuests.authBusy);

  onMount(() => {
    const previouslyFocused = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const frame = requestAnimationFrame(() => input?.focus());
    return () => {
      cancelAnimationFrame(frame);
      if (previouslyFocused?.isConnected) previouslyFocused.focus();
    };
  });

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
    aria-describedby="quest-token-why quest-token-risk"
    tabindex="-1"
    transition:scale={{ start: 0.97, duration: 170, easing: cubicOut }}
  >
    <div class="dialog-body">
      <header>
        <span class="icon"><ShieldCheck size={19} /></span>
        <span class="heading">
          <h2 id="quest-token-title">Connect your Discord account</h2>
          <p>Quests belong to your own Discord login, so this page needs your account's token.</p>
        </span>
        <button class="icon-btn" aria-label="Close" onclick={close}><X size={16} /></button>
      </header>

      <p id="quest-token-why" class="why">
        The token stays on this PC, sealed with Windows' own encryption (DPAPI), so only your Windows account here can
        read it back. It is never shown again, never logged, and never put in a settings file.
      </p>

      <div id="quest-token-risk" class="risk">
        <p><TriangleAlert size={14} /><strong>Read this first.</strong></p>
        <ul>
          <li>Discord's Terms of Service forbid automating quests. Discord has been acting against quest automation since April 2026.</li>
          <li>A user token is not an app login. Pasting one into any program can be treated as a compromised account, and the account can be restricted.</li>
          <li>This is your account and your choice. MYLE never asks for a password, and never claims rewards through a captcha.</li>
        </ul>
      </div>

      <div class="how">
        <h3>Where to find it</h3>
        <ol>
          <li>Open Discord in a browser and sign in, then press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>I</kbd>.</li>
          <li>Go to <strong>Network</strong>, and click anything Discord loads (the messages list, for example).</li>
          <li>Open that request's <strong>Headers</strong> and copy the value of <strong>authorization</strong> — the long line of letters, digits and dots.</li>
          <li>Paste it below. Signing out of that browser session does not revoke it; changing your Discord password does.</li>
        </ol>
      </div>

      <label class="field">
        <span>Discord token</span>
        <input
          bind:this={input}
          bind:value={token}
          class="input"
          type="password"
          autocomplete="off"
          spellcheck="false"
          placeholder="MTIz… .xxxxxx.xxxxxxxxxxxxxxxxxxxxxxxxxxx"
          onkeydown={(event) => event.key === "Enter" && void save()}
        />
      </label>

      <label class="agree">
        <input type="checkbox" class="check" bind:checked={understood} />
        <span>I understand this breaks Discord's rules and the risk to my account is mine.</span>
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
    background: rgb(4 6 12 / 0.64);
  }

  /* No overflow on the glass element: the rim sits 1px outside it. */
  .dialog {
    display: flex;
    flex-direction: column;
    width: min(580px, 100%);
    max-height: calc(100vh - 44px);
    border-radius: var(--radius-xl);
  }

  .dialog-body {
    display: grid;
    gap: 13px;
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
    border: 1px solid rgb(145 158 230 / 0.25);
    border-radius: 10px;
    background: rgb(145 158 230 / 0.1);
    color: rgb(178 190 250);
  }

  .heading {
    flex: 1;
  }

  h2 {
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

  .risk {
    display: grid;
    gap: 5px;
    padding: 10px 12px;
    border: 1px solid rgb(229 72 77 / 0.24);
    border-radius: 10px;
    background: rgb(229 72 77 / 0.07);
  }

  .risk p {
    display: flex;
    align-items: center;
    gap: 7px;
    color: #ff9a9c;
    font-size: 11.5px;
  }

  .risk ul {
    display: grid;
    gap: 4px;
    margin: 0;
    padding-left: 17px;
    color: rgb(255 200 200 / 0.84);
    font-size: 11px;
    line-height: 1.45;
  }

  .risk li::marker {
    color: rgb(229 72 77 / 0.9);
  }

  .how h3 {
    margin-bottom: 5px;
    color: var(--text-2);
    font-size: 10.5px;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }

  .how ol {
    display: grid;
    gap: 4px;
    margin: 0;
    padding-left: 18px;
    color: var(--text-2);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .how li::marker {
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

  .field .input {
    width: 100%;
    font-family: var(--font-mono);
    font-size: 12px;
    letter-spacing: 0.02em;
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
