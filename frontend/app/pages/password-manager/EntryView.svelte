<script lang="ts">
  import AppWindow from "@lucide/svelte/icons/app-window";
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Expand from "@lucide/svelte/icons/expand";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import History from "@lucide/svelte/icons/history";
  import LifeBuoy from "@lucide/svelte/icons/life-buoy";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import Pencil from "@lucide/svelte/icons/pencil";
  import QrCode from "@lucide/svelte/icons/qr-code";
  import Send from "@lucide/svelte/icons/send";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import UserKey from "@lucide/svelte/icons/user-key";
  import Users from "@lucide/svelte/icons/users";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { ANDROID, MOBILE } from "../../../lib/platform";
  import { onDestroy } from "svelte";
  import { passwordsApi as api, type FieldInfo, type OldPassword } from "./api";
  import EntryIcon from "./EntryIcon.svelte";
  import MoveVault from "./MoveVault.svelte";
  import Files from "./Files.svelte";
  import { expiryNote, inOrder, isLogin, kindOf, labelOf, specOf } from "./kinds";
  import LargeType from "./LargeType.svelte";
  import SecretText from "./SecretText.svelte";
  import SendLink from "./SendLink.svelte";
  import { iconHost, isPlainHttp, passwords as p, sayError, spanOf } from "./state.svelte";
  import StrengthMeter from "./StrengthMeter.svelte";
  import TotpCode from "./TotpCode.svelte";
  import WifiQr from "./WifiQr.svelte";
  import { ago } from "../../../lib/format";

  let { id }: { id: string } = $props();

  const entry = $derived(p.entry(id));
  const shown = $derived(p.revealed[id]);
  let history = $state<OldPassword[] | null>(null);
  let hideHistory: ReturnType<typeof setTimeout> | undefined;
  const site = $derived(entry?.urls.map(iconHost).find(Boolean) ?? null);
  /** The password, or a secret field, in large letters. */
  let large = $state<string | null>(null);
  let qrOpen = $state(false);
  let sending = $state(false);
  let moving = $state(false);
  const space = $derived(entry && p.spaceOf(entry));
  const mayChange = $derived(!!entry && p.mayChange(entry));
  /** What is wrong with the password, the worst of it. */
  const warning = $derived.by(() => {
    if (!entry) return null;
    const expiry = expiryNote(entry);
    if (expiry) return { bad: expiry.over, text: expiry.text };
    const seen = p.leakOf(entry);
    if (seen) return { bad: true, text: `This password is in a known leak: it was seen ${seen.toLocaleString()} ${seen === 1 ? "time" : "times"}. Change it now.` };
    if (entry.reused) return { bad: false, text: "Another login has the same password. If one of the websites is broken into, the other opens with it." };
    if (entry.strength === "weak") return { bad: false, text: "This password is easy to guess." };
    return null;
  });

  onDestroy(() => {
    clearTimeout(hideHistory);
    large = null;
  });
  $effect(() => {
    // Shown large, it goes with the vault like everything else.
    if (p.status !== "unlocked") {
      large = null;
      qrOpen = false;
      sending = moving = false;
    }
  });

  function when(seconds: number) {
    return new Date(seconds * 1000).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  }

  async function showLarge(field?: string) {
    try {
      large = p.revealed[field ? `${id}:${field}` : id] ?? (await api.reveal(id, field));
    } catch (error) {
      sayError(error);
    }
  }

  /** What a hidden field shows: a card's last digits, else nothing of it. */
  const mask = (field: FieldInfo) => {
    const card = field.id === "card.number" ? entry?.card : null;
    if (!card?.last4) return "••••••••";
    return card.brand === "amex" ? `•••• •••••• •${card.last4}` : `•••• •••• •••• ${card.last4}`;
  };
  /** The value as it is read, if there is another way to read it. */
  const read = (field: FieldInfo, value: string) => {
    const spec = specOf(field.id);
    return spec?.options?.find((option) => option.value === value)?.label ?? spec?.show?.(value) ?? value;
  };

  const copied = (field: string) => p.copied === `${id}:${field}`;

  async function toggleHistory() {
    clearTimeout(hideHistory);
    history = history ? null : await api.history(id).catch(() => []);
    // Old passwords are not left on screen either.
    if (history) hideHistory = setTimeout(() => (history = null), 30_000);
  }

  async function showActivity() {
    // Its own name for it: this view is gone once the other is there.
    const shown = id;
    if (await p.show({ kind: "none" }, "activity")) p.activityFor = shown;
  }

  function open(url: string) {
    const target = /^https?:\/\//i.test(url) ? url : `https://${url}`;
    void openUrl(target).catch(() => {});
  }
