<script lang="ts">
  import { onMount, tick } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Fingerprint from "@lucide/svelte/icons/fingerprint";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LockKeyholeOpen from "@lucide/svelte/icons/lock-keyhole-open";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Banner from "../../../lib/components/Banner.svelte";
  import { QUICK_UNLOCK } from "../../../lib/platform";
  import NewPassword from "./NewPassword.svelte";
  import EmergencyNotice from "./EmergencyNotice.svelte";
  import PasswordInput from "./PasswordInput.svelte";
  import { passwords as p } from "./state.svelte";

  let recovering = $state(false);
  let master = $state("");
  let code = $state("");
  let newMaster = $state("");
  let newReady = $state(false);
  let input = $state<HTMLInputElement>();
  let codeInput = $state<HTMLInputElement>();
  let helloButton = $state<HTMLButtonElement>();

  onMount(async () => {
    await tick();
    // Windows Hello first when it is on: one key press opens the vault.
    (p.hello.enabled ? helloButton : input)?.focus();
    // Just came to the page: Windows Hello asks at once.
    if (p.takeHelloOnOpen() && !p.busy) void p.unlockWithHello(true);
  });

  // A website's sign-in waits for the vault: Windows Hello asks at once (once), as soon as this window can show it; else the password field.
  $effect(() => {
    if (!p.helloForSite || p.busy || recovering) return;
    if (!p.hello.enabled) {
      p.helloForSite = false;
      input?.focus();
      return;
    }
    let later: ReturnType<typeof setTimeout> | undefined;
    const ask = () => {
      clearTimeout(later);
      window.removeEventListener("focus", ask);
      if (!p.helloForSite || p.busy) return;
      p.helloForSite = false;
      void p.unlockWithHello(true);
    };
    // Windows shows its prompt in front of the program in front: on screen behind the browser, MYLE first gets a moment to come forward.
    const go = () => {
      if (document.visibilityState !== "visible" || !p.helloForSite) return;
      if (document.hasFocus()) return ask();
      window.addEventListener("focus", ask);
      clearTimeout(later);
      later = setTimeout(ask, 1500);
    };
    go();
    document.addEventListener("visibilitychange", go);
    return () => {
      document.removeEventListener("visibilitychange", go);
      window.removeEventListener("focus", ask);
      clearTimeout(later);
    };
  });

  async function unlockWithHello() {
    if (p.busy) return;
    await p.unlockWithHello();
  }

  async function setRecovering(value: boolean) {
    if (p.busy) return;
    recovering = value;
    p.error = null;
    await tick();
    (value ? codeInput : p.hello.enabled ? helloButton : input)?.focus();
  }

  async function unlock(event: SubmitEvent) {
    event.preventDefault();
    if (!master || p.busy) return;
    if (await p.unlock(master)) master = "";
    else input?.select();
  }

  async function recover(event: SubmitEvent) {
    event.preventDefault();
    if (!code.trim() || !newReady || p.busy) return;
    if (await p.recover(code, newMaster)) {
      code = "";
      newMaster = "";
    }
  }
</script>

