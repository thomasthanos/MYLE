// The account on the phone: only who is signed in. MYLE's settings are not synced here; the vault syncs through the Password Manager's own state.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { accountApi, type Profile, type Provider } from "../app/account/api";
import { passwords } from "../app/pages/password-manager/state.svelte";
import { confirm } from "../lib/confirm.svelte";
import { toast } from "../lib/toast.svelte";
import { shell } from "./shell.svelte";
import { errorMessage as message } from "../lib/errors";
const PROVIDER_NAMES: Record<Provider, string> = { discord: "Discord", google: "Google" };
/** In a plain browser (`npx vite --mode mobile`): a pretend account. */
const preview = !isTauri();
/* Android shows the sign-in page in a Custom Tab over the app; iOS in a sheet that answers by itself. */
const android = /Android/i.test(navigator.userAgent);
/** Back in the app this long without the page coming back: it was closed. */
const CLOSED_AFTER_MS = 1500;
const previewProfile: Profile = { id: "preview", name: "Thomas", email: "thomas@example.com", avatarUrl: null, provider: "discord" };
class MobileAccount {
  #authEpoch = 0;
  #initializing: Promise<void> | null = null;
  profile = $state<Profile | null>(null);
  loaded = $state(false);
  /** The provider whose browser sign-in is being waited for. */
  signingIn = $state<Provider | null>(null);
  signingOut = $state(false);
  /** Tells the shell to return to the welcome screen after local cleanup. */
  resetVersion = $state(0);
  init() {
    return this.#initializing ??= this.#init();
  }
  async #init() {
    const epoch = this.#authEpoch;
    if (preview) {
      this.profile = new URLSearchParams(location.search).has("signed-out") ? null : previewProfile;
      this.loaded = true;
      return;
    }
    // The browser's return started the app again: the sign-in finished without anyone waiting for it.
    await listen<Profile>("account-signed-in", (event) => void this.#signedIn(event.payload, null)).catch(() => {});
    // Signed out without anyone here asking for it: this phone was taken off the vault from another device.
    await listen("account-signed-out", () => {
      if (this.signingOut) return;
      this.#authEpoch++;
      this.profile = this.signingIn = null;
      shell.settingsOpen = false;
      this.resetVersion++;
    }).catch(() => {});
    const profile = await accountApi.profile().catch(() => null);
    if (epoch === this.#authEpoch) this.profile = profile;
    this.loaded = true;
  }
  async signIn(provider: Provider) {
    if (this.signingIn || this.signingOut) return;
    const epoch = ++this.#authEpoch;
    this.signingIn = provider;
    try {
      const profile = preview ? await new Promise<Profile>((resolve) => setTimeout(() => resolve(previewProfile), 800)) : await accountApi.signIn(provider);
      if (epoch !== this.#authEpoch) return;
      await this.#signedIn(profile, provider);
    } catch (error) {
      if (epoch !== this.#authEpoch) return;
      const text = message(error);
      if (!/cancelled/i.test(text)) toast.error(`${PROVIDER_NAMES[provider]} sign-in failed: ${text}`);
    } finally {
      if (epoch === this.#authEpoch) this.signingIn = null;
    }
  }
  async #signedIn(profile: Profile, provider: Provider | null) {
    if (this.signingOut) return;
    if (provider === null && !preview) {
      // A new explicit attempt owns its reply; an older unobserved return
      // must not invalidate it while its browser is still open.
      if (this.signingIn) return;
      const epoch = this.#authEpoch;
      const saved = await accountApi.profile().catch(() => null);
      if (epoch !== this.#authEpoch || this.signingOut || saved?.id !== profile.id) return;
      this.#authEpoch++;
    }
    this.profile = profile;
    this.signingIn = null;
    const how = provider ? ` with ${PROVIDER_NAMES[provider]}` : "";
    toast.success(`Signed in${how} as ${profile.name ?? profile.email ?? "you"}.`);
    // Brings the account's vault here, or sends this phone's up.
    await passwords.syncNow();
  }
  async cancelSignIn(epoch = this.#authEpoch) {
    if (epoch !== this.#authEpoch || !this.signingIn) return;
    try {
      // A callback already being exchanged for a session must finish. The
      // native side alone knows whether the browser closed or came back.
      const cancelled = preview || await invoke<boolean>("account_cancel_sign_in");
      if (!cancelled || epoch !== this.#authEpoch) return;
      this.#authEpoch++;
      this.signingIn = null;
    } catch (error) {
      if (epoch === this.#authEpoch) toast.error(`Could not cancel sign-in: ${message(error)}`);
    }
  }
  /* The app is in front again. On Android, back from the sign-in tab with no answer means the user closed it: the sign-in ends as cancelled. */
  resumed() {
    if (!android || !this.signingIn) return;
    const epoch = this.#authEpoch;
    setTimeout(() => {
      if (this.signingIn && epoch === this.#authEpoch && document.visibilityState === "visible") void this.cancelSignIn(epoch);
    }, CLOSED_AFTER_MS);
  }
  async signOut() {
    if (this.signingOut) return;
    this.signingOut = true;
    try {
      const ok = await confirm({
        title: "Sign out and clear this phone?",
        message: "Removes this phone's vault, saved account, website icons and biometric unlock. Your synced vault stays in your account. Changes that have not synced will be lost.",
        confirmLabel: "Sign out & clear", danger: true,
      });
      if (!ok) return;
      this.#authEpoch++;
      await passwords.lock();
      if (!preview) await accountApi.signOut();
      passwords.resetLocal();
      try { localStorage.clear(); } catch { /* Storage may be unavailable. */ }
      try { sessionStorage.clear(); } catch { /* Storage may be unavailable. */ }
      this.profile = null;
      this.signingIn = null;
      shell.settingsOpen = false;
      this.resetVersion++;
      toast.info("Signed out. This phone's local data was cleared.");
    } catch (error) {
      toast.error(`Could not sign out: ${message(error)}`);
    } finally {
      this.signingOut = false;
    }
  }
}
export const account = new MobileAccount();