</script>

{#snippet copyButton(field: string, label: string, secret = false)}
  <button class="icon-btn last" class:done={copied(field)} title={secret ? `Copy (the clipboard clears in ${spanOf(p.clipboardSeconds)})` : "Copy"} aria-label="Copy {label}" onclick={() => p.copy(id, field)}>
    {#if copied(field)}<Check size={14} />{:else}<Copy size={14} />{/if}
  </button>
{/snippet}

{#snippet secretRow(field: string, label: string, hidden: string, as: (value: string) => string = (value) => value)}
  {@const value = p.revealed[`${id}:${field}`]}
  <div class="row">
    <dt title={label}>{label}</dt>
    <dd class="secret" class:wraps={value !== undefined} class:selectable={value !== undefined} data-sensitive>{#if value === undefined}{hidden}{:else if field === "notes"}<span class="notes">{value}</span>{:else}<SecretText text={as(value)} />{/if}</dd>
    {#if field !== "notes"}<button class="icon-btn" title="Show it large" aria-label="Show {label} large" onclick={() => showLarge(field)}><Expand size={14} /></button>{/if}
    <button class="icon-btn" title={value !== undefined ? "Hide" : "Show"} aria-label="{value !== undefined ? 'Hide' : 'Show'} {label}" onclick={() => p.toggleReveal(id, field)}>
      {#if value !== undefined}<EyeOff size={14} />{:else}<Eye size={14} />{/if}
    </button>
    {@render copyButton(field, label, true)}
  </div>
{/snippet}

{#if entry}
  <article class="view">
    <header>
      <EntryIcon {entry} size={52} />
      <div class="titles">
        <h2 title={entry.title}>{entry.title}</h2>
        <div class="subtitle">
          {#if !isLogin(entry)}<span class="what">{kindOf(entry.kind).one}</span>{/if}
          {#if site}
            <button class="site" title="Open {entry.urls[0]}" onclick={() => open(entry.urls[0])}>{site}</button>
          {:else if entry.apps.length}
            <span>{entry.apps.map((app) => app.name).join(", ")}</span>
          {/if}
          {#if entry.guarded}<span class="guarded" title="It asks that it is you before it shows, copies or fills anything in"><LockKeyhole size={12} /> Asks first</span>{/if}
          {#if entry.leftOut}<span class="left-out" title="Your emergency contacts never see it"><LifeBuoy size={12} /> Not for emergencies</span>{/if}
          {#if entry.vault}<button class="shared" title="Everyone in this shared vault has it. Show all of it." onclick={() => (p.clearSearch(), (p.vault = entry.vault))}><Users size={12} /> {space?.name ?? "Shared"}</button>{/if}
          {#if entry.folder}<span class="folder">{entry.folder}</span>{/if}
          {#each entry.tags as tag (tag)}<button class="tag" title="Show everything with this tag" onclick={() => (p.clearSearch(), (p.tag = tag))}>#{tag}</button>{/each}
        </div>
      </div>
      <button
        class="icon-btn star"
        class:on={entry.favorite}
        title={entry.favorite ? "Remove from favorites" : "Add to favorites"}
        aria-label="Favorite"
        onclick={() => p.toggleFavorite(id)}><Star size={16} /></button
      >
    </header>

    {#if warning}
      <p class="warning" class:bad={warning.bad}><TriangleAlert size={14} aria-hidden="true" /> <span>{warning.text}</span></p>
    {/if}

    <dl class="fields">
      {#if entry.username}
        <div class="row">
          <dt>User name</dt>
          <dd class="selectable">{entry.username}</dd>
          {@render copyButton("username", "user name")}
        </div>
      {/if}
      {#if entry.hasPassword}
        <div class="row">
          <dt>Password</dt>
          <dd class="secret" class:selectable={shown !== undefined} data-sensitive>{#if shown !== undefined}<SecretText text={shown} />{:else}••••••••••••{/if}</dd>
          <button class="icon-btn" title="Show it large" aria-label="Show the password large" onclick={() => showLarge()}><Expand size={14} /></button>
          <button class="icon-btn" title={shown ? "Hide" : "Show"} aria-label={shown ? "Hide password" : "Show password"} onclick={() => p.toggleReveal(id)}>
            {#if shown !== undefined}<EyeOff size={14} />{:else}<Eye size={14} />{/if}
          </button>
          {@render copyButton("password", "password", true)}
        </div>
        <div class="row meta">
          <dt></dt>
          <dd><StrengthMeter strength={entry.strength} /></dd>
        </div>
      {/if}
      {#if entry.hasTotp}
        <TotpCode {id} />
      {/if}
      {#each inOrder(entry) as field (field.id)}
        {@const label = labelOf(field)}
        {#if field.hidden}
          {@render secretRow(field.id, label, mask(field), (value) => read(field, value))}
        {:else}
          <div class="row">
            <dt title={label}>{label}</dt>
            <dd class="selectable wraps">{read(field, field.value ?? "") || "—"}</dd>
            {#if field.value}{@render copyButton(field.id, label)}{/if}
          </div>
        {/if}
      {/each}
      {#if entry.kind === "wifi"}
        <div class="row">
          <dt>Join it</dt>
          <dd class="qr"><button class="btn small" onclick={() => (qrOpen = true)}><QrCode size={13} /> Show a QR code</button></dd>
        </div>
      {/if}
      {#each entry.urls as url, i (i)}
        <div class="row">
          <dt>Website</dt>
          <dd class="selectable link">{url}{#if isPlainHttp(url)}<small title="Others on the same network could read what you send there">not encrypted</small>{/if}</dd>
          <button class="icon-btn last" title="Open" aria-label="Open website" onclick={() => open(url)}><ExternalLink size={14} /></button>
        </div>
      {/each}
      {#if entry.apps.length}
        <div class="row">
          <dt>Programs</dt>
          <dd class="apps">
            {#each entry.apps as app (app.exe)}<span class="app"><AppWindow size={12} /> {app.name}</span>{/each}
          </dd>
        </div>
      {/if}
      {#if entry.notes === null}
        {@render secretRow("notes", entry.kind === "note" ? "Note" : "Notes", "••••••••")}
      {:else if entry.notes}
        <div class="row">
          <dt>{entry.kind === "note" ? "Note" : "Notes"}</dt>
          <dd class="notes selectable">{entry.notes}</dd>
          {#if entry.kind === "note"}
            <button class="icon-btn last" class:done={p.copied === "text"} title="Copy the note" aria-label="Copy the note" onclick={() => p.copyText(entry.notes ?? "")}>
              {#if p.copied === "text"}<Check size={14} />{:else}<Copy size={14} />{/if}
            </button>
          {/if}
        </div>
      {/if}
    </dl>

    {#if entry.kind === "sshKey"}
      <p class="use">Give the public key to the website or server you sign in to (on GitHub: Settings → SSH and GPG keys).{#if !MOBILE}{" "}ssh and Git on this PC use the private one through MYLE: <button class="link-btn" onclick={() => p.show({ kind: "none" }, "ssh")}>SSH agent</button>.{/if}</p>
    {/if}

    <Files {id} files={entry.files} fixed={!mayChange} />

    {#if !ANDROID && entry.passkeys.length}
      <section class="passkeys" aria-label="Passkeys">
        <h3><UserKey size={13} /> Passkeys</h3>
        {#each entry.passkeys as key (key.credentialId)}
          <div class="passkey">
            <span class="passkey-text">
              <strong>{key.userName || key.userDisplayName || "Passkey"}</strong>
              <small>{key.rpId} · saved {when(key.createdAt)}</small>
            </span>
            {#if mayChange}<button class="icon-btn" title="Delete passkey" aria-label="Delete the passkey for {key.rpId}" onclick={() => p.removePasskey(id, key.credentialId)}><Trash2 size={14} /></button>{/if}
          </div>
        {/each}
      </section>
    {/if}

    {#if entry.historyCount}
      <button class="history-toggle" onclick={toggleHistory}>
        <History size={13} /> {history ? "Hide" : "Show"} {entry.historyCount} earlier password{entry.historyCount === 1 ? "" : "s"}
      </button>
      {#if history}
        <ul class="history" data-sensitive>
          {#each history as old, i (i)}
            <li><span class="selectable"><SecretText text={old.password} /></span><small>until {when(old.changedAt)}</small></li>
          {/each}
        </ul>
      {/if}
    {/if}

    <footer>
      <span class="updated" title={when(entry.updatedAt)}>Changed {ago(entry.updatedAt)}{#if entry.changedBy}{" by "}{entry.changedBy}{/if}{#if p.keepActivity}{" · "}<button class="activity" onclick={showActivity}>Activity</button>{/if}</span>
      <button class="btn" title="Send it to someone with a link that opens a few times" onclick={() => (sending = true)}><Send size={14} /> Send</button>
      {#if p.spaces.length}<button class="btn" title="To a shared vault, or to your own" onclick={() => (moving = true)}><Users size={14} /> {mayChange ? "Move…" : "Copy to mine…"}</button>{/if}
      {#if mayChange}
        <button class="btn" onclick={() => p.remove([id])}><Trash2 size={14} /> Delete</button>
        <button class="btn" onclick={() => p.show({ kind: "edit", id })}><Pencil size={14} /> Edit</button>
      {/if}
    </footer>
  </article>
  {#if large !== null}<LargeType title={entry.title} text={large} onclose={() => (large = null)} />{/if}
  {#if qrOpen}<WifiQr {id} title={entry.title} onclose={() => (qrOpen = false)} />{/if}
  {#if sending}<SendLink {id} onclose={() => (sending = false)} />{/if}
  {#if moving}<MoveVault ids={[id]} onclose={() => (moving = false)} />{/if}
{/if}

<style>
  .icon-btn.done { color: var(--ok); }

  /* Scale with the detail panel, including when the sidebar is expanded. */
  .view { --entry-icon: 56px; --entry-title: 24px; --entry-value: 15px; --entry-label: 13px; --entry-row: 60px; --entry-gap: 20px; --entry-padding: 12px; --entry-label-width: 116px; --entry-action: 36px; display: grid; gap: var(--entry-gap); width: min(100%, 1080px); min-width: 0; margin-inline: auto; container: entry / inline-size; }

  header { display: flex; align-items: center; gap: 14px; }
  header :global(:is(.favicon, .kind-icon)) { --size: var(--entry-icon) !important; }

  .icon-btn { width: var(--entry-action); height: var(--entry-action); }
  .icon-btn :global(svg) { width: 18px; height: 18px; }

  .titles { display: grid; flex: 1; gap: 4px; min-width: 0; }

  h2 { overflow: hidden; font-size: var(--entry-title); line-height: 1.2; text-overflow: ellipsis; white-space: nowrap; }

  .subtitle { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--text-3); font-size: var(--entry-label); }

  .subtitle > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .what::first-letter { text-transform: uppercase; }

  .tag { flex: none; color: var(--text-3); }

  .tag:hover { color: var(--text-1); }

  .site { color: rgb(var(--accent-soft-rgb)); }

  .site:hover { text-decoration: underline; }

  .guarded,
  .left-out { display: inline-flex; flex: none; align-items: center; gap: 4px; }

  .guarded { color: var(--ok); }

  .shared { display: inline-flex; flex: 0 1 auto; align-items: center; gap: 4px; color: rgb(var(--accent-soft-rgb)); }

  .shared:hover { text-decoration: underline; }

  .activity:hover { color: var(--text-1); text-decoration: underline; }

  .folder { flex: none; padding: 1px 8px; border-radius: 999px; background: rgb(255 255 255 / 0.06); color: var(--text-2); font-size: var(--fs-sm); }

  .star.on { color: var(--warn); }

  .warning { --tone: var(--warn); display: flex; align-items: center; gap: 10px; padding: 9px 13px; border: 1px solid color-mix(in srgb, var(--tone) 30%, transparent); border-radius: var(--radius-sm); background: color-mix(in srgb, var(--tone) 8%, transparent); color: var(--text-2); font-size: var(--entry-label); line-height: 1.45; }

  .warning.bad { --tone: var(--danger); }

  .warning > :global(svg) { flex: none; color: var(--tone); }

  .fields { display: grid; gap: 4px; margin: 0; padding: var(--entry-padding); border: 1px solid rgb(255 255 255 / 0.06); border-radius: var(--radius-md); background: rgb(0 0 0 / 0.14); }

  /* Three places for buttons; the one used most is always in the last, so they stand in one column. */
  .row { display: grid; grid-template-columns: var(--entry-label-width) minmax(0, 1fr) repeat(3, auto); align-items: center; gap: 4px; min-height: var(--entry-row); padding: 4px 4px 4px 12px; border-radius: var(--radius-sm); }

  .row > .last { grid-column: -2; }

  .row > dd:last-child { grid-column: 2 / -1; }

  /* A narrow panel: each label above its value. */
  @container entry (max-width: 420px) {
    .row > dd:last-child { grid-column: 1 / -1; }

    .row {
      grid-template-columns: minmax(0, 1fr) repeat(3, auto);
      row-gap: 0;
      padding-top: 6px;
      padding-bottom: 6px;
    }

    .row dt {
      grid-column: 1 / -1;
    }

    .row.meta dt {
      display: none;
    }
  }

  .row:not(.meta):hover { background: rgb(255 255 255 / 0.035); }

  .row.meta { min-height: 24px; margin-top: -10px; padding-block: 0 8px; }
  .row.meta :global(.meter) { font-size: var(--entry-label); gap: 9px; }
  .row.meta :global(.meter i) { width: 18px; height: 5px; }

  dt { overflow: hidden; color: var(--text-3); font-size: var(--entry-label); text-overflow: ellipsis; }

  dd { margin: 0; overflow: hidden; font-size: var(--entry-value); text-overflow: ellipsis; white-space: nowrap; }

  .secret { font-family: var(--font-mono); letter-spacing: 0.02em; }

  .link { color: rgb(var(--accent-soft-rgb)); }

  .link small { margin-left: 8px; padding: 1px 7px; border-radius: 999px; background: color-mix(in srgb, var(--warn) 14%, transparent); color: var(--warn); font-size: var(--fs-xs); }

  .notes { padding: 8px 0; white-space: pre-wrap; }

  .secret .notes { font-family: var(--font-sans); letter-spacing: 0; }

  .wraps { white-space: normal; overflow-wrap: anywhere; }

  .qr { display: flex; }

  .apps { display: flex; flex-wrap: wrap; gap: 6px; white-space: normal; }

  .app { display: inline-flex; align-items: center; gap: 5px; padding: 2px 8px; border-radius: 999px; background: rgb(var(--accent-rgb) / 0.12); font-size: var(--fs-sm); }

  .use { color: var(--text-3); font-size: var(--entry-label); line-height: 1.5; }

  .use .link-btn { color: rgb(var(--accent-soft-rgb)); }

  .use .link-btn:hover { text-decoration: underline; }

  .passkeys { display: grid; gap: 4px; }

  .passkeys h3 { display: flex; align-items: center; gap: 6px; margin: 0 0 2px; color: var(--text-2); font-size: var(--entry-label); font-weight: 600; }

  .passkey { display: flex; align-items: center; gap: 10px; min-height: 40px; padding: 4px 4px 4px 12px; border: 1px solid rgb(255 255 255 / 0.06); border-radius: var(--radius-sm); background: rgb(0 0 0 / 0.14); }

  .passkey-text { display: grid; flex: 1; min-width: 0; }

  .passkey-text strong,
  .passkey-text small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .passkey-text strong { font-size: var(--entry-value); font-weight: 600; }

  .passkey-text small { color: var(--text-3); font-size: var(--entry-label); }

  .history-toggle { display: inline-flex; align-items: center; gap: 6px; justify-self: start; color: var(--text-3); font-size: var(--entry-label); }

  .history-toggle:hover { color: var(--text-1); }

  .history { display: grid; gap: 4px; margin: -6px 0 0; padding: 0; list-style: none; }

  .history li { display: flex; justify-content: space-between; gap: 12px; padding: 6px 12px; border-radius: var(--radius-sm); background: rgb(0 0 0 / 0.18); font-size: var(--fs-sm); }

  .history small { flex: none; color: var(--text-3); }

  footer { display: flex; align-items: center; gap: 12px; padding-top: 16px; border-top: 1px solid rgb(255 255 255 / 0.06); }
  footer .btn { min-height: 34px; padding-inline: 14px; }
  footer :global(svg) { width: 16px; height: 16px; }

  .updated { flex: 1; min-width: 0; color: var(--text-3); font-size: var(--entry-label); }

  @container entry-panel (min-width: 1100px) {
    .view {
      --entry-icon: 68px;
      --entry-title: 28px;
      --entry-value: 18px;
      --entry-label: 15px;
      --entry-row: 76px;
      --entry-gap: 26px;
      --entry-padding: 18px;
      --entry-label-width: 144px;
      --entry-action: 42px;
    }
  }

  @container entry-panel (min-width: 1800px) {
    .view {
      --entry-icon: 80px;
      --entry-title: 34px;
      --entry-value: 21px;
      --entry-label: 17px;
      --entry-row: 96px;
      --entry-gap: 32px;
      --entry-padding: 24px;
      --entry-label-width: 176px;
      --entry-action: 48px;
    }
    .icon-btn :global(svg) { width: 22px; height: 22px; }
    header { gap: 20px; }
  }

  /* Keep phone panels and short desktop windows comfortable to scroll. */
  @container entry-panel (max-width: 480px) {
    .view {
      --entry-icon: 48px;
      --entry-title: 22px;
      --entry-label-width: 96px;
      --entry-padding: 8px;
      --entry-gap: 18px;
    }
    footer { gap: 6px; }
    footer .btn { padding-inline: 10px; }
  }

  @media (max-height: 700px) {
    .view { --entry-row: 48px; --entry-gap: 16px; }
  }
</style>
