<script lang="ts">
  /* How safe the logins are, and what would make them safer: leaked, weak, repeated and old passwords, websites without https, and those that offer 2FA or passkeys the login does not have. */
  import type { Component } from "svelte";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CopyX from "@lucide/svelte/icons/copy-x";
  import ExternalLink from "@lucide/svelte/icons/external-link";
  import Feather from "@lucide/svelte/icons/feather";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Megaphone from "@lucide/svelte/icons/megaphone";
  import ScanSearch from "@lucide/svelte/icons/scan-search";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import ShieldPlus from "@lucide/svelte/icons/shield-plus";
  import UserKey from "@lucide/svelte/icons/user-key";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import { ago } from "../../../lib/format";
  import { ANDROID, DEVICE } from "../../../lib/platform";
  import { passwordsApi as api, type Summary } from "./api";
  import Favicon from "./Favicon.svelte";
  import { isLogin } from "./kinds";
  import { offerOf, scoreOf, verdictOf, type Cause, type Directory } from "./safety";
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
    /** Something the website offers, not something wrong: what the user may say they have elsewhere. */
    offer?: "2fa" | "passkey";
  };

  /** Rows shown before "Show all". */
  const SOME = 5;
  let everything = $state<Record<string, boolean>>({});
  /** Which websites take codes from an app, and which sign in with a passkey: read when this opens (two-factor.json). */
  let directory = $state<{ totp: Directory; passkey: Directory } | null>(null);
  void import("./two-factor.json").then((file) => (directory = file.default)).catch(() => {});
  /** The login whose website is being asked where one changes its password. */
  let opening = $state<string | null>(null);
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
      { id: "2fa", icon: ShieldPlus, title: "Could have 2FA codes", tone: "plain", offer: "2fa", why: "These websites take a code from an app besides the password, and MYLE can make it. Then a stolen password alone opens nothing.", groups: [offers.totp] },
      { id: "passkey", icon: UserKey, title: "Could use a passkey", tone: "plain", offer: "passkey", why: "These websites sign in with a passkey: nothing to type, and nothing a fake website could catch.", groups: [offers.passkey] },
    ];
    return all.filter((section) => section.groups.some((group) => group.length));
  });
  /** Logins whose website offers more than they have, but those the user is done with. */
  const offers = $derived.by(() => {
    const none = { totp: [] as Summary[], passkey: [] as Summary[], settled: [] as Summary[] };
    if (!directory) return none;
    const { totp, passkey } = directory;
    const offered = (entry: Summary, sites: Directory) => entry.urls.some((url) => offerOf(iconHost(url), sites));
    for (const entry of p.entries.filter((e) => isLogin(e) && e.hasPassword)) {
      const missing = [!entry.hasTotp && offered(entry, totp) && "2fa", !ANDROID && !entry.passkeys.length && offered(entry, passkey) && "passkey"].filter((what): what is "2fa" | "passkey" => !!what);
      if (missing.some((what) => entry.settled.includes(what))) none.settled.push(entry);
      if (missing.includes("2fa") && !entry.settled.includes("2fa")) none.totp.push(entry);
      if (missing.includes("passkey") && !entry.settled.includes("passkey")) none.passkey.push(entry);
    }
    return none;
  });

  const names: Record<Cause, string> = { leaked: "Leaked", weak: "Easy to guess", reused: "Used more than once", fair: "Only fair", old: "Not changed for years" };
  const score = $derived.by(() => {
    const f = p.findings;
    const of = (list: Summary[]) => new Set(list.map((entry) => entry.id));
    const [leaked, weak, reused, old] = [f.leaked, f.weak, f.reused, f.old].map(of);
    return scoreOf(p.entries, (entry) => [
      leaked.has(entry.id) && "leaked", weak.has(entry.id) && "weak", reused.has(entry.id) && "reused", entry.strength === "fair" && "fair", old.has(entry.id) && "old",
    ].filter((cause): cause is Cause => !!cause));
  });
  const tone = $derived(score.points === null ? "plain" : score.points >= 90 ? "good" : score.points >= 45 ? "warn" : "bad");

  const urgent = $derived(p.findings.urgent);
  const checking = $derived(p.leaksProgress);
  const verdict = $derived(
    urgent ? `${urgent} ${urgent === 1 ? "password is" : "passwords are"} worth changing`
    : sections.some((section) => !section.offer) ? "No password needs changing now"
    : "Everything looks good",
  );

  const site = (entry: Summary) => entry.urls.find((url) => iconHost(url));
  const open = (url: string) => void openUrl(/^https?:\/\//i.test(url) ? url : `https://${url}`).catch(() => {});
  /** The website, at its own page for a new password when it has one, and the login here to save it. */
  async function change(entry: Summary) {
    const url = site(entry)!;
    opening = entry.id;
    const page = await api.changeAddress(url).catch(() => null);
    if (opening !== entry.id) return;
    opening = null;
    open(page ?? url);
    void p.show({ kind: "edit", id: entry.id });
  }
  /** Where the website explains how it is turned on, or the website itself. */
  function turnOn(entry: Summary, what: "2fa" | "passkey") {
    const sites = what === "2fa" ? directory!.totp : directory!.passkey;
    const help = entry.urls.map((url) => offerOf(iconHost(url), sites)).find(Boolean)?.help;
    open(help || site(entry)!);
    if (what === "2fa") void p.show({ kind: "edit", id: entry.id });
  }
</script>

<SubScreen title="Security check" subtitle="Which of your passwords are worth changing, and why.">
  <section class="verdict glass {tone}">
    {#if score.points === null}
      <span class="badge" aria-hidden="true">{#if urgent}<ShieldAlert size={26} strokeWidth={1.8} />{:else}<ShieldCheck size={26} strokeWidth={1.8} />{/if}</span>
    {:else}
      <span class="score" role="img" aria-label="{score.points} out of 100: {verdictOf(score.points)}">
        <svg viewBox="0 0 64 64" aria-hidden="true"><circle class="track" cx="32" cy="32" r="28" /><circle class="mark" cx="32" cy="32" r="28" pathLength="100" stroke-dasharray="{score.points} 100" /></svg>
        <b>{score.points}</b>
      </span>
    {/if}
    <div class="words">
      <h3>{score.points === null ? verdict : `${verdictOf(score.points)}. ${verdict}`}</h3>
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
    {#if score.lost.length}
      <ul class="lost" aria-label="What takes points away">
        {#each score.lost as { cause, logins, points } (cause)}<li><span>{names[cause]}: {logins}</span><b>−{points}</b></li>{/each}
      </ul>
    {/if}
    {#if checking}
      <div class="progress"><ProgressBar value={checking.total ? checking.done / checking.total : null} label="Checking for leaks" thin /></div>
    {/if}
    <label class="weekly">
      <span><strong>Check for leaks every week</strong><small>By itself, while the vault is open. MYLE tells you only when it finds something new.</small></span>
      <input type="checkbox" class="switch" role="switch" checked={p.weeklyLeakCheck} onchange={(event) => p.setWeeklyLeakCheck(event.currentTarget.checked)} />
    </label>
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
              {#if section.offer}
                {@const what = section.offer}
                <button class="quiet" title="Stops suggesting it for this login" onclick={() => p.settle(entry.id, what, true)}>{what === "2fa" ? "I have it" : "Not now"}</button>
                <button class="btn small" title="Opens the page where {iconHost(site(entry) ?? '') ?? 'the website'} explains it" onclick={() => turnOn(entry, what)}><ExternalLink size={13} /> How</button>
              {:else if site(entry) && section.id !== "insecure"}
                <button class="btn small" title="Opens the website where it lets you change the password, and this login here to save the new one" disabled={opening === entry.id} onclick={() => change(entry)}>
                  {#if opening === entry.id}<LoaderCircle size={13} class="spin" />{:else}<ExternalLink size={13} />{/if} Change
                </button>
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
  {#if offers.settled.length}
    <p class="settled">{offers.settled.length} {offers.settled.length === 1 ? "login is" : "logins are"} left out of the suggestions. <button class="more" onclick={() => { for (const entry of offers.settled) for (const what of ["2fa", "passkey"] as const) if (entry.settled.includes(what)) void p.settle(entry.id, what, false); }}>Suggest again</button></p>
  {/if}
  {#if directory && (offers.totp.length || offers.passkey.length)}
    <p class="settled">Which websites offer 2FA and passkeys comes with MYLE, from <button class="more" onclick={() => open("https://2fa.directory")}>2FA Directory</button> and Passkeys Directory by 2factorauth. Nobody is asked about yours.</p>
  {/if}
</SubScreen>

<style>
  h3 { font-size: var(--fs-lg); line-height: 1.35; }

  p { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.5; }

  .words { flex: 1; min-width: 0; }

  .verdict { --tone: var(--text-2); display: flex; flex-wrap: wrap; align-items: center; gap: 16px; padding: 18px 20px; }

  .verdict.good { --tone: var(--ok); }

  .verdict.warn { --tone: var(--warn); }

  .verdict.bad { --tone: var(--danger); }

  .verdict .words { flex-basis: 260px; }

  .verdict h3 { font-size: var(--fs-xl); }

  .badge { display: grid; place-items: center; flex: none; width: 54px; height: 54px; border-radius: var(--radius-md); background: color-mix(in srgb, var(--tone) 14%, var(--well)); box-shadow: var(--sunk); color: var(--tone); }

  .score { position: relative; display: grid; place-items: center; flex: none; width: 72px; height: 72px; }

  .score svg { position: absolute; inset: 0; transform: rotate(-90deg); }

  circle { fill: none; stroke-width: 5; }

  .track { stroke: rgb(255 255 255 / 0.08); }

  .mark { stroke: var(--tone); stroke-linecap: round; transition: stroke-dasharray var(--dur-med); }

  .score b { font-size: var(--fs-2xl); font-variant-numeric: tabular-nums; }

  .lost { display: flex; flex-basis: 100%; flex-wrap: wrap; gap: 6px; }

  .lost li { gap: 8px; padding: 4px 12px; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); color: var(--text-2); font-size: var(--fs-sm); }

  .lost b { color: var(--tone); font-variant-numeric: tabular-nums; }

  .weekly { display: flex; flex-basis: 100%; align-items: center; justify-content: space-between; gap: 16px; padding-top: 14px; border-top: 1px solid var(--line); }

  .weekly span { display: grid; gap: 1px; }

  .weekly strong { font-size: var(--fs-md); }

  .weekly small { color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; }

  .quiet { flex: none; padding: 4px 8px; border-radius: var(--radius-sm); color: var(--text-3); font-size: var(--fs-sm); }

  .quiet:hover { background: var(--hover); color: var(--text-1); }

  .settled { padding-inline: 4px; }

  .settled .more { display: inline; padding: 0; text-decoration: underline; }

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
