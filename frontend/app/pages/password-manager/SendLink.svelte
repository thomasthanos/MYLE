<script lang="ts">
  /* Sends an entry, or a text of its own, by a link that opens a few times and is then gone. MYLE encrypts it and copies the link; neither comes to this page. */
  import { onMount } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Send from "@lucide/svelte/icons/send";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { passwordsApi as api, NOT_CONFIRMED, type SentLink } from "./api";
  import { inOrder, isLogin, labelOf } from "./kinds";
  import { lastsText, opensText } from "./sending";
  import { passwords as p, spanOf } from "./state.svelte";

  /** `id`: the entry it is from; null for a text. */
  let { id = null, onclose }: { id?: string | null; onclose: () => void } = $props();

  const entry = $derived(id === null ? null : p.entry(id));
  /** What an entry has to send, and what goes without being asked. A 2FA key never does: whoever has it can sign in for ever. */
  const offered = $derived.by(() => {
    if (!entry) return [];
    const login = isLogin(entry);
    return [
      { field: "username", name: "User name", has: login && !!entry.username, usual: true },
      { field: "password", name: "Password", has: login && entry.hasPassword, usual: true },
      { field: "website", name: "Website", has: entry.urls.length > 0, usual: login },
      ...inOrder(entry).map((field) => ({ field: field.id, name: labelOf(field), has: field.hidden || !!field.value, usual: !login && !["card.cvv", "card.pin", "sshKey.private"].includes(field.id) })),
      { field: "notes", name: entry.kind === "note" ? "Note" : "Notes", has: entry.notes !== "", usual: entry.kind === "note" },
    ].filter((part) => part.has);
  });
  let chosen = $state<Record<string, boolean>>({});
  let title = $state("");
  let text = $state("");
  let opens = $state("1");
  let hours = $state("24");
  let password = $state("");
  let working = $state(false);
  let error = $state<string | null>(null);
  let sent = $state<SentLink | null>(null);
  let copied = $state(false);

  onMount(() => {
    chosen = Object.fromEntries(offered.map((part) => [part.field, part.usual]));
    title = entry?.title ?? "";
  });

  const parts = $derived(offered.filter((part) => chosen[part.field]).map(({ field, name }) => ({ field, name })));
  const ready = $derived(parts.length > 0 || !!text.trim());
  const opensChoices = ["1", "2", "3", "5", "10"].map((value) => ({ value, label: value === "1" ? "Once" : `${value} times` }));
  const hoursChoices = [["1", "1 hour"], ["24", "1 day"], ["72", "3 days"], ["168", "7 days"]].map(([value, label]) => ({ value, label }));

  async function submit() {
    if (working || !ready || sent) return;
    working = true;
    error = null;
    try {
      sent = await api.shareSend({ id, title: title.trim(), parts, text, opens: Number(opens), hours: Number(hours), password });
      password = text = "";
    } catch (failure) {
      // Their own choice, when they did not confirm it is them.
      if (errorMessage(failure) !== NOT_CONFIRMED) error = errorMessage(failure);
    } finally {
      working = false;
    }
  }

  async function copyAgain() {
    if (!sent) return;
    try {
      await api.shareCopy(sent.id);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch (failure) {
      error = errorMessage(failure);
    }
  }

  async function seeAll() {
    if (await p.show({ kind: "none" }, "sent")) onclose();
  }
</script>

<Dialog title={sent ? "The link is ready" : entry ? `Send “${entry.title}”` : "Send a text"} icon={Send} width={460} busy={working} onsubmit={submit} {onclose}>
  {#if sent}
    <p class="ready"><Check size={18} aria-hidden="true" /> <span>It is on your clipboard, which clears in {spanOf(p.clipboardSeconds)}. Paste it where you want to send it.</span></p>
    <p>It opens {opensText(sent.opensLeft)}, and lasts {lastsText(sent)}.{#if sent.password} Tell them the password another way, not next to the link.{/if}</p>
  {:else}
    {#if entry}
      <fieldset>
        <legend>What to send</legend>
        {#each offered as part (part.field)}
          <label class="part"><input type="checkbox" bind:checked={chosen[part.field]} /> <span>{part.name}</span></label>
        {/each}
      </fieldset>
    {:else}
      <label class="field"><span>What it is <small>(optional)</small></span><input class="input" bind:value={title} maxlength="200" placeholder="Alarm code" /></label>
    {/if}
    <label class="field">
      <span>{#if entry}A word with it <small>(optional)</small>{:else}The text{/if}</span>
      <textarea class="input" rows={entry ? 2 : 5} bind:value={text} maxlength="20000" data-autofocus={entry ? undefined : ""}></textarea>
    </label>
    <div class="limits">
      <div class="field"><span>It opens</span><Select ariaLabel="How many times it opens" fullWidth options={opensChoices} bind:value={opens} /></div>
      <div class="field"><span>It lasts</span><Select ariaLabel="How long it lasts" fullWidth options={hoursChoices} bind:value={hours} /></div>
    </div>
    <label class="field">
      <span>A password for it <small>(optional)</small></span>
      <input class="input" bind:value={password} maxlength="200" autocomplete="off" spellcheck="false" placeholder="Asked for on the page" />
    </label>
    <p class="how">Encrypted on this device. Only the link opens it: your account and the website cannot. Whoever has the link can read it, so send it to one person.</p>
  {/if}
  {#if error}<Banner tone="bad">{error}</Banner>{/if}

  {#snippet actions()}
    {#if sent}
      <button type="button" class="btn" onclick={seeAll}>All my links</button>
      <button type="button" class="btn" onclick={copyAgain}>{#if copied}<Check size={14} /> Copied{:else}<Copy size={14} /> Copy again{/if}</button>
      <button type="button" class="btn primary" onclick={onclose}>Done</button>
    {:else}
      <button type="button" class="btn" disabled={working} onclick={onclose}>Cancel</button>
      <button type="submit" class="btn primary" disabled={working || !ready}>{#if working}<LoaderCircle size={14} class="spin" />{/if} Copy the link</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .how { color: var(--text-3); font-size: var(--fs-sm); }

  .ready { display: flex; gap: 10px; color: var(--text-1); }

  .ready :global(svg) { flex: none; margin-top: 2px; color: var(--ok); }

  fieldset { display: grid; margin: 0; padding: 5px; border: 0; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  legend { float: left; width: 100%; padding: 5px 9px 4px; color: var(--text-3); font-size: var(--fs-sm); }

  .part { display: flex; align-items: center; gap: 10px; min-height: 34px; padding: 0 9px; border-radius: var(--radius-xs); cursor: pointer; }

  .part:hover { background: rgb(255 255 255 / 0.05); }

  .part span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .limits { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }

  .field { display: grid; gap: 6px; min-width: 0; color: var(--text-2); font-size: var(--fs-sm); }

  .field small { color: var(--text-3); font-size: inherit; }

  textarea { resize: vertical; min-height: 60px; }
</style>
