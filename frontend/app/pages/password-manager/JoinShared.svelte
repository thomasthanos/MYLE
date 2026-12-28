<script lang="ts">
  /* Somebody sent the user an invitation's code: what it is to, and then the words both screens show. */
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { passwordsApi as api, type Joining, type Preview } from "./api";
  import SixWords from "./SixWords.svelte";
  import { inviteText } from "./shared";
  import { passwords as p } from "./state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let code = $state("");
  let preview = $state<Preview | null>(null);
  let joining = $state<Joining | null>(null);
  let working = $state(false);
  let error = $state<string | null>(null);

  async function submit() {
    if (joining) return onclose();
    if (working || !code.trim()) return;
    working = true;
    error = null;
    try {
      if (!preview) preview = await api.invitationLook(code.trim());
      else {
        joining = await api.invitationAccept(code.trim());
        void p.loadShared();
        void p.syncNow();
      }
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      working = false;
    }
  }
</script>

<Dialog title={joining ? "Compare the words" : "You were invited"} icon={UserPlus} width={480} busy={working} onsubmit={submit} {onclose}>
  {#if joining}
    <p>{joining.owner.name}'s MYLE shows six words now. Call them, or stand next to each other: are they these?</p>
    <SixWords words={joining.words} />
    <p class="quiet">Same words: nobody came between you. {joining.owner.name} says so in their MYLE, and it opens here by itself. Other words: do not go on, and ask for a new code.</p>
  {:else}
    <label class="field">
      <span>The code you were sent</span>
      <input class="input mono" bind:value={code} oninput={() => ([preview, error] = [null, null])} placeholder="MYLE-XXXXXXXXX-XXXXXXXXX-XXXXXXXXX" autocomplete="off" spellcheck="false" data-autofocus />
    </label>
    {#if preview}
      <Banner title={inviteText(preview).title}>{inviteText(preview).text}</Banner>
    {:else}
      <p class="quiet">Whoever invites you finds it in their MYLE. It works once, for two days.</p>
    {/if}
  {/if}
  {#if error}<Banner tone="bad">{error}</Banner>{/if}
  {#snippet actions()}
    {#if joining}
      <button type="submit" class="btn primary">Done</button>
    {:else}
      <button type="button" class="btn" disabled={working} onclick={onclose}>Cancel</button>
      <button type="submit" class="btn primary" disabled={working || !code.trim()}>{#if working}<LoaderCircle size={14} class="spin" />{/if} {preview ? "Accept" : "Look"}</button>
    {/if}
  {/snippet}
</Dialog>

<style>
  p { color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .quiet { color: var(--text-3); font-size: var(--fs-sm); }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }

  .mono { font-family: var(--font-mono); text-transform: uppercase; }

  .mono::placeholder { font-size: var(--fs-sm); }
</style>
