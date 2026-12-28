<script lang="ts">
  /* An invitation the user made: its code to send, then who answered and the words to compare. */
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import { confirm } from "../../../lib/confirm.svelte";
  import type { Invitation } from "./api";
  import SixWords from "./SixWords.svelte";
  import { passwords as p } from "./state.svelte";

  interface Props {
    invitation: Invitation;
    /** What it is to, in a word or two. */
    about: string;
    busy: boolean;
    /** The words are the same: whoever answered gets in. */
    onyes: () => unknown;
    /** What the button for that says after "The same:". */
    yes?: string;
    /** It is not wanted any more, or the words differ. */
    onno: () => unknown;
  }
  let { invitation, about, busy, onyes, yes = `let ${invitation.answered?.name} in`, onno }: Props = $props();

  async function refuse() {
    if (invitation.answered) {
      const sure = await confirm({ title: "The words are not the same?", message: "Then someone else has used the code. They get nothing: MYLE takes the invitation back. Send a new code another way.", confirmLabel: "Take it back", danger: true });
      if (!sure) return;
    }
    await onno();
  }
</script>

<div class="invitation">
  {#if invitation.answered}
    <span class="text"><strong>{invitation.answered.name} has answered</strong><small>Their screen shows six words. Call them, or stand next to each other: are they these?</small></span>
    <SixWords words={invitation.answered.words} />
    <span class="buttons">
      <button class="btn primary" disabled={busy} onclick={() => onyes()}><Check size={15} /> The same: {yes}</button>
      <button class="btn" disabled={busy} onclick={refuse}>Not the same…</button>
    </span>
  {:else}
    <span class="text"><strong>Waiting for someone to use this code</strong><small>{about} · works once, until {new Date(invitation.until * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</small></span>
    <code class="selectable" data-sensitive>{invitation.code}</code>
    <span class="buttons">
      <button class="btn" onclick={() => p.copyText(invitation.code)}>{#if p.copied === "text"}<Check size={15} />{:else}<Copy size={15} />{/if} Copy the code</button>
      <button class="btn" disabled={busy} onclick={refuse}>Take it back</button>
    </span>
  {/if}
</div>

<style>
  .invitation { display: grid; gap: 10px; margin-top: 6px; padding: 14px; border: 1px solid rgb(var(--accent-rgb) / 0.3); border-radius: var(--radius-md); background: rgb(var(--accent-rgb) / 0.06); }

  .text { display: grid; gap: 1px; }

  .text strong { overflow-wrap: anywhere; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  code { padding: 10px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); font-family: var(--font-mono); font-size: var(--fs-md); overflow-wrap: anywhere; }

  .buttons { display: flex; flex-wrap: wrap; gap: 8px; }
</style>
