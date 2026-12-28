<script lang="ts">
  /* Emergency access: whom the user trusts with their passwords, and whose they may ask for. */
  import { onDestroy, onMount } from "svelte";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import ShieldQuestionMark from "@lucide/svelte/icons/shield-question-mark";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { ago } from "../../../lib/format";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type EmergencyAccess, type Invitation, type Opened } from "./api";
  import EmergencyCopy from "./EmergencyCopy.svelte";
  import InvitationItem from "./InvitationItem.svelte";
  import JoinShared from "./JoinShared.svelte";
  import PasswordInput from "./PasswordInput.svelte";
  import { DAYS, daysText, stateOf, whenText } from "./shared";
  import SixWords from "./SixWords.svelte";
  import SubScreen from "./SubScreen.svelte";
  import { passwords as p } from "./state.svelte";

  let all = $state<EmergencyAccess[] | null>(null);
  let signedOut = $state(false);
  /** Whether the account can write the emails; null: not known. */
  let ready = $state<boolean | null>(null);
  let invitations = $state<Invitation[]>([]);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let inviting = $state(false);
  let joinOpen = $state(false);
  let days = $state(7);
  let opened = $state<{ name: string; copy: Opened } | null>(null);
  const mine = $derived((all ?? []).filter((access) => access.mine));
  const theirs = $derived((all ?? []).filter((access) => !access.mine));
  const joinings = $derived(p.joinings.filter((joining) => joining.purpose.kind === "emergency"));

  async function look() {
    try {
      const [list, made] = await Promise.all([api.emergency(), api.invitations()]);
      signedOut = list === null;
      all = list ?? [];
      p.hasContacts = all.some((access) => access.mine);
      invitations = made.filter((invitation) => invitation.purpose.kind === "emergency");
      error = null;
    } catch (failure) {
      error = errorMessage(failure);
    }
  }
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    void p.loadShared();
    void look();
    void api.emergencyReady().then((is) => (ready = is)).catch(() => {});
    timer = setInterval(() => {
      if (document.visibilityState !== "visible") return;
      if (joinings.length) void p.syncNow().then(look);
      else if (invitations.some((invitation) => !invitation.answered)) void look();
    }, 5000);
  });
  onDestroy(() => {
    clearInterval(timer);
    void api.emergencyClose().catch(() => {});
  });
  // A request that came or went while this is open.
  $effect(() => {
    void p.requests;
    void look();
  });

  async function run(work: () => Promise<unknown>, done?: string): Promise<boolean> {
    if (busy) return false;
    busy = true;
    try {
      await work();
      if (done) toast.success(done);
      return true;
    } catch (failure) {
      toast.error(errorMessage(failure));
      return false;
    } finally {
      busy = false;
      await look();
      void p.syncNow();
    }
  }

  async function letIn(access: EmergencyAccess) {
    const sure = await confirm({ title: `Let ${access.name} see your passwords now?`, message: "They see the copy of today at once, without waiting. You can close it again, but what they have seen they know.", confirmLabel: "Let them in", danger: true });
    if (sure) await run(() => api.emergencyAnswer(access.id, true), `${access.name} can see your passwords now.`);
  }

  async function remove(access: EmergencyAccess) {
    const sure = await confirm(access.mine
      ? { title: `Remove ${access.name}?`, message: "They can no longer ask for your passwords, and the copy kept for them is deleted.", confirmLabel: "Remove", danger: true }
      : { title: `Stop being ${access.name}'s contact?`, message: "You can no longer ask for their passwords. To be one again you need a new invitation.", confirmLabel: "Stop", danger: true });
    if (sure) await run(() => api.emergencyEnd(access.id));
  }

  async function ask(access: EmergencyAccess) {
    const sure = await confirm({ title: `Ask for ${access.name}'s passwords?`, message: `They get an email and a message in MYLE now, and have ${daysText(access.days)} to say no. If they do not, you can see their passwords after that.`, confirmLabel: "Ask", danger: true });
    if (sure) await run(() => api.emergencyAsk(access.id), `${access.name} was told. It opens in ${daysText(access.days)}, unless they say no.`);
  }

  const open = (access: EmergencyAccess) => run(async () => (opened = { name: access.name, copy: await api.emergencyOpen(access.id) }));

  /** The words are the same: whoever answered gets in once it is sure that the user says so. */
  let letting = $state<Invitation | null>(null);
  let master = $state("");
  let wrong = $state<string | null>(null);
  const forget = () => ([letting, master, wrong] = [null, "", null]);
  async function choose() {
    if (busy || !letting?.answered || !master) return;
    busy = true;
    wrong = null;
    try {
      await api.emergencyConfirm(letting.id, letting.answered.words, master);
      toast.success(`${letting.answered.name} is your emergency contact now.`);
      forget();
      await look();
      void p.syncNow();
    } catch (failure) {
      wrong = errorMessage(failure);
    } finally {
      master = "";
      busy = false;
    }
  }

  async function invite() {
    if (await run(async () => void (invitations = [await api.emergencyInvite(days), ...invitations]))) inviting = false;
  }
