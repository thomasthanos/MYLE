<script lang="ts">
  /* The links that were sent: how each stands, its link once more, and ending it. */
  import { onMount } from "svelte";
  import Copy from "@lucide/svelte/icons/copy";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Send from "@lucide/svelte/icons/send";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type SentLink } from "./api";
  import SendLink from "./SendLink.svelte";
  import { isOver, standing } from "./sending";
  import { passwords as p, spanOf } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";

  let links = $state<SentLink[] | null>(null);
  let signedOut = $state(false);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let writing = $state(false);

  async function load() {
    loading = true;
    error = null;
    try {
      const list = await api.shares();
      signedOut = list === null;
      links = list;
    } catch (failure) {
      error = errorMessage(failure);
    } finally {
      loading = false;
    }
  }
  onMount(() => void load());

  async function copy(link: SentLink) {
    try {
      await api.shareCopy(link.id);
      toast.success(`The link is copied. The clipboard clears in ${spanOf(p.clipboardSeconds)}.`);
    } catch (failure) {
      toast.error(errorMessage(failure));
    }
  }

  async function end(link: SentLink) {
    const over = isOver(link);
    const sure = over || await confirm({
      title: `End “${link.title || "this link"}”?`,
      message: "From now on it opens nothing. What was opened already may have been saved or copied.",
      confirmLabel: "End it",
      danger: true,
    });
    if (!sure) return;
    try {
      await api.shareEnd(link.id);
      links = links?.filter((other) => other.id !== link.id) ?? null;
      if (!over) toast.success("The link is over.");
    } catch (failure) {
      toast.error(errorMessage(failure));
    }
  }
</script>

<SubScreen title="Sent by link" subtitle="Encrypted here, opened by whoever has the link, and gone after that.">
  {#snippet actions()}
    <button class="btn square" title="Look again" aria-label="Look again" disabled={loading} onclick={load}><RefreshCw size={15} /></button>
    <button class="btn" disabled={signedOut} onclick={() => (writing = true)}><MessageSquareText size={15} /> Send a text…</button>
  {/snippet}
  {#if error}
    <Banner tone="warn" title="Your links could not be read">
      {error}
      {#snippet actions()}<button class="btn small" onclick={load}>Try again</button>{/snippet}
    </Banner>
  {:else if loading && !links}
    <Skeleton shape="list" label="Reading your links" />
  {:else if signedOut}
    <EmptyState icon={Send} title="Sign in to send by link">Your account keeps what a link opens, encrypted, until it is over.</EmptyState>
  {:else if links && !links.length}
    <EmptyState icon={Send} title="Nothing sent yet">Open a login and choose Send, or send a text of your own. It opens as many times as you say, and then it is gone.</EmptyState>
  {:else if links}
    <ul class="glass">
      {#each links as link (link.id)}
        {@const over = isOver(link)}
        <li class:over>
          <span class="tile" aria-hidden="true">{#if link.password}<LockKeyhole size={17} strokeWidth={1.8} />{:else}<Send size={17} strokeWidth={1.8} />{/if}</span>
          <span class="text"><strong>{link.title || "A text"}</strong><small>{standing(link)}</small></span>
          {#if !over}<button class="icon-btn" title="Copy the link again" aria-label="Copy the link of {link.title || 'the text'} again" onclick={() => copy(link)}><Copy size={15} /></button>{/if}
          <button class="btn small" onclick={() => end(link)}>{over ? "Remove" : "End…"}</button>
        </li>
      {/each}
    </ul>
    <p class="hint">A link that is over leaves this list by itself after a week.</p>
  {/if}
</SubScreen>
{#if writing}<SendLink onclose={() => ((writing = false), void load())} />{/if}

<style>
  .square { width: var(--btn-h, 32px); padding: 0; }

  ul { display: grid; margin: 0; padding: 6px; list-style: none; }

  li { display: flex; align-items: center; gap: 12px; min-width: 0; padding: 10px; border-radius: var(--radius-sm); }

  .tile { display: grid; place-items: center; flex: none; width: 40px; height: 40px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .over .tile { opacity: 0.45; }

  .over strong { color: var(--text-2); }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { overflow: hidden; font-size: var(--fs-lg); text-overflow: ellipsis; white-space: nowrap; }

  small,
  .hint { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .hint { padding-left: 4px; }
</style>