<div class="stage">
  <section class="unlock glass" class:recovering aria-busy={p.busy}>
    <span class="lock" class:open={p.busy} aria-hidden="true">
      {#if recovering}<LifeBuoy size={26} strokeWidth={1.8} />{:else if p.busy}<LockKeyholeOpen size={28} strokeWidth={1.8} />{:else}<LockKeyhole size={28} strokeWidth={1.8} />{/if}
    </span>
    {#if !recovering}
      <EmergencyNotice />
      <h2>Your vault is locked</h2>
      <p>{p.hello.enabled ? `Open it with ${QUICK_UNLOCK}, or with your master password.` : "Enter your master password to open it."}</p>
      {#if p.siteWaiting}
        <Banner tone="info" title="A website is waiting for your passkey">Unlock to carry on: the sign-in in your browser finishes by itself.</Banner>
      {/if}
      {#if p.hello.enabled}
        <button class="btn primary" bind:this={helloButton} disabled={p.busy} onclick={unlockWithHello}>
          {#if p.busy}<LoaderCircle size={16} class="spin" /> Waiting for {QUICK_UNLOCK}…{:else}<Fingerprint size={16} /> Unlock with {QUICK_UNLOCK}{/if}
        </button>
        <div class="or"><span>or</span></div>
      {/if}
      <form onsubmit={unlock}>
        <PasswordInput alone label="Master password" autocomplete="current-password" bad={!!p.error} bind:value={master} bind:input />
        {#if p.error}<p class="error" role="alert">{p.error}</p>{/if}
        <button class="btn" class:primary={!p.hello.enabled} type="submit" disabled={!master || p.busy}>
          {#if p.busy && !p.hello.enabled}<LoaderCircle size={15} class="spin" /> Unlocking…{:else}Unlock{/if}
        </button>
      </form>
      <button class="link" disabled={p.busy} onclick={() => setRecovering(true)}>Forgot it? Use your recovery code</button>
    {:else}
      <h2>Let's get you back in</h2>
      <p>The recovery code opens your vault, and you set a new master password. Your logins stay as they are.</p>
      <form onsubmit={recover}>
        <label class="field">
          <span>Recovery code</span>
          <input class="input mono" data-sensitive placeholder="The code from your file or printout" autocomplete="off" autocapitalize="characters" spellcheck="false" disabled={p.busy} bind:value={code} bind:this={codeInput} />
        </label>
        <NewPassword label="New master password" disabled={p.busy} bind:value={newMaster} bind:ready={newReady} />
        {#if p.error}<Banner tone="bad">{p.error}</Banner>{/if}
        <button class="btn primary" type="submit" disabled={!code.trim() || !newReady || p.busy}>
          {#if p.busy}<LoaderCircle size={16} class="spin" /> Opening your vault…{:else}<KeyRound size={16} /> Set the password and open the vault{/if}
        </button>
      </form>
      <button class="link" disabled={p.busy} onclick={() => setRecovering(false)}><ArrowLeft size={14} /> Back</button>
    {/if}
  </section>
</div>

<style>
  .stage { display: grid; flex: 1; place-items: center; width: 100%; min-height: 0; padding: 12px 0 5vh; }

  .unlock { display: grid; justify-items: center; gap: 12px; width: min(420px, 100%); padding: 32px 32px 20px; text-align: center; }

  .unlock > :global(.banner) { width: 100%; text-align: left; }

  .lock { display: grid; place-items: center; width: 62px; height: 62px; border-radius: var(--radius-md); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); transition: scale var(--dur-med) var(--ease-out); }

  .lock.open { scale: 1.06; }

  h2 { margin-top: 4px; font-size: var(--fs-2xl); line-height: 1.25; }

  p { max-width: 40ch; color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  form { display: grid; gap: 10px; width: 100%; margin-top: 2px; text-align: left; }

  .btn { height: 40px; width: 100%; }

  .unlock > .btn { margin-top: 4px; }

  .error { color: var(--danger); font-size: var(--fs-sm); }

  .or { display: flex; align-items: center; gap: 12px; width: 100%; color: var(--text-3); font-size: var(--fs-sm); }

  .or::before,
  .or::after { content: ""; flex: 1; height: 1px; background: var(--line); }

  .link { display: inline-flex; align-items: center; gap: 7px; padding: 7px 12px; border-radius: var(--radius-sm); color: var(--text-3); font-size: var(--fs-sm); }

  .link:hover:not(:disabled) { background: var(--hover); color: var(--text-1); }

  .link:disabled { opacity: 0.5; }

  .recovering { width: min(460px, 100%); }

  .recovering form { gap: 14px; }

  .field { display: grid; gap: 6px; }

  .field > span { font-size: var(--fs-sm); font-weight: 600; }

  .mono { width: 100%; height: var(--field-h); font-family: var(--font-mono); letter-spacing: 0.04em; }

  .mono::placeholder { font-family: var(--font-sans); letter-spacing: normal; }

  @media (max-height: 800px) {
    .stage { padding-bottom: 8px; }
    .unlock { gap: 9px; padding: 22px 28px 12px; }
    .lock { width: 50px; height: 50px; border-radius: var(--radius-md); }
    .recovering form { gap: 10px; }
  }

  :global(html.mobile) .unlock { width: min(520px, 100%); padding: 30px 22px 20px; border-radius: var(--radius-xl); }

  :global(html.mobile) .btn { height: 52px; border-radius: var(--radius-md); font-size: var(--fs-lg); }

  :global(html.mobile) .mono { height: 50px; font-size: 16px; }

  :global(html.mobile) .link { min-height: 44px; font-size: var(--fs-lg); }
</style>
