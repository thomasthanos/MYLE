<script lang="ts">
  // One game's achievements: unlock or lock any of them now, or let MYLE unlock the rest one at a time. Steam on this PC says what is unlocked; Steam's public list adds the words, the icons and how many players have each.
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { fly } from "svelte/transition";
  import Check from "@lucide/svelte/icons/check";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Lock from "@lucide/svelte/icons/lock";
  import LockOpen from "@lucide/svelte/icons/lock-open";
  import Trophy from "@lucide/svelte/icons/trophy";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import Dialog from "../../../lib/components/Dialog.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import SearchField from "../../../lib/components/SearchField.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import Skeleton from "../../../lib/components/Skeleton.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { toast } from "../../../lib/toast.svelte";
  import { steamAutomationApi as api, type Achievement, type GameAchievements, type LibraryGame } from "./api";
  import { ACHIEVEMENT_SORTS, achievementProgress, changeText, filterAchievements, messageOf, namesToChange, percentText, plural, rarity, sortAchievements, type AchievementFilter, type AchievementSort } from "./model";
  import { steamAutomationState as page } from "./state.svelte";

  let { game, onclose }: { game: LibraryGame; onclose: () => void } = $props();

  const FILTERS: { value: AchievementFilter; label: string }[] = [
    { value: "all", label: "All" },
    { value: "locked", label: "Locked" },
    { value: "unlocked", label: "Unlocked" },
  ];
  const RADIUS = 34;
  const CIRCLE = 2 * Math.PI * RADIUS;

  let data = $state<GameAchievements | null>(null);
  let loading = $state(true);
  let error = $state<string | null>(null);
  /** What is being changed: "unlock-all", "lock-all", "selected", or one achievement's name. */
  let busy = $state<string | null>(null);
  let query = $state("");
  let filter = $state<AchievementFilter>("all");
  let sort = $state<AchievementSort>("game");
  let cover = $state(0);
  let search = $state<HTMLInputElement>();
  const selected = new SvelteSet<string>();

  const list = $derived(data?.achievements ?? []);
  const progress = $derived(achievementProgress(list));
  const counts = $derived<Record<AchievementFilter, number>>({ all: list.length, locked: list.length - progress.unlocked, unlocked: progress.unlocked });
  const shown = $derived(sortAchievements(filterAchievements(list, filter, query), sort));
  const allShown = $derived(shown.length > 0 && shown.every((achievement) => selected.has(achievement.name)));
  const unlockPicked = $derived(namesToChange(list, true, selected));
  const lockPicked = $derived(namesToChange(list, false, selected));
  const auto = $derived(page.settings?.achievementGames.includes(game.appid) ?? false);
  const covers = $derived([game.coverUrl, game.headerUrl].filter((url): url is string => !!url));

  async function load() {
    loading = true;
    error = null;
    try {
      data = await api.achievements(game.appid);
      page.noteAchievements(game.appid, achievementProgress(data.achievements));
      const names = new Set(data.achievements.map((achievement) => achievement.name));
      for (const name of [...selected]) if (!names.has(name)) selected.delete(name);
    } catch (err) {
      error = messageOf(err);
    } finally {
      loading = false;
    }
  }

  /** Sends `names` to Steam and shows what it did, without reading the whole list again. */
  async function change(names: string[], unlock: boolean, what: string) {
    if (!names.length || busy || !data) return;
    busy = what;
    try {
      const outcome = await api.setAchievements(game.appid, names, unlock);
      const changed = new Set(outcome.changed);
      data = { ...data, achievements: data.achievements.map((achievement) => (changed.has(achievement.name) ? { ...achievement, unlocked: unlock } : achievement)) };
      page.noteAchievements(game.appid, achievementProgress(data.achievements));
      for (const name of outcome.changed) selected.delete(name);
      const text = changeText(outcome, unlock);
      if (outcome.changed.length) toast.success(text);
      else toast.error(text || "Nothing was changed.");
    } catch (err) {
      toast.error(messageOf(err));
    } finally {
      busy = null;
    }
  }

  async function unlockAll() {
    const names = namesToChange(list, true);
    const ok = await confirm({
      title: `Unlock ${plural(names.length, "achievement")}?`,
      message: `Every locked achievement in ${game.name} is unlocked now. They show on your Steam profile with today's date.`,
      confirmLabel: "Unlock all",
    });
    if (ok) await change(names, true, "unlock-all");
  }

  async function lock(names: string[], what: string) {
    const ok = await confirm({
      title: `Lock ${plural(names.length, "achievement")}?`,
      message: `Steam forgets when you unlocked ${names.length === 1 ? "it" : "them"}. Unlocking again gives today's date, so this cannot be undone.`,
      confirmLabel: names.length === 1 ? "Lock it" : "Lock them",
      danger: true,
    });
    if (ok) await change(names, false, what);
  }

  function pick(name: string) {
    if (selected.has(name)) selected.delete(name);
    else selected.add(name);
  }

  function pickShown() {
    for (const achievement of shown) {
      if (allShown) selected.delete(achievement.name);
      else selected.add(achievement.name);
    }
  }

  const iconOf = (achievement: Achievement) => (achievement.unlocked ? achievement.icon : (achievement.iconGray ?? achievement.icon));
  /** The rarer, the brighter. */
  const tone = (percent: number | null) => ({ "Very rare": "warn", Rare: "info" } as Record<string, "warn" | "info">)[rarity(percent)] ?? "plain";

  onMount(() => {
    void load();
    requestAnimationFrame(() => search?.focus());
  });
