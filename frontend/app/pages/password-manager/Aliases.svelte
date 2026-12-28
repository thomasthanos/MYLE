<script lang="ts">
  /* The user's own account with an email alias service: a new address for each website, that forwards to theirs. */
  import { onMount } from "svelte";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import AtSign from "@lucide/svelte/icons/at-sign";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import Banner from "../../../lib/components/Banner.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type AliasInfo, type AliasService } from "./api";
  import SubScreen from "./SubScreen.svelte";

  const SERVICES: { id: AliasService; name: string; about: string; keys: string }[] = [
    { id: "addy", name: "addy.io", about: "Addresses under a shared domain, or a name of your own.", keys: "https://app.addy.io/settings/api" },
    { id: "simplelogin", name: "SimpleLogin", about: "From Proton.", keys: "https://app.simplelogin.io/dashboard/api_key" },
  ];

  let info = $state<AliasInfo | null>(null);
  let loaded = $state(false);
  let service = $state<AliasService>("addy");
  let key = $state("");
  let working = $state(false);
  let error = $state<string | null>(null);
  const chosen = $derived(SERVICES.find((one) => one.id === (info?.service ?? service))!);

  onMount(async () => {
    info = await api.aliasInfo().catch(() => null);
    loaded = true;
  });

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    if (working || !key.trim()) return;
    working = true;
    error = null;
    try {
      info = await api.aliasConnect(service, key);
      key = "";
      toast.success(`${chosen.name} is set up.`);
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      working = false;
    }
  }

  async function useDomain(domain: string) {
    try {
      info = await api.aliasDomain(domain);
    } catch (failure) {
      toast.error(errorMessage(failure));
    }
  }

  async function forget() {
    const sure = await confirm({
      title: `Stop using ${chosen.name}?`,
      message: "Its key leaves your vault, on every device. The addresses you made keep working: they are at the service.",
      confirmLabel: "Stop using it",
    });
    if (!sure) return;
    try {
      await api.aliasForget();
      info = null;
    } catch (failure) {
      toast.error(errorMessage(failure));
    }
  }
</script>

<SubScreen title="Email aliases" subtitle="A new address for each website, that forwards to yours. One that gets spam is turned off by itself.">
  {#if !loaded}
    <span></span>
  {:else if info}
    <section class="glass">
      <div class="row">
        <span class="tile" aria-hidden="true"><AtSign size={17} strokeWidth={1.9} /></span>
        <span class="text"><strong>{chosen.name}</strong><small>Its key is in your vault, encrypted, and syncs with it. New addresses are made at its website.</small></span>
        <button class="btn" onclick={forget}>Stop using it…</button>
      </div>
      {#if info.domains.length > 1}
        <div class="row">
          <span class="text"><strong>Domain</strong><small>What comes after the @ of a new address.</small></span>
          <Select ariaLabel="Domain of new addresses" align="end" minWidth="200px" options={info.domains.map((domain) => ({ value: domain, label: domain }))} value={info.domain} onchange={useDomain} />
        </div>
      {/if}
    </section>
    <p class="hint">Make one from the generator, next to a login's user name, or in a sign-up form in your browser.</p>
  {:else}
    <form class="glass" onsubmit={connect}>
      <div class="services" role="radiogroup" aria-label="Service">
        {#each SERVICES as one (one.id)}
          <button type="button" role="radio" aria-checked={service === one.id} class:active={service === one.id} onclick={() => ((service = one.id), (error = null))}><strong>{one.name}</strong><small>{one.about}</small></button>
        {/each}
      </div>
      <label class="field"><span>Your API key</span><input class="input mono" type="password" bind:value={key} autocomplete="off" spellcheck="false" /></label>
      <p class="hint">You need an account there. <button type="button" class="link-btn" onclick={() => void openUrl(chosen.keys).catch(() => {})}>Make a key at {chosen.name} <ExternalLink size={12} /></button></p>
      {#if error}<Banner tone="bad">{error}</Banner>{/if}
      <div class="end"><button type="submit" class="btn primary" disabled={working || !key.trim()}>{#if working}<LoaderCircle size={14} class="spin" />{/if} Check it and use it</button></div>
    </form>
  {/if}
</SubScreen>

<style>
  section { display: grid; padding: 4px; }

  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 13px; min-width: 0; padding: 10px 12px 10px 10px; }

  .row + .row { border-top: 1px solid var(--line); }

  .tile { display: grid; place-items: center; flex: none; width: 34px; height: 34px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1 1 200px; gap: 1px; min-width: 0; }

  small,
  .hint { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; }

  form { display: grid; gap: 14px; padding: 16px; }

  .services { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 8px; }

  .services button { display: grid; gap: 2px; padding: 11px 13px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); text-align: left; }

  .services button.active { box-shadow: inset 0 0 0 1px rgb(var(--accent-rgb) / 0.55); background: rgb(var(--accent-rgb) / 0.14); }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }

  .end { display: flex; justify-content: flex-end; }

  .link-btn { display: inline-flex; align-items: center; gap: 4px; color: rgb(var(--accent-soft-rgb)); }

  .link-btn:hover { text-decoration: underline; }
</style>
