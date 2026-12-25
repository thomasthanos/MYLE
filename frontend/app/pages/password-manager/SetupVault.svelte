<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import { DEVICE, MOBILE, QUICK_UNLOCK } from "../../../lib/platform";
  import NewPassword from "./NewPassword.svelte";
  import RecoveryCode from "./RecoveryCode.svelte";
  import { passwords as p } from "./state.svelte";

  let master = $state("");
  let ready = $state(false);
  let code = $state<string | null>(null);
  let saved = $state(false);
  /** Also open the vault with Windows Hello (or the phone's biometrics) here. */
  let useHello = $state(true);

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (!ready || p.busy) return;
    code = await p.create(master);
    if (code) master = "";
  }
</script>

<section class="setup glass" class:mobile={MOBILE}>
  {#if code === null}
    <div class="intro">
      <span class="badge"><ShieldCheck size={22} /></span>
      <h2>{MOBILE ? "Create your vault." : "Create your password vault"}</h2>
      <p>
        {#if MOBILE}
          Choose one strong master password. It protects every password you save in MYLE.
        {:else}
        Everything is encrypted on this {DEVICE} with your master password before it is saved or synced. Nobody else can
        read it: not the sync server, and not us.
        {/if}
      </p>
    </div>

    <form onsubmit={create}>
      <NewPassword label="Master password" bind:value={master} bind:ready disabled={p.busy} autofocus={!MOBILE} />
      {#if p.error}<p class="error">{p.error}</p>{/if}
      {#if p.sync.kind === "signedOut" && !MOBILE}
          <p class="note">Sign in on the Settings page to keep this vault on all your PCs. You can do it later too.</p>
      {/if}
      <button class="btn primary" type="submit" disabled={!ready || p.busy}>
        {#if p.busy}<LoaderCircle size={15} class="spin" /> Creating…{:else}<KeyRound size={15} /> Create vault{/if}
      </button>
      {#if MOBILE}<p class="security-note"><LockKeyhole size={15} /><span>Encrypted on your phone before it syncs.<br />Only you can unlock your vault.</span></p>{/if}
    </form>
  {:else}
    <div class="intro">
      <span class="badge rescue"><LifeBuoy size={22} /></span>
      <h2>Save your recovery code</h2>
      <p>
        If you ever forget your master password, this code is the <strong>only</strong> way back in. It is shown only
        now; you can make a new one later in the vault's settings.
      </p>
    </div>
    <RecoveryCode {code} bind:saved />
    {#if p.hello.available}
      <label class="saved">
        <input type="checkbox" class="check" bind:checked={useHello} />
        {#if MOBILE}Also open it with {QUICK_UNLOCK} on this phone.{:else}Also open it with Windows Hello (PIN, fingerprint or face) on this PC.{/if}
      </label>
    {/if}
    <button class="btn primary" disabled={!saved} onclick={() => p.finishSetup(p.hello.available && useHello)}>
      <Check size={15} /> Open my vault
    </button>
  {/if}
</section>

<style>
  .setup { display: grid; gap: 18px; width: min(460px, 100%); margin: 12px auto 0; padding: 28px; }

  .intro { display: grid; justify-items: center; gap: 10px; text-align: center; }

  .badge { display: grid; place-items: center; width: 48px; height: 48px; border-radius: var(--radius-md); color: rgb(var(--accent-soft-rgb)); background: var(--tile-fill); box-shadow: var(--tile-shadow); }

  .badge.rescue { color: var(--warn); background: color-mix(in srgb, var(--warn) 14%, transparent); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--warn) 25%, transparent); }

  h2 { font-size: var(--fs-2xl); }

  .intro p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.55; }

  form { display: grid; gap: 12px; }

  .error { color: var(--danger); font-size: var(--fs-sm); }

  .note { color: var(--text-3); font-size: var(--fs-sm); }

  .btn.primary { height: 38px; margin-top: 4px; }

  .saved { display: flex; align-items: center; gap: 10px; color: var(--text-2); font-size: var(--fs-md); }

  .security-note { display: flex; align-items: flex-start; justify-content: center; gap: 8px; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.5; }
  .security-note :global(svg) { flex: none; margin-top: 2px; }
  .mobile { width: min(520px, 100%); margin: auto; padding: 28px 24px; gap: 28px; border-radius: var(--radius-xl); background: linear-gradient(155deg, rgb(255 255 255 / .055), transparent 50%), var(--bg-solid-panel); box-shadow: inset 0 1px 0 rgb(255 255 255 / .07), 0 22px 44px -26px #000; }
  .mobile .intro { justify-items: start; text-align: left; gap: 16px; }
  .mobile .badge { width: 56px; height: 56px; border-radius: var(--radius-md); }
  .mobile h2 { max-width: 340px; font-size: clamp(26px, 7vw, 32px); line-height: 1.18; letter-spacing: -.4px; }
  .mobile .intro p { font-size: var(--fs-lg); line-height: 1.6; }
  .mobile form { gap: 16px; }
  .mobile .btn.primary { min-height: 52px; margin-top: 6px; border-radius: var(--radius-md); font-family: var(--font-sans); font-size: var(--fs-lg); }
  .mobile .error { font-size: var(--fs-md); }
  .mobile .saved { font-size: var(--fs-lg); line-height: 1.5; }
  @media (max-width: 360px) { .mobile { padding: 24px 18px; gap: 22px; } }
</style>