</script>

<Dialog title="Achievements in {game.name}" width={1060} height={760} busy={!!busy} {onclose}>
  <div class="two">
    <aside>
      <div class="cover">
        {#if covers[cover]}<img src={covers[cover]} alt="" onerror={() => (cover += 1)} />{:else}<Gamepad2 size={30} />{/if}
      </div>
      <div class="ring" class:full={data && progress.total > 0 && progress.unlocked === progress.total}>
        <svg viewBox="0 0 80 80" aria-hidden="true">
          <circle class="track" cx="40" cy="40" r={RADIUS} />
          <circle class="fill" cx="40" cy="40" r={RADIUS} stroke-dasharray={CIRCLE} stroke-dashoffset={CIRCLE * (1 - progress.percent / 100)} />
        </svg>
        <strong>{data ? `${progress.percent}%` : "–"}</strong>
      </div>
      <p class="how-many">{#if data}{progress.unlocked} of {progress.total} unlocked{:else if loading}Reading from Steam…{:else}Not read{/if}</p>
      <button class="btn" type="button" disabled={!data || !!busy || counts.locked === 0} onclick={unlockAll}>
        {#if busy === "unlock-all"}<LoaderCircle class="spin" size={15} />{:else}<LockOpen size={15} />{/if} Unlock all
      </button>
      <button class="btn" type="button" disabled={!data || !!busy || counts.unlocked === 0} onclick={() => lock(namesToChange(list, false), "lock-all")}>
        {#if busy === "lock-all"}<LoaderCircle class="spin" size={15} />{:else}<Lock size={15} />{/if} Lock all
      </button>
      <label>
        <input class="switch" type="checkbox" checked={auto} disabled={!page.settings} onchange={() => page.toggleAchievementGame(game.appid)} />
        Unlock the rest by itself
      </label>
      <p>{auto ? "One at a time, 5 to 30 minutes apart, while Achievements is started." : "Off: nothing in this game changes unless you ask here."}</p>
      <p class="last">Steam shows this game as running for a moment while MYLE reads or changes them.</p>
    </aside>

    <section>
      <div class="tools">
        <span class="search"><SearchField label="Search achievements" bind:value={query} bind:input={search} /></span>
        <div class="filters" role="group" aria-label="Show">
          {#each FILTERS as option (option.value)}
            <button class="chip" class:active={filter === option.value} type="button" aria-pressed={filter === option.value} onclick={() => (filter = option.value)}>{option.label}<span class="count">{counts[option.value]}</span></button>
          {/each}
        </div>
        <Select bind:value={sort} options={ACHIEVEMENT_SORTS} ariaLabel="Sort achievements" align="end" />
      </div>

      {#if selected.size}
        <div class="picked" role="toolbar" aria-label="Selected achievements" transition:fly={{ y: 14, duration: 160 }}>
          <span>{plural(selected.size, "achievement")} selected</span>
          <button class="btn small" type="button" disabled={!!busy} onclick={() => selected.clear()}>Clear</button>
          <button class="btn small" type="button" disabled={!!busy || !lockPicked.length} onclick={() => lock(lockPicked, "selected")}><Lock size={13} /> Lock</button>
          <button class="btn small primary" type="button" disabled={!!busy || !unlockPicked.length} onclick={() => change(unlockPicked, true, "selected")}>
            {#if busy === "selected"}<LoaderCircle class="spin" size={13} />{:else}<LockOpen size={13} />{/if} Unlock
          </button>
        </div>
      {/if}

      <div class="list" class:with-bar={selected.size > 0} aria-busy={loading}>
        {#if loading && !data}
          <Skeleton shape="list" count={8} label="Reading the achievements from Steam" />
        {:else if error}
          <Banner tone="bad">{error}{#snippet actions()}<button class="btn small" type="button" onclick={load}>Try again</button>{/snippet}</Banner>
        {:else if !list.length}
          <EmptyState icon={Trophy} title="{game.name} has no achievements" />
        {:else}
          <div class="list-head">
            <label><input class="check" type="checkbox" checked={allShown} disabled={!shown.length} onchange={pickShown} /> Select {shown.length === list.length ? "all" : "these"}</label>
            {#if data && !data.described}<span>Steam's descriptions could not be read, so only names show.</span>{/if}
          </div>
          {#if !shown.length}
            <EmptyState icon={Trophy} title="No achievement matches" />
          {:else}
            <ul>
              {#each shown as achievement (achievement.name)}
                {@const icon = iconOf(achievement)}
                <li class:unlocked={achievement.unlocked} class:chosen={selected.has(achievement.name)}>
                  <input class="check" type="checkbox" checked={selected.has(achievement.name)} aria-label={`Select ${achievement.title}`} onchange={() => pick(achievement.name)} />
                  <span class="icon">
                    {#if icon}<img src={icon} alt="" loading="lazy" decoding="async" />{:else}<Trophy size={18} />{/if}
                    {#if achievement.unlocked}<span class="tick" aria-hidden="true"><Check size={10} strokeWidth={3.2} /></span>{/if}
                  </span>
                  <div class="text">
                    <strong>{achievement.title}{#if achievement.hidden}<Badge icon={EyeOff} title="Steam keeps this one hidden from other players until it is unlocked">Hidden</Badge>{/if}</strong>
                    {#if achievement.description}<p>{achievement.description}</p>{/if}
                  </div>
                  {#if achievement.percent !== null}<Badge tone={tone(achievement.percent)} title="{percentText(achievement.percent)} of players have it">{percentText(achievement.percent)} · {rarity(achievement.percent)}</Badge>{:else}<span></span>{/if}
                  <button
                    class="icon-btn"
                    type="button"
                    disabled={!!busy}
                    title={achievement.unlocked ? "Lock" : "Unlock"}
                    aria-label={achievement.unlocked ? `Lock ${achievement.title}` : `Unlock ${achievement.title}`}
                    onclick={() => (achievement.unlocked ? lock([achievement.name], achievement.name) : change([achievement.name], true, achievement.name))}
                  >
                    {#if busy === achievement.name}<LoaderCircle class="spin" size={15} />{:else if achievement.unlocked}<Lock size={15} />{:else}<LockOpen size={15} />{/if}
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </div>
    </section>
  </div>
</Dialog>

<style>
  .two { display: grid; grid-template-columns: 236px minmax(0, 1fr); min-height: 0; border-top: 1px solid var(--line); }

  aside { display: flex; flex-direction: column; align-items: center; gap: 10px; min-height: 0; padding: 18px; overflow-y: auto; border-right: 1px solid var(--line); text-align: center; }

  aside > * { flex: none; }

  .cover { display: grid; place-items: center; width: 118px; aspect-ratio: 2 / 3; overflow: hidden; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); color: var(--text-3); }

  .cover img { display: block; width: 100%; height: 100%; object-fit: cover; }

  .ring { position: relative; display: grid; place-items: center; width: 84px; height: 84px; }

  .ring svg { position: absolute; inset: 0; width: 100%; height: 100%; transform: rotate(-90deg); }

  .ring circle { fill: none; stroke-width: 7; }

  .ring .track { stroke: rgb(255 255 255 / 0.08); }

  .ring .fill { stroke: var(--accent); stroke-linecap: round; transition: stroke-dashoffset var(--dur-slow) var(--ease-out); }

  .ring.full .fill { stroke: var(--ok); }

  .ring strong { font-size: var(--fs-xl); font-variant-numeric: tabular-nums; }

  aside p { width: 100%; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.45; text-align: left; }

  aside .how-many { color: var(--text-2); font-size: var(--fs-md); text-align: center; }

  aside .btn { width: 100%; }

  aside label { display: flex; align-items: center; gap: 10px; width: 100%; margin-top: 6px; padding-top: 14px; border-top: 1px solid var(--line); font-size: var(--fs-md); text-align: left; cursor: pointer; }

  aside .last { margin-top: auto; padding-top: 8px; }

  section { position: relative; display: flex; flex-direction: column; min-width: 0; min-height: 0; }

  .tools { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 12px 16px; }

  .search { display: flex; flex: 1 1 200px; min-width: 160px; }

  .filters { display: flex; gap: 6px; }

  /* Over the list's bottom, out of the flow: picking a row never moves the rows under the pointer. */
  .picked { position: absolute; right: 16px; bottom: 16px; left: 16px; z-index: 2; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 10px 8px 16px; border: 1px solid var(--panel-border); border-radius: var(--radius-sm); background: var(--float-bg); box-shadow: var(--elev-3); font-size: var(--fs-md); }

  .picked span { margin-right: auto; font-weight: 600; }

  .list { flex: 1; min-height: 0; padding: 0 16px 16px; overflow-y: auto; }

  .list.with-bar { padding-bottom: 76px; }

  .list-head { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px; padding: 4px 10px 8px; color: var(--text-3); font-size: var(--fs-sm); }

  .list-head label { display: flex; align-items: center; gap: 11px; cursor: pointer; }

  ul { display: grid; gap: 2px; margin: 0; padding: 0; list-style: none; }

  li { display: grid; grid-template-columns: auto auto minmax(0, 1fr) auto auto; align-items: center; gap: 13px; padding: 8px 10px; border-radius: var(--radius-sm); content-visibility: auto; contain-intrinsic-size: auto 60px; }

  li:hover { background: var(--hover); }

  li.chosen { background: var(--selected); }

  .icon { position: relative; display: grid; place-items: center; width: 44px; height: 44px; border-radius: var(--radius-sm); background: var(--well); color: var(--text-3); }

  .icon img { display: block; width: 44px; height: 44px; border-radius: var(--radius-sm); }

  /* Some games' "locked" icons are in colour too. */
  li:not(.unlocked) .icon img { filter: grayscale(1); opacity: 0.75; }

  .tick { position: absolute; right: -4px; bottom: -4px; display: grid; place-items: center; width: 17px; height: 17px; border-radius: 50%; background: var(--ok); color: #10261a; box-shadow: 0 0 0 2px var(--bg-1); }

  .text { min-width: 0; }

  .text strong { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; font-size: var(--fs-md); line-height: 1.3; }

  li:not(.unlocked) .text strong { color: var(--text-2); }

  .text p { margin-top: 1px; color: var(--text-3); font-size: var(--fs-sm); line-height: 1.4; overflow-wrap: anywhere; }

  @media (max-width: 820px) {
    .two { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); }
    aside { flex-flow: row wrap; justify-content: center; border-right: 0; border-bottom: 1px solid var(--line); }
    aside .btn { width: auto; }
    .cover,
    aside p { display: none; }
  }

  @media (prefers-reduced-motion: reduce) {
    .ring .fill { transition: none; }
  }
</style>
