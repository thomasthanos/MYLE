<script lang="ts">
  /* An SSH key for the vault: a new one, or one the user has. Its private half is made and read in Rust; it comes here only as the text the user pastes. */
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import SquareTerminal from "@lucide/svelte/icons/square-terminal";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { NEEDS_PASSPHRASE, passwordsApi as api } from "./api";
  import { passwords as p } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let mode = $state<"make" | "import">("make");
  let title = $state("");
  let comment = $state("");
  let text = $state("");
  let passphrase = $state("");
  let locked = $state(false);
  let working = $state(false);
  let error = $state<string | null>(null);
  let input = $state<HTMLInputElement>();

  const ready = $derived(!!title.trim() && (mode === "make" || (!!text.trim() && (!locked || !!passphrase))));

  async function choose(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (!file) return;
    if (file.size > 100_000) {
      error = "That is not an SSH key: it is too large.";
      return;
    }
    text = await file.text();
    title ||= file.name.replace(/\.(?:pem|key|txt)$/i, "");
    [locked, error] = [false, null];
  }

  async function submit() {
    if (working || !ready) return;
    working = true;
    error = null;
    try {
      const id = mode === "make" ? await api.sshMake(title, comment) : await api.sshImport(title, text, passphrase);
      text = passphrase = "";
      await p.refresh();
      void p.syncNow();
      onclose();
      await p.show({ kind: "view", id });
      if (mode === "import") toast.success({ title: "The key is in your vault", detail: "You can delete its file now, once you see that it works." });
    } catch (failure) {
      if (errorMessage(failure) === NEEDS_PASSPHRASE) locked = true;
      else error = errorMessage(failure);
    } finally {
      working = false;
    }
  }
</script>

<Dialog title="SSH key" icon={SquareTerminal} width={460} busy={working} onsubmit={submit} {onclose}>
  <div class="mode" role="radiogroup" aria-label="Which key">
    <button type="button" role="radio" aria-checked={mode === "make"} class:active={mode === "make"} onclick={() => ((mode = "make"), (error = null))}>Make a new one</button>
    <button type="button" role="radio" aria-checked={mode === "import"} class:active={mode === "import"} onclick={() => ((mode = "import"), (error = null))}>Use one I have</button>
  </div>
  <label class="field"><span>Name</span><input class="input" bind:value={title} maxlength="200" placeholder="GitHub, my server…" data-autofocus /></label>
  {#if mode === "make"}
    <label class="field"><span>Comment <small>(optional)</small></span><input class="input" bind:value={comment} maxlength="200" placeholder="you@example.com" /></label>
    <p>An Ed25519 key, which GitHub, GitLab and every current server take. You give them its public half; the private one never leaves your vault.</p>
  {:else}
    <label class="field">
      <span>The private key</span>
      <textarea class="input mono" rows="5" bind:value={text} oninput={() => (locked = false)} spellcheck="false" autocomplete="off" placeholder="-----BEGIN OPENSSH PRIVATE KEY-----" data-sensitive></textarea>
    </label>
    <button type="button" class="btn small file" onclick={() => input?.click()}>Choose its file…</button>
    <input bind:this={input} type="file" hidden onchange={choose} />
    {#if locked}
      <label class="field"><span>Its passphrase</span><input class="input" type="password" bind:value={passphrase} autocomplete="off" /><small>Asked for once: from now on your vault locks it.</small></label>
    {/if}
  {/if}
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}
    <button type="button" class="btn" disabled={working} onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={working || !ready}>{#if working}<LoaderCircle size={14} class="spin" />{/if} {mode === "make" ? "Make the key" : "Add the key"}</button>
  {/snippet}
</Dialog>

<style>
  p { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.5; }

  .mode { display: grid; grid-template-columns: 1fr 1fr; gap: 3px; padding: 3px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  .mode button { height: 30px; border-radius: var(--radius-xs); color: var(--text-2); font-size: var(--fs-sm); font-weight: 600; }

  .mode button.active { background: rgb(var(--accent-rgb) / 0.2); color: var(--text-1); box-shadow: inset 0 0 0 1px rgb(var(--accent-rgb) / 0.35); }

  .field { display: grid; gap: 6px; min-width: 0; color: var(--text-2); font-size: var(--fs-sm); }

  .field small { color: var(--text-3); font-size: inherit; }

  textarea { resize: vertical; min-height: 90px; font-family: var(--font-mono); font-size: var(--fs-sm); }

  .file { justify-self: start; }
</style>
