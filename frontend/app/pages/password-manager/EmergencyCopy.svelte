<script lang="ts">
  /* Someone else's passwords, opened in an emergency: to look at and to copy, one at a time. They are in no vault of the user's, and go when it locks. */
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Copy from "@lucide/svelte/icons/copy";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { ago } from "../../../lib/format";
  import { toast } from "../../../lib/toast.svelte";
  import { passwordsApi as api, type Opened, type Summary } from "./api";
  import EntryIcon from "./EntryIcon.svelte";
  import { inOrder, isLogin, labelOf, subtitleOf } from "./kinds";
  import SecretText from "./SecretText.svelte";
  import { matches } from "./state.svelte";
  import TotpCode from "./TotpCode.svelte";

  let { name, copy, onclose }: { name: string; copy: Opened; onclose: () => void } = $props();
  let query = $state("");
  let open = $state<string | null>(null);
  /** Values shown, by "entry:field"; forgotten when another entry is opened. */
  let shown = $state<Record<string, string>>({});
  let copied = $state<string | null>(null);
  const words = $derived(query.trim().toLowerCase().split(/\s+/).filter(Boolean));
  const visible = $derived([...copy.entries].sort((a, b) => a.title.localeCompare(b.title)).filter((entry) => matches(entry, words)));

  interface Line { field: string; label: string; value: string | null; secret: boolean }
  function lines(entry: Summary): Line[] {
    return [
      ...(entry.username ? [{ field: "username", label: "User name", value: entry.username, secret: false }] : []),
      ...(entry.hasPassword ? [{ field: "password", label: "Password", value: null, secret: true }] : []),
      ...(entry.hasTotp ? [{ field: "totp", label: "2FA code", value: null, secret: true }] : []),
      ...inOrder(entry).map((field) => ({ field: field.id, label: labelOf(field), value: field.value, secret: field.hidden })),
      ...entry.urls.map((url) => ({ field: "", label: "Website", value: url, secret: false })),
      ...(entry.notes ? [{ field: "notes", label: "Notes", value: entry.notes, secret: false }] : []),
    ];
  }

  async function show(entry: string, field: string) {
    const key = `${entry}:${field}`;
    if (key in shown) {
      delete shown[key];
      return;
    }
    try {
      shown[key] = await api.emergencyValue(entry, field);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  async function take(entry: string, field: string) {
    try {
      await api.emergencyCopy(entry, field);
      copied = `${entry}:${field}`;
      setTimeout(() => (copied = null), 1600);
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }
</script>

<section class="copy">
  <header>
    <div>
      <h2>{name}'s passwords</h2>
      <p>As they were {ago(copy.madeAt)}. {name} sees in MYLE that you can look at them.</p>
    </div>
    <button class="btn" onclick={onclose}>Done</button>
  </header>
  <div><SearchField label="Search" placeholder="Search names, user names, websites" bind:value={query} /></div>
  <ul class="glass">
    {#each visible as entry (entry.id)}
      <li>
        <button class="head" aria-expanded={open === entry.id} onclick={() => ((open = open === entry.id ? null : entry.id), (shown = {}))}>
          <EntryIcon {entry} size={34} />
          <span class="text"><strong>{entry.title}</strong><small>{isLogin(entry) ? entry.username : subtitleOf(entry)}</small></span>
          <span class="chevron" class:open={open === entry.id}><ChevronDown size={16} /></span>
        </button>
        {#if open === entry.id}
          <dl>
            {#each lines(entry) as line, i (i)}
              {@const key = `${entry.id}:${line.field}`}
              {#if line.field === "totp"}
                <TotpCode id={entry.id} read={() => api.emergencyCode(entry.id)} oncopy={() => take(entry.id, "totp")} copied={copied === key} />
              {:else}
                <div>
                  <dt>{line.label}</dt>
                  <dd class="selectable" class:notes={line.field === "notes"} data-sensitive>{#if !line.secret}{line.value}{:else if shown[key] !== undefined}<SecretText text={shown[key]} />{:else}••••••••{/if}</dd>
                  {#if line.secret}<button class="icon-btn" title={shown[key] === undefined ? "Show" : "Hide"} aria-label="{shown[key] === undefined ? 'Show' : 'Hide'} {line.label}" onclick={() => show(entry.id, line.field)}>{#if shown[key] === undefined}<Eye size={15} />{:else}<EyeOff size={15} />{/if}</button>{/if}
                  {#if line.field}<button class="icon-btn" title="Copy" aria-label="Copy {line.label}" onclick={() => take(entry.id, line.field)}>{#if copied === key}<Check size={15} />{:else}<Copy size={15} />{/if}</button>{/if}
                </div>
              {/if}
            {/each}
          </dl>
        {/if}
      </li>
    {:else}
      <li class="none">{copy.entries.length ? "Nothing matches." : "There was nothing in their vault."}</li>
    {/each}
  </ul>
</section>

<style>
  .copy { display: flex; flex: 1 1 auto; flex-direction: column; gap: 14px; min-width: 0; min-height: 0; }

  header { display: flex; align-items: center; justify-content: space-between; gap: 12px; }

  h2 { font-size: var(--fs-xl); }

  p,
  small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  ul { display: grid; align-content: start; gap: 2px; min-height: 0; margin: 0; padding: 8px; overflow-y: auto; list-style: none; }

  .head { display: flex; align-items: center; gap: 12px; width: 100%; padding: 8px 10px; border-radius: var(--radius-sm); text-align: left; }

  .head:hover { background: var(--hover); }

  .text { display: grid; flex: 1; min-width: 0; }

  .text > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .chevron { color: var(--text-3); transition: transform var(--dur-fast); }

  .chevron.open { transform: rotate(180deg); }

  /* Its rows line up with TotpCode's, which brings its own. */
  dl { --entry-label-width: 110px; --entry-label: var(--fs-sm); display: grid; gap: 2px; margin: 2px 0 10px; padding: 4px 6px 4px 44px; }

  dl > div { display: flex; align-items: center; gap: 4px; min-height: 42px; padding: 4px 4px 4px 12px; }

  dt { flex: none; width: 110px; color: var(--text-3); font-size: var(--fs-sm); }

  dd { flex: 1; min-width: 0; margin: 0; overflow-wrap: anywhere; }

  .notes { white-space: pre-wrap; }

  .none { padding: 20px; color: var(--text-3); text-align: center; }

  @media (max-width: 620px) {
    dl { --entry-label-width: 84px; padding-left: 0; }

    dt { width: 84px; }
  }
</style>
