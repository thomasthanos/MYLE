<script lang="ts">
  /* The application at Discord that MYLE connects as. Discord lets a program change volumes and mute only as an application of the user's own. */
  import { invoke } from "@tauri-apps/api/core";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import MessageCircle from "@lucide/svelte/icons/message-circle";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";

  let { onclose }: { onclose: () => void } = $props();

  let application = $state("");
  let secret = $state("");
  let working = $state(false);
  let error = $state("");
  const ready = $derived(!!application.trim() && !!secret.trim());

  async function submit() {
    if (working || !ready) return;
    working = true;
    error = "";
    try {
      await invoke("touch_dashboard_discord_connect", { application, secret });
      application = secret = "";
      onclose();
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      working = false;
    }
  }
</script>

<Dialog title="Connect Discord" icon={MessageCircle} width={480} busy={working} onsubmit={submit} {onclose}>
  <ol>
    <li>On Discord's page for developers, press "New Application". Any name will do. <button type="button" class="btn small" onclick={() => void openUrl("https://discord.com/developers/applications")}><ExternalLink size={14} /> Open the page</button></li>
    <li>Under "OAuth2", add <code>https://localhost</code> to the redirects and save.</li>
    <li>Copy these two from there.</li>
  </ol>
  <label class="field"><span>Application ID, or Client ID</span><input class="input mono" bind:value={application} inputmode="numeric" autocomplete="off" spellcheck="false" data-autofocus /></label>
  <label class="field"><span>Client Secret</span><input class="input mono" type="password" bind:value={secret} autocomplete="off" spellcheck="false" data-sensitive /><small>Both stay on this PC, sealed by Windows for you alone.</small></label>
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}
    <button type="button" class="btn" disabled={working} onclick={onclose}>Cancel</button>
    <button type="submit" class="btn primary" disabled={working || !ready}>{#if working}<LoaderCircle size={14} class="spin" />{/if} Connect</button>
  {/snippet}
</Dialog>

<style>
  ol { display: grid; gap: 8px; margin: 0; padding-left: 1.3em; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.5; }

  li .btn { margin-left: 4px; vertical-align: middle; }

  .field { display: grid; gap: 6px; min-width: 0; color: var(--text-2); font-size: var(--fs-sm); }

  .field small { color: var(--text-3); font-size: inherit; }

  .mono { font-family: var(--font-mono); }
</style>
