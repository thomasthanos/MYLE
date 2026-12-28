<script lang="ts">
  /* One shared vault: its members, its open invitations, and what its owner or a member can do with it. */
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import UserMinus from "@lucide/svelte/icons/user-minus";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import Users from "@lucide/svelte/icons/users";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { ago } from "../../../lib/format";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type Invitation, type SpaceInfo, type SpaceRole } from "./api";
  import { ROLES, roleLabel, seenBy, whoIsIn } from "./shared";
  import SixWords from "./SixWords.svelte";
  import { passwords as p, sayError } from "./state.svelte";

  let { space, invitations, onchange }: { space: SpaceInfo; invitations: Invitation[]; onchange: () => Promise<void> } = $props();

  let busy = $state(false);
  let inviting = $state(false);
  let role = $state<SpaceRole>("edit");
  let renaming = $state(false);
  let name = $state("");
  const owner = $derived(space.role === "owner");

  /** Runs one change, shows what came of it, and says when it did not work. */
  async function run(work: () => Promise<unknown>, done?: string): Promise<boolean> {
    if (busy) return false;
    busy = true;
    try {
      await work();
      if (done) toast.success(done);
      return true;
    } catch (error) {
      sayError(error);
      return false;
    } finally {
      busy = false;
      await p.refresh();
      await onchange();
      void p.syncNow();
    }
  }

  async function invite() {
    if (await run(() => api.spaceInvite(space.id, role))) inviting = false;
  }

  async function rename() {
    if (name.trim() && (await run(() => api.spaceRename(space.id, name.trim())))) renaming = false;
  }

  const letIn = (invitation: Invitation) => run(() => api.invitationConfirm(invitation.id, invitation.answered!.words), `${invitation.answered!.name} is in “${space.name}” now.`);

  async function refuse(invitation: Invitation) {
    if (invitation.answered) {
      const sure = await confirm({ title: "The words are not the same?", message: "Then someone else has used the code. They get nothing: MYLE takes the invitation back. Send a new code another way.", confirmLabel: "Take it back", danger: true });
      if (!sure) return;
    }
    await run(() => api.invitationCancel(invitation.id));
  }

  async function takeOut(member: SpaceInfo["members"][number]) {
    const seen = seenBy(p.entries, space.id).length;
    const sure = await confirm({
      title: `Take ${member.name} out of “${space.name}”?`,
      message: `They get nothing new from now on, and their MYLE deletes its copy. What they have seen they may still know${seen ? `: change the ${seen === 1 ? "password" : `${seen} passwords`} in it afterwards` : ""}.`,
      confirmLabel: "Take out",
      danger: true,
    });
    if (!sure || !(await run(() => api.memberOut(space.id, member.id)))) return;
    toast.success(
      { title: `${member.name} is out of “${space.name}”`, detail: seen ? `They had seen ${seen === 1 ? "1 password" : `${seen} passwords`}: change ${seen === 1 ? "it" : "them"} on the websites too.` : "The vault has a new key." },
      seen ? { label: "Show them", run: () => void p.show({ kind: "none" }).then((went) => went && (p.clearSearch(), (p.vault = space.id))) } : undefined,
    );
  }

  async function leave() {
    const others = space.members.length > 1;
    const what = `${space.entries} ${space.entries === 1 ? "entry" : "entries"}`;
    const sure = await confirm(
      owner && !space.gone
        ? { title: `End “${space.name}”?`, message: `${others ? "It ends for everyone in it. They keep the copy they have, and can take from it what they need. " : ""}Its ${what} are deleted from your account and your devices for good. Copy to your own vault first what you want to keep.`, confirmLabel: "End it", danger: true }
        : { title: `Leave “${space.name}”?`, message: `Its ${what} go from your devices. Copy to your own vault first what you need.${space.gone ? "" : " To come back you need a new invitation."}`, confirmLabel: "Leave", danger: true },
    );
    if (sure) await run(() => api.spaceLeave(space.id));
  }

  const copyAll = () => run(async () => {
    const ids = p.entries.filter((entry) => entry.vault === space.id).map((entry) => entry.id);
    const count = await p.moveVault(ids, null, true);
    if (count) toast.success(`${count === 1 ? "1 entry is" : `${count} entries are`} in your own vault too now.`);
  });
</script>

