<script lang="ts">
  /* What is worth changing: leaked, weak, repeated and old passwords, and websites without https. */
  import type { Component } from "svelte";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CopyX from "@lucide/svelte/icons/copy-x";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Feather from "@lucide/svelte/icons/feather";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Megaphone from "@lucide/svelte/icons/megaphone";
  import ScanSearch from "@lucide/svelte/icons/scan-search";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import { ago } from "../../../lib/format";
  import { DEVICE } from "../../../lib/platform";
  import { passwordsApi as api, type Summary } from "./api";
  import Favicon from "./Favicon.svelte";
  import { iconHost, passwords as p } from "./state.svelte";
  import SubScreen from "./SubScreen.svelte";

  type Section = {
    id: string;
    icon: Component<{ size?: number | string; strokeWidth?: number | string }>;
    title: string;
    why: string;
    tone: "bad" | "warn" | "plain";
    /** Logins, in groups where the group says something (one password for all of them). */
    groups: Summary[][];
    note?: (entry: Summary) => string;
  };

  /** Rows shown before "Show all". */
  const SOME = 5;
  let everything = $state<Record<string, boolean>>({});
  /** The logins that share a password, by their ids. */
  let shared = $state<string[][]>([]);

  // Asked again whenever the logins change.
  $effect(() => {
    void p.entries;
    let current = true;
    void api.shared().then((groups) => current && (shared = groups)).catch(() => {});
    return () => (current = false);
  });

  const years = (since: number) => Math.floor((Date.now() / 1000 - since) / (365 * 86_400));
  const sections = $derived.by((): Section[] => {
    const f = p.findings;
    const groups = shared.map((ids) => ids.map((id) => p.entry(id)).filter((e): e is Summary => !!e)).filter((group) => group.length > 1);
    const all: Section[] = [
      { id: "leaked", icon: Megaphone, title: "Leaked", tone: "bad", why: "Seen in data stolen from some website. Change them first: they are tried everywhere.", groups: [f.leaked], note: (e) => `seen ${p.leakOf(e).toLocaleString()} times` },
      { id: "weak", icon: Feather, title: "Easy to guess", tone: "warn", why: "Built on common words, names or dates, or simply short.", groups: [f.weak] },
      { id: "reused", icon: CopyX, title: "Used more than once", tone: "warn", why: "If one of these websites is broken into, the others open with it.", groups: groups.length ? groups : [f.reused] },
      { id: "old", icon: CalendarClock, title: "Not changed for years", tone: "plain", why: "Nothing is wrong with them. Worth a new one where it matters most.", groups: [f.old], note: (e) => `${years(e.passwordSince)} years` },
      { id: "insecure", icon: LockOpen, title: "Websites without https", tone: "plain", why: "Others on the same network could read what you send there. Try the address with https.", groups: [f.insecure], note: (e) => iconHost(e.urls.find((url) => /^http:/i.test(url)) ?? "") ?? "" },
    ];
    return all.filter((section) => section.groups.some((group) => group.length));
  });

  const urgent = $derived(p.findings.urgent);
  const checking = $derived(p.leaksProgress);
  const verdict = $derived(
    urgent ? `${urgent} ${urgent === 1 ? "password is" : "passwords are"} worth changing`
    : sections.length ? "No password needs changing now"
    : "Everything looks good",
  );

  const site = (entry: Summary) => entry.urls.find((url) => iconHost(url));
  function change(entry: Summary) {
    const url = site(entry)!;
    void openUrl(/^https?:\/\//i.test(url) ? url : `https://${url}`).catch(() => {});
    void p.show({ kind: "edit", id: entry.id });
  }
</script>

<SubScreen title="Security check" subtitle="Which of your passwords are worth changing, and why.">
  <section class="verdict glass" class:calm={!urgent}>
    <span class="badge" aria-hidden="true">{#if urgent}<ShieldAlert size={26} strokeWidth={1.8} />{:else}<ShieldCheck size={26} strokeWidth={1.8} />{/if}</span>
    <div class="words">
      <h3>{verdict}</h3>
      <p>
        {#if p.leaksCheckedAt}
          {p.findings.leaked.length ? "" : "None was found in a known leak. "}Checked for leaks {ago(p.leaksCheckedAt)}.
        {:else}
          Not checked for leaks yet. MYLE asks Have I Been Pwned with five characters of a scrambled copy of each password: the passwords never leave this {DEVICE}.
        {/if}
      </p>
    </div>
    <button class="btn" class:primary={!p.leaksCheckedAt} disabled={!!checking} onclick={() => p.checkLeaks()}>
      <ScanSearch size={15} /> {checking ? "Checking…" : p.leaksCheckedAt ? "Check again" : "Check for leaks"}
    </button>
    {#if checking}
      <div class="progress"><ProgressBar value={checking.total ? checking.done / checking.total : null} label="Checking for leaks" thin /></div>
    {/if}
  </section>

  {#if p.leaksError}
    <Banner tone="bad" title="The leak check did not finish">
      {p.leaksError}
      {#snippet actions()}<button class="btn small" onclick={() => p.checkLeaks()}>Try again</button>{/snippet}
    </Banner>
  {/if}

  {#each sections as section (section.id)}
    {@const Icon = section.icon}
    {@const count = new Set(section.groups.flat().map((entry) => entry.id)).size}
    <section class="finding glass {section.tone}">
      <header>
        <span class="tile" aria-hidden="true"><Icon size={17} strokeWidth={1.9} /></span>
        <div class="words"><h3>{section.title} <span class="count">{count}</span></h3><p>{section.why}</p></div>
      </header>
      {#each everything[section.id] ? section.groups : section.groups.slice(0, SOME) as group, g (g)}
        <ul class:together={section.id === "reused" && section.groups.length > 0 && group.length > 1} aria-label={section.id === "reused" ? `${group.length} logins with the same password` : section.title}>
          {#each everything[section.id] ? group : group.slice(0, SOME) as entry (entry.id)}
            <li>
              <button class="login" onclick={() => p.show({ kind: "view", id: entry.id })}>
                <Favicon title={entry.title} urls={entry.urls} size={32} />
                <span class="text"><strong>{entry.title}</strong><small>{entry.username || "No user name"}</small></span>
                {#if section.note}<span class="note">{section.note(entry)}</span>{/if}
                <ChevronRight size={15} aria-hidden="true" />
              </button>
              {#if site(entry) && section.id !== "insecure"}
                <button class="btn small" title="Opens the website, and this login here to save the new password" onclick={() => change(entry)}><ExternalLink size={13} /> Change</button>
              {/if}
            </li>
          {/each}
        </ul>
      {/each}
      {#if !everything[section.id] && (section.groups.length > SOME || section.groups.some((group) => group.length > SOME))}
        <button class="more" onclick={() => (everything[section.id] = true)}>Show all {count}</button>
      {/if}
    </section>
  {/each}
</SubScreen>

<style>
  h3 { font-size: var(--fs-lg); line-height: 1.35; }

  p { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.5; }

  .words { flex: 1; min-width: 0; }

  .verdict { --tone: var(--warn); display: flex; flex-wrap: wrap; align-items: center; gap: 16px; padding: 18px 20px; }

  .verdict.calm { --tone: var(--ok); }

  .verdict .words { flex-basis: 260px; }

  .verdict h3 { font-size: var(--fs-xl); }

  .badge { display: grid; place-items: center; flex: none; width: 54px; height: 54px; border-radius: var(--radius-md); background: color-mix(in srgb, var(--tone) 14%, var(--well)); box-shadow: var(--sunk); color: var(--tone); }

  .progress { flex-basis: 100%; }

  .finding { --tone: var(--text-2); display: grid; gap: 10px; padding: 14px; }

  .finding.bad { --tone: var(--danger); }

  .finding.warn { --tone: var(--warn); }

  .finding header { display: flex; align-items: center; gap: 12px; padding: 2px 4px; }

  .tile { display: grid; place-items: center; flex: none; width: 36px; height: 36px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--tone); }

  .count { margin-left: 4px; color: var(--text-3); font-size: var(--fs-md); font-weight: 400; font-variant-numeric: tabular-nums; }

  ul { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }

  /* Logins with one password stand in one frame. */
  ul.together { padding: 3px; border: 1px solid var(--line); border-radius: var(--radius-sm); }

  li { display: flex; align-items: center; gap: 8px; min-width: 0; padding-right: 8px; border-radius: var(--radius-sm); }

  li:hover { background: var(--hover); }

  .login { display: flex; flex: 1; align-items: center; gap: 11px; min-width: 0; min-height: 46px; padding: 6px 8px; border-radius: var(--radius-sm); text-align: left; }

  .login > :global(svg) { flex: none; color: var(--text-3); }

  .text { display: grid; flex: 1; min-width: 0; }

  .text > * { overflow: hidden; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }

  .text strong { font-size: var(--fs-md); }

  .text small,
  .note { color: var(--text-3); font-size: var(--fs-sm); }

  .note { flex: none; max-width: 40%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-variant-numeric: tabular-nums; }

  .bad .note { color: var(--danger); }

  .more { justify-self: start; padding: 4px 8px; border-radius: var(--radius-sm); color: var(--text-2); font-size: var(--fs-sm); }

  .more:hover { background: var(--hover); color: var(--text-1); }
</style>
