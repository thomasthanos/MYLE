<script lang="ts">
  // The owner's Steam section, in four parts across the top. The backend does the work; see backend/src/steam_automation/.
  import { onMount } from "svelte";
  import Award from "@lucide/svelte/icons/award";
  import Gamepad2 from "@lucide/svelte/icons/gamepad-2";
  import ClipboardList from "@lucide/svelte/icons/clipboard-list";
  import Layers from "@lucide/svelte/icons/layers";
  import Package from "@lucide/svelte/icons/package";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Popover from "../../../lib/components/Popover.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { plural, waitingText } from "./model";
  import { steamAutomationState as page, type View } from "./state.svelte";
  import Achievements from "./views/Achievements.svelte";
  import Cards from "./views/Cards.svelte";
  import Games from "./views/Games.svelte";
  import Inventory from "./views/Inventory.svelte";
  import SteamSignIn from "./SteamSignIn.svelte";

  const status = $derived(page.status);
  const ready = $derived(status?.ready ?? false);
  const connected = $derived(ready && !!status?.communityOk && !status?.storeStale);
  const paused = $derived(page.settings?.paused ?? false);
  const banner = $derived(waitingText(status?.waiting ?? null));
  const runningGames = $derived(
    (status?.running ?? []).map((appid) => {
      const game = page.library?.find((entry) => entry.appid === appid);
      return { appid, name: game?.name ?? `Game ${appid}`, art: game?.headerUrl ?? null };
    }),
  );
  const activity = $derived([...(status?.activity ?? [])].reverse().slice(0, 30));
  const counts = $derived<Record<View, number | null>>({
    games: page.library?.length ?? null,
    cards: page.drops ? page.drops.reduce((sum, game) => sum + game.drops, 0) : null,
    achievements: page.settings?.achievementGames.length || null,
    inventory: page.inventory?.length ?? null,
  });
  const tabs = $derived([
    { id: "games", label: "Games", icon: Gamepad2, count: counts.games },
    { id: "cards", label: "Card farming", icon: Layers, count: counts.cards },
    { id: "achievements", label: "Achievements", icon: Award, count: counts.achievements },
    { id: "inventory", label: "Inventory", icon: Package, count: counts.inventory },
  ] as const satisfies readonly { id: View; label: string; icon: unknown; count: number | null }[]);
  const runningText = $derived(runningGames.length === 1 ? runningGames[0].name : plural(runningGames.length, "game"));

  const time = (at: number) => new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeStyle: "short" }).format(new Date(at * 1000));

  onMount(() => {
    const session = page;
    session.start();
    return () => session.stop();
  });
</script>