<section class="glass" aria-label="Shared vault {space.name}">
  <header>
    <span class="tile" aria-hidden="true"><Users size={18} strokeWidth={1.8} /></span>
    <span class="text">
      <strong>{space.name}</strong>
      <small>{whoIsIn(space)} · {space.entries} {space.entries === 1 ? "entry" : "entries"}{#if !owner} · {space.role === "edit" ? "you can change it" : "you can look"}{/if}</small>
    </span>
    {#if busy}<LoaderCircle size={16} class="spin" />{/if}
    <button class="btn small" onclick={() => void p.show({ kind: "none" }).then((went) => went && (p.clearSearch(), (p.vault = space.id)))}>Show its entries</button>
  </header>

  {#if space.gone}
    <Banner tone="warn" title="It is not shared with you any more">
      Your account no longer gives it, and nothing its owner signed says why. What you have stays to look at.
      {#snippet actions()}<button class="btn small" disabled={busy || !space.entries} onclick={copyAll}>Copy all to my vault</button>{/snippet}
    </Banner>
  {:else if space.trouble}
    <Banner tone="warn" title="It could not be synced">{space.trouble}</Banner>
  {/if}

  <ul>
    {#each space.members as member (member.id)}
      <li>
        <span class="text"><strong>{member.name}{#if member.you}<span class="you">You</span>{/if}</strong><small>{roleLabel(member.role)} · since {ago(member.since)}</small></span>
        {#if owner && !member.you && !space.gone}
          <select class="input" aria-label="What {member.name} may do" value={member.role} disabled={busy} onchange={(event) => { const to = event.currentTarget.value as SpaceRole; void run(() => api.memberRole(space.id, member.id, to)); }}>
            {#each ROLES as each (each.value)}<option value={each.value}>{each.label}</option>{/each}
          </select>
          <button class="icon-btn" title="Take out" aria-label="Take {member.name} out" disabled={busy} onclick={() => takeOut(member)}><UserMinus size={16} /></button>
        {/if}
      </li>
    {/each}
    {#each invitations as invitation (invitation.id)}
      <li class="invitation">
        {#if invitation.answered}
          <span class="text"><strong>{invitation.answered.name} has answered</strong><small>Their screen shows six words. Call them, or stand next to each other: are they these?</small></span>
          <SixWords words={invitation.answered.words} />
          <span class="buttons">
            <button class="btn primary" disabled={busy} onclick={() => letIn(invitation)}><Check size={15} /> The same: let {invitation.answered.name} in</button>
            <button class="btn" disabled={busy} onclick={() => refuse(invitation)}>Not the same…</button>
          </span>
        {:else}
          <span class="text"><strong>Waiting for someone to use this code</strong><small>{ROLES.find((each) => each.value === invitation.purpose.role)?.label ?? "Can look"} · works once, until {new Date(invitation.until * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</small></span>
          <code class="selectable" data-sensitive>{invitation.code}</code>
          <span class="buttons">
            <button class="btn" onclick={() => p.copyText(invitation.code)}>{#if p.copied === "text"}<Check size={15} />{:else}<Copy size={15} />{/if} Copy the code</button>
            <button class="btn" disabled={busy} onclick={() => refuse(invitation)}>Take it back</button>
          </span>
        {/if}
      </li>
    {/each}
  </ul>

  <footer>
    {#if owner && !space.gone}
      <button class="btn small" disabled={busy} onclick={() => (inviting = true)}><UserPlus size={14} /> Invite…</button>
      <button class="btn small" disabled={busy} onclick={() => ((name = space.name), (renaming = true))}>Rename…</button>
    {/if}
    <button class="btn small" disabled={busy} onclick={leave}>{owner && !space.gone ? "End it…" : space.gone ? "Remove it…" : "Leave…"}</button>
  </footer>
</section>

{#if inviting}
  <Dialog title="Invite to “{space.name}”" icon={UserPlus} {busy} onsubmit={invite} onclose={() => (inviting = false)}>
    <div class="roles" role="radiogroup" aria-label="What they may do">
      {#each ROLES as each (each.value)}
        <label class:active={role === each.value}><input type="radio" name="role" value={each.value} bind:group={role} /><span><strong>{each.label}</strong><small>{each.about}</small></span></label>
      {/each}
    </div>
    <p>You get a code to send them. When they have used it, both of you see six words to compare; only then do they get in.</p>
    {#snippet actions()}
      <button type="button" class="btn" disabled={busy} onclick={() => (inviting = false)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={busy}>Make a code</button>
    {/snippet}
  </Dialog>
{/if}
{#if renaming}
  <Dialog title="Rename the shared vault" icon={Users} {busy} onsubmit={rename} onclose={() => (renaming = false)}>
    <label class="field"><span>Name</span><input class="input" bind:value={name} maxlength="60" data-autofocus /></label>
    {#snippet actions()}
      <button type="button" class="btn" disabled={busy} onclick={() => (renaming = false)}>Cancel</button>
      <button type="submit" class="btn primary" disabled={busy || !name.trim()}>Rename</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  section { display: grid; gap: 10px; padding: 14px; }

  header,
  li { display: flex; align-items: center; gap: 12px; min-width: 0; }

  .tile { display: grid; place-items: center; flex: none; width: 40px; height: 40px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tile-ink); }

  .text { display: grid; flex: 1; gap: 1px; min-width: 0; }

  .text strong { display: flex; align-items: center; gap: 8px; overflow-wrap: anywhere; font-size: var(--fs-md); }

  header .text strong { font-size: var(--fs-lg); }

  small,
  p { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .you { flex: none; padding: 1px 8px; border-radius: 999px; background: color-mix(in srgb, var(--ok) 14%, transparent); color: var(--ok); font-size: var(--fs-xs); font-weight: 600; }

  ul { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }

  li { min-height: 46px; padding: 4px 4px 4px 52px; }

  li select { flex: none; width: auto; height: 32px; font-size: var(--fs-sm); }

  .invitation { display: grid; gap: 10px; margin-top: 6px; padding: 14px; border: 1px solid rgb(var(--accent-rgb) / 0.3); border-radius: var(--radius-md); background: rgb(var(--accent-rgb) / 0.06); }

  code { padding: 10px 12px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); font-family: var(--font-mono); font-size: var(--fs-md); overflow-wrap: anywhere; }

  .buttons,
  footer { display: flex; flex-wrap: wrap; gap: 8px; }

  footer { padding-left: 52px; }

  .field { display: grid; gap: 6px; color: var(--text-2); font-size: var(--fs-sm); }

  .roles { display: grid; gap: 8px; }

  .roles label { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border: 1px solid var(--line); border-radius: var(--radius-sm); cursor: pointer; }

  .roles label.active { border-color: rgb(var(--accent-rgb) / 0.5); background: rgb(var(--accent-rgb) / 0.08); }

  .roles span { display: grid; }

  @media (max-width: 620px) {
    header { flex-wrap: wrap; }

    li,
    footer { padding-left: 4px; }

    .invitation { padding: 12px; }
  }
</style>
