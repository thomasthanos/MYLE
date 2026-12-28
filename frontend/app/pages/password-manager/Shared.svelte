<script lang="ts">
  /* The vaults the user shares: who is in each, inviting someone and comparing the words, and leaving. */
  import { onDestroy, onMount } from "svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Plus from "@lucide/svelte/icons/plus";
  import Users from "@lucide/svelte/icons/users";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type Invitation, type Joining } from "./api";
  import JoinShared from "./JoinShared.svelte";
  import SharedVault from "./SharedVault.svelte";
  import SixWords from "./SixWords.svelte";
  import SubScreen from "./SubScreen.svelte";
  import { passwords as p } from "./state.svelte";

  let invitations = $state<Invitation[]>([]);
  let naming = $state(false);
  let name = $state("");
  let joinOpen = $state(false);
  let working = $state(false);
  let error = $state<string | null>(null);
  const joinings = $derived(p.joinings.filter((joining) => joining.purpose.kind === "space"));

  async function look() {
    try {
      invitations = await api.invitations();
      error = null;
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  // While the user waits for the other side, here or there, it is asked now and then.
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    void p.loadShared();
    void look();
    timer = setInterval(() => {
      if (document.visibilityState !== "visible") return;
      if (invitations.some((invitation) => !invitation.answered)) void look();
      if (p.joinings.length) void p.syncNow();
    }, 5000);
  });
  onDestroy(() => clearInterval(timer));

  async function make() {
    if (working || !name.trim()) return;
    working = true;
    try {
      await api.spaceMake(name.trim());
      [naming, name] = [false, ""];
      await p.refresh();
    } catch (failure) {
      toast.error(errorMessage(failure));
    } finally {
      working = false;
    }
  }

  async function notTheSame(joining: Joining) {
    const sure = await confirm({
      title: "Other words on their screen?",
      message: `Then someone may have come between you. MYLE forgets this invitation. Tell ${joining.owner.name} not to go on with it, and ask for a new code, sent another way.`,
      confirmLabel: "Forget it",
      danger: true,
    });
    if (!sure) return;
    await api.joiningForget(joining.id).catch(() => {});
    await p.loadShared();
    void p.syncNow();
  }
</script>

<SubScreen title="Shared vaults" subtitle="Entries you have together with others. Encrypted for them alone: your account cannot read them.">
  {#snippet actions()}
    <button class="btn" onclick={() => (joinOpen = true)}><KeyRound size={15} /> I have a code</button>
    <button class="btn primary" onclick={() => (naming = true)}><Plus size={15} /> New shared vault</button>
  {/snippet}

  {#if error && (p.spaces.length || joinings.length)}
    <Banner tone="warn" title="The invitations could not be read">
      {error}
      {#snippet actions()}<button class="btn small" onclick={look}>Try again</button>{/snippet}
    </Banner>
  {/if}

  {#each joinings as joining (joining.id)}
    <section class="glass waiting">
      <h3><UserPlus size={16} aria-hidden="true" /> {joining.owner.name} shares “{joining.purpose.name}” with you</h3>
      <p>Their screen shows six words as well. If they are these, {joining.owner.name} says so there, and the vault opens here by itself.</p>
      <SixWords words={joining.words} />
      <button class="btn small" onclick={() => notTheSame(joining)}>They are not the same…</button>
    </section>
  {/each}

  {#each p.spaces as space (space.id)}
    <SharedVault {space} invitations={invitations.filter((invitation) => invitation.purpose.kind === "space" && invitation.purpose.id === space.id)} onchange={look} />
  {:else}
    {#if !joinings.length}
      <EmptyState icon={Users} title="Nothing shared yet">
        Make a vault for the Wi-Fi, the streaming account or the alarm code, and invite your family or your team. Your own vault stays yours alone.
      </EmptyState>
    {/if}
  {/each}

  {#if p.spaces.length}
    <p class="hint">Your account sees who shares a vault with whom and how many entries it has, never what is in it. Anyone in a vault can copy what they see: what they have seen, they keep, also after they leave.</p>
  {/if}
</SubScreen>

{#if naming}
  <Dialog title="New shared vault" icon={Users} busy={working} onsubmit={make} onclose={() => (naming = false)}>
    <label class="field"><span>Name</span><input class="input" bind:value={name} maxlength="60" placeholder="Family, Flat, Team…" data-autofocus /></label>
    <p class="hint">Only the people in it see its name. You invite them next.</p>
    {#snippet actions()}
      <button type="button" class="btn" disabled={working} onclick={() => (naming = false)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={working || !name.trim()}>Make it</button>
    {/snippet}
  </Dialog>
{/if}
{#if joinOpen}<JoinShared onclose={() => (joinOpen = false)} />{/if}

<style>
  .waiting { display: grid; gap: 12px; justify-items: start; padding: 18px; }

  .waiting > :global(ol) { width: 100%; }

  h3 { display: flex; align-items: center; gap: 8px; margin: 0; font-size: var(--fs-lg); }

  p { margin: 0; color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .hint { padding-left: 4px; color: var(--text-3); font-size: var(--fs-sm); }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }
</style>