</script>

{#if opened}
  <EmergencyCopy name={opened.name} copy={opened.copy} onclose={() => ((opened = null), void api.emergencyClose().catch(() => {}))} />
{:else}
  <SubScreen title="Emergency access" subtitle="If something happens to you, someone you trust can ask for your passwords. You have days to say no.">
    {#snippet actions()}
      <button class="btn" onclick={() => (joinOpen = true)}><KeyRound size={15} /> I have a code</button>
      <button class="btn primary" disabled={ready === false || signedOut} onclick={() => (inviting = true)}><UserPlus size={15} /> Add a contact</button>
    {/snippet}

    {#if error}
      <Banner tone="warn" title="It could not be read">
        {error}
        {#snippet actions()}<button class="btn small" onclick={look}>Try again</button>{/snippet}
      </Banner>
    {:else if signedOut}
      <Banner title="Sign in first">Your account carries this from one person to the other, encrypted.</Banner>
    {:else if ready === false}
      <Banner tone="warn" title="Emails are not set up in your account yet">Whoever asks for your passwords must not get in without you being told, so nobody can ask until your account can write to you.</Banner>
    {/if}

    {#each joinings as joining (joining.id)}
      <section class="glass block">
        <h3><UserPlus size={16} aria-hidden="true" /> {joining.owner.name} wants you as an emergency contact</h3>
        <p>Their screen shows six words as well. If they are these, {joining.owner.name} says so there.</p>
        <SixWords words={joining.words} />
      </section>
    {/each}

    {#if !all && !error}
      <Skeleton shape="list" label="Reading who can ask" />
    {:else if all && !all.length && !invitations.length && !joinings.length && !signedOut}
      <EmptyState icon={LifeBuoy} title="Nobody can ask for your passwords">
        Add someone you trust with everything. They see nothing now, and nothing later without you being told first.
      </EmptyState>
    {/if}

    {#if mine.length || invitations.length}
      <section class="glass block">
        <h3>Who can ask for yours</h3>
        {#each mine as access (access.id)}
          {@const state = stateOf(access)}
          <div class="person">
            <span class="text">
              <strong>{access.name}</strong>
              <small>
                {#if state === "open"}Can see your passwords now
                {:else if state === "asked"}Asked for your passwords. Sees them from {whenText(access.opensAt)}, unless you say no
                {:else}Waits {daysText(access.days)} after asking · {access.copyAt ? `copy from ${ago(Date.parse(access.copyAt) / 1000)}` : "no copy yet"}{/if}
              </small>
            </span>
            {#if state === "ready"}
              <select class="input" aria-label="How long {access.name} waits" value={access.days} disabled={busy} onchange={(event) => { const to = Number(event.currentTarget.value); void run(() => api.emergencyDays(access.id, to)); }}>
                {#each [...new Set([...DAYS, access.days])].sort((a, b) => a - b) as count (count)}<option value={count}>{daysText(count)}</option>{/each}
              </select>
            {:else}
              <button class="btn danger" disabled={busy} onclick={() => run(() => api.emergencyAnswer(access.id, false), state === "open" ? "It is closed again." : `You said no. ${access.name} sees nothing.`)}>{state === "open" ? "Close it" : "Say no"}</button>
              {#if state === "asked"}<button class="btn" disabled={busy} onclick={() => letIn(access)}>Let them in now…</button>{/if}
            {/if}
            <button class="icon-btn" title="Remove" aria-label="Remove {access.name}" disabled={busy} onclick={() => remove(access)}><X size={16} /></button>
          </div>
        {/each}
        {#each invitations as invitation (invitation.id)}
          <InvitationItem {invitation} about="Waits {daysText(invitation.purpose.days)} after asking" {busy} onyes={() => (letting = invitation)} yes="make them my contact" onno={() => run(() => api.invitationCancel(invitation.id))} />
        {/each}
        <p class="hint">They get a copy of what is in your own vault: passwords, 2FA codes, cards and notes. Not in it: passkeys, private SSH keys, files, shared vaults, and what you leave out while editing it. </p>
        <p class="hint">Your account cannot read the copy. It keeps it back until the time is up, so choose someone you trust: together with whoever runs the account, they would not have to wait.</p>
      </section>
    {/if}

    {#if theirs.length}
      <section class="glass block">
        <h3>Whose you can ask for</h3>
        {#each theirs as access (access.id)}
          {@const state = stateOf(access)}
          <div class="person">
            <span class="text">
              <strong>{access.name}</strong>
              <small>
                {#if state === "open"}You can see their passwords
                {:else if state === "asked"}You asked. It opens {whenText(access.opensAt)}, unless they say no
                {:else}They have {daysText(access.days)} to say no when you ask{/if}
              </small>
            </span>
            {#if state === "open"}<button class="btn primary" disabled={busy} onclick={() => open(access)}>{#if busy}<LoaderCircle size={14} class="spin" />{/if} Look at them</button>
            {:else if state === "ready"}<button class="btn" disabled={busy} onclick={() => ask(access)}>Ask for access…</button>{/if}
            <button class="icon-btn" title="Stop being their contact" aria-label="Stop being {access.name}'s contact" disabled={busy} onclick={() => remove(access)}><X size={16} /></button>
          </div>
        {/each}
      </section>
    {/if}
  </SubScreen>
{/if}

{#if inviting}
  <Dialog title="Add an emergency contact" icon={LifeBuoy} {busy} onsubmit={invite} onclose={() => (inviting = false)}>
    <label class="field">
      <span>When they ask, you have this long to say no</span>
      <select class="input" bind:value={days} data-autofocus>{#each DAYS as count (count)}<option value={count}>{daysText(count)}</option>{/each}</select>
    </label>
    <p>Long enough to see an email on a holiday, short enough to help. You get a code to send them, and then both of you compare six words.</p>
    {#snippet actions()}
      <button type="button" class="btn" disabled={busy} onclick={() => (inviting = false)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={busy}>Make a code</button>
    {/snippet}
  </Dialog>
{/if}
{#if letting?.answered}
  <Dialog title="Confirm it is you" icon={ShieldQuestionMark} width={420} {busy} onsubmit={choose} onclose={forget}>
    <p>{letting.answered.name} will be able to ask for everything in your vault. Your master password says that it is you who chose them.</p>
    <PasswordInput bind:value={master} label="Master password" alone data-autofocus autocomplete="current-password" disabled={busy} />
    {#if wrong}<Banner tone="bad">{wrong}</Banner>{/if}
    {#snippet actions()}
      <button type="button" class="btn" disabled={busy} onclick={forget}>Cancel</button>
      <button type="submit" class="btn primary" disabled={busy || !master}>Make them my contact</button>
    {/snippet}
  </Dialog>
{/if}
{#if joinOpen}<JoinShared onclose={() => (joinOpen = false)} />{/if}

<style>
  .block { display: grid; gap: 10px; padding: 16px; }

  h3 { display: flex; align-items: center; gap: 8px; margin: 0; font-size: var(--fs-lg); }

  p { margin: 0; color: var(--text-2); font-size: var(--fs-md); line-height: 1.5; }

  .hint { margin-top: 4px; color: var(--text-3); font-size: var(--fs-sm); }

  .person { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; min-height: 48px; }

  .text { display: grid; flex: 1 1 220px; gap: 1px; min-width: 0; }

  .text strong { overflow-wrap: anywhere; }

  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .person select { flex: none; width: auto; height: 34px; font-size: var(--fs-sm); }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }

  /* The name keeps its cross; what can be done goes below. */
  @media (max-width: 620px) {
    .text { flex-basis: calc(100% - 60px); }

    .person > :is(.btn, select) { order: 1; }
  }
</style>