<div class="sa">
  <PageHeader title="Steam Automation" subtitle="Adds playtime, collects trading cards, unlocks achievements and sells what you have twice.">
    <span class="page-status" title={ready && status?.steamRunning ? "The Steam app is open on this PC" : "Open the Steam app on this PC"}><span class="light" class:on={ready && status?.steamRunning}></span>{ready ? (status?.steamRunning ? "Steam is open" : "Steam is closed") : page.error ? "Not checked" : "Starting…"}</span>
    {#if connected}<span class="page-status" title="The Steam account MYLE acts for"><span class="light on"></span>{status?.steamAccount ? `Signed in as ${status.steamAccount}` : "Signed in"}</span>{/if}
    <button class="btn" type="button" title={paused ? "Let everything run again" : "Stop everything until you press Resume"} onclick={() => void page.setPaused(!paused)}>{#if paused}<Play size={14} /> Resume{:else}<Pause size={14} /> Pause{/if}</button>
    <Popover align="end">
      {#snippet trigger({ toggle, open })}
        <button class="btn square" type="button" aria-label="What MYLE has done" title="What MYLE has done" aria-expanded={open} onclick={toggle}><ClipboardList size={15} /></button>
      {/snippet}
      {#snippet children()}
        <div class="activity menu">
          {#each activity as entry, index (index)}
            <div class="entry"><time>{time(entry.at)}</time><span>{entry.text}</span></div>
          {:else}
            <p>Nothing yet. What happens will be written here.</p>
          {/each}
        </div>
      {/snippet}
    </Popover>
  </PageHeader>

  <Tabs group="steam" label="Steam Automation" {tabs} value={page.view} onchange={(view) => (page.view = view)} />

  <div class="main" id="steam-{page.view}-panel" role="tabpanel" aria-labelledby="steam-{page.view}-tab">
    {#if page.error || page.settingsError}
      <Banner tone="bad">{page.error ?? page.settingsError}{#snippet actions()}<button class="btn small" type="button" onclick={() => void page.retry()}>Try again</button>{/snippet}</Banner>
    {/if}
    {#if page.actionError}<Banner tone="bad" ondismiss={() => (page.actionError = null)}>{page.actionError}</Banner>{/if}
    {#if banner}<Banner tone="warn">{banner}</Banner>{/if}
    {#if status?.purchaseDatesUnknown}<Banner tone="warn">Purchase dates could not be read, so games under 2 hours are left alone for now.</Banner>{/if}
    {#if page.waitingConfirmation > 0}<Banner title="{plural(page.waitingConfirmation, 'listing')} waiting for you in Steam Guard">Confirm {page.waitingConfirmation === 1 ? "it" : "them"} on your phone. MYLE never approves these for you.</Banner>{/if}

    {#if page.job}
      <div class="strip surface">
        <div class="line"><strong>{page.job.label}</strong><span class="what">{page.job.progress.done} of {page.job.total}</span><button class="btn small" type="button" onclick={() => page.stopJob()}>Stop</button></div>
        <ProgressBar value={page.job.progress.done / page.job.total} label={page.job.label} />
      </div>
    {/if}

    {#if runningGames.length > 0}
      <div class="strip surface">
        <div class="line">
          <span class="light on"></span>
          <strong>Running now</strong>
          <span class="faces">{#each runningGames.slice(0, 6) as game (game.appid)}{#if game.art}<img src={game.art} alt="" title={game.name} />{/if}{/each}</span>
          <span class="what">{runningText}</span>
          <button class="btn small" type="button" onclick={() => void page.stopAll()}>Stop all</button>
        </div>
      </div>
    {/if}

    {#if ready && !connected}
      <SteamSignIn />
    {:else if page.view === "games"}
      <Games />
    {:else if page.view === "cards"}
      <Cards />
    {:else if page.view === "achievements"}
      <Achievements />
    {:else}
      <Inventory />
    {/if}
  </div>
</div>

<style>
  .sa { display: flex; flex: 1; flex-direction: column; min-height: 0; }

  .square { width: var(--btn-h); padding: 0; }

  .light { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--idle); }

  .light.on { background: var(--ok); }

  .main { display: flex; flex: 1; flex-direction: column; gap: 14px; min-width: 0; min-height: 0; margin-right: calc(-1 * var(--side-room, 0px)); padding: 14px 8px 8px 0; overflow-y: auto; }

  .main > :global(*) { flex: none; }

  .strip { display: grid; gap: 9px; padding: 10px 10px 10px 16px; }

  .line { display: flex; align-items: center; gap: 11px; min-width: 0; font-size: var(--fs-md); }

  .faces { display: inline-flex; gap: 5px; }

  .faces img { width: 48px; aspect-ratio: 460 / 215; border-radius: var(--radius-xs); object-fit: cover; }

  .what { flex: 1; min-width: 0; overflow: hidden; color: var(--text-2); white-space: nowrap; text-overflow: ellipsis; }

  .activity { width: min(420px, 80vw); max-height: 340px; padding: 8px 12px; overflow-y: auto; }

  .activity p { padding: 6px 0; color: var(--text-3); font-size: var(--fs-md); }

  .entry { display: flex; gap: 12px; padding: 7px 0; color: var(--text-2); font-size: var(--fs-sm); }

  .entry + .entry { border-top: 1px solid var(--line); }

  time { flex: none; color: var(--text-3); }

  /* What the parts under the tabs share. */
  .main :global(.chips) { display: flex; flex-wrap: wrap; gap: 6px; }

  .main :global(.auto) { display: inline-flex; align-items: center; gap: 9px; color: var(--text-2); font-size: var(--fs-md); font-weight: 600; cursor: pointer; }

  .main :global(.note) { color: var(--text-3); font-size: var(--fs-md); }
</style>
