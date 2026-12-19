<script lang="ts">
  // Discord Quests: what Discord is offering, what is running, and the engine's
  // own record. Everything visual is MYLE's: the same panels, chips and buttons
  // as the rest of the app.
  import { onMount } from "svelte";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import CircleAlert from "@lucide/svelte/icons/circle-alert";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import ListFilter from "@lucide/svelte/icons/list-filter";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import ScrollText from "@lucide/svelte/icons/scroll-text";
  import Search from "@lucide/svelte/icons/search";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Select from "../../../lib/components/Select.svelte";
  import ActiveSessionHud from "./ActiveSessionHud.svelte";
  import ActivityDrawer from "./ActivityDrawer.svelte";
  import AuthModal from "./AuthModal.svelte";
  import QuestCard from "./QuestCard.svelte";
  import QuestHeader from "./QuestHeader.svelte";
  import { STATUS_TABS, TYPE_OPTIONS, restrictionOf, taskGroup } from "./model";
  import { discordQuests } from "./state.svelte";

  let now = $state(Math.floor(Date.now() / 1000));
  let hud = $state<HTMLDivElement>();
  /** The last session state seen, so a start scrolls to the live card once. */
  let wasRunning: boolean | null = null;

  // Starting a quest from a card halfway down the list must show what began.
  $effect(() => {
    const running = discordQuests.session?.state !== null && discordQuests.session?.state !== undefined;
    if (running && wasRunning === false) {
      hud?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
    wasRunning = running;
  });

  const counts = $derived(discordQuests.counts);
  const visible = $derived(discordQuests.visible);
  const quests = $derived(discordQuests.quests);
  const hasToken = $derived(discordQuests.hasToken);
  const presence = $derived(discordQuests.presence);
  const account = $derived(discordQuests.account);
  const restriction = $derived(restrictionOf(discordQuests.access, now));
  const needsProcess = $derived(visible.some((quest) => taskGroup(quest.task) === "play" || taskGroup(quest.task) === "stream"));
  const showSkeleton = $derived(discordQuests.loading && quests.length === 0);
  const refused = $derived(discordQuests.tokenRefused && !discordQuests.loading);
  const showError = $derived(!!discordQuests.error && quests.length === 0 && hasToken && !discordQuests.loading);

  onMount(() => {
    void discordQuests.attach();
    void discordQuests.load();
    const clock = window.setInterval(() => (now = Math.floor(Date.now() / 1000)), 1000);
    const presenceTick = window.setInterval(() => void discordQuests.refreshPresence(), 20_000);
    return () => {
      clearInterval(clock);
      clearInterval(presenceTick);
      discordQuests.detach();
    };
  });

  function clearFilters() {
    discordQuests.tab = "all";
    discordQuests.type = "all";
    discordQuests.search = "";
  }
</script>

<div class="page">
  <QuestHeader />

  {#if !hasToken}
    <section class="onboarding surface">
      <span class="spark"><Sparkles size={22} /></span>
      <div class="copy">
        <h2>Connect Discord first</h2>
        <p>
          MYLE needs your Discord account's own token to see your quests and report progress for them. It is kept
          sealed on this PC, and you can remove it at any time from the account button.
        </p>
        <ol>
          <li>Copy the <strong>authorization</strong> value from a request Discord makes in your browser.</li>
          <li>Paste it here, next to a short warning about what it means for your account.</li>
          <li>Every quest Discord offers that can be finished from a PC is then one click away.</li>
        </ol>
      </div>
      <button class="btn primary" onclick={() => (discordQuests.authOpen = true)}>
        <KeyRound size={15} />Set up token
      </button>
    </section>
  {:else}
    <div class="hud-slot" bind:this={hud}>
      <ActiveSessionHud {now} />
    </div>

    {#if discordQuests.error && quests.length > 0}
      <div class="alert surface" role="alert">
        <CircleAlert size={15} />
        <span>{discordQuests.error}</span>
        <button class="btn small" onclick={() => void discordQuests.refreshQuests()}>Retry</button>
      </div>
    {/if}

    {#if discordQuests.session?.lastError}
      <div class="alert surface warn" role="status">
        <CircleAlert size={15} />
        <span>{discordQuests.session.lastError}</span>
      </div>
    {/if}

    {#if presence && !presence.ipc && needsProcess}
      <div class="alert surface quiet" role="status">
        <CircleAlert size={15} />
        <span>
          {presence.note ?? "Discord's Rich Presence pipe did not answer."}
          PC and mobile video quests work without it; game and stream quests still need Discord open.
        </span>
      </div>
    {/if}

    <div class="toolbar">
      <div class="tabs" role="tablist" aria-label="Quest status">
        {#each STATUS_TABS as tab (tab.id)}
          <button
            class="chip tab"
            class:active={discordQuests.tab === tab.id}
            role="tab"
            aria-selected={discordQuests.tab === tab.id}
            onclick={() => (discordQuests.tab = tab.id)}
          >
            {tab.label}
            <span class="count">{counts[tab.id]}</span>
          </button>
        {/each}
      </div>

      <div class="filters">
        <Select
          bind:value={discordQuests.type}
          options={TYPE_OPTIONS}
          ariaLabel="Quest type"
          size="sm"
          minWidth="132px"
        />
        <label class="search">
          <Search size={13} />
          <input
            class="input"
            type="search"
            placeholder="Search quests…"
            bind:value={discordQuests.search}
            aria-label="Search quests"
          />
        </label>
        <button
          class="chip settled"
          class:active={discordQuests.showSettled}
          aria-pressed={discordQuests.showSettled}
          title={discordQuests.showSettled ? "Hide claimed and expired quests" : "Show claimed and expired quests"}
          onclick={() => (discordQuests.showSettled = !discordQuests.showSettled)}
        >
          {#if discordQuests.showSettled}
            Hide claimed &amp; expired
          {:else}
            Show claimed &amp; expired
            {#if discordQuests.hidden > 0}<span class="count">{discordQuests.hidden}</span>{/if}
          {/if}
        </button>
        <button
          class="chip settled"
          class:active={discordQuests.showUnsupported}
          aria-pressed={discordQuests.showUnsupported}
          title={discordQuests.showUnsupported
            ? "Hide the quests only Discord can finish"
            : "Show the quests only Discord can finish: activities and consoles"}
          onclick={() => (discordQuests.showUnsupported = !discordQuests.showUnsupported)}
        >
          {#if discordQuests.showUnsupported}
            Hide activities
          {:else}
            Show activities
            {#if discordQuests.unsupported > 0}<span class="count">{discordQuests.unsupported}</span>{/if}
          {/if}
        </button>
        <button
          class="chip activity"
          class:active={discordQuests.activityOpen}
          aria-expanded={discordQuests.activityOpen}
          onclick={() => (discordQuests.activityOpen = !discordQuests.activityOpen)}
        >
          <ScrollText size={13} />Activity
          {#if discordQuests.logs.length > 0}<span class="count">{discordQuests.logs.length}</span>{/if}
        </button>
      </div>
    </div>

    {#if showSkeleton}
      <div class="grid" aria-hidden="true">
        {#each Array(6) as _, index (index)}
          <div class="skeleton surface">
            <div class="sk-art shimmer"></div>
            <div class="sk-body">
              <div class="sk-line shimmer"></div>
              <div class="sk-line short shimmer"></div>
              <div class="sk-bar shimmer"></div>
            </div>
          </div>
        {/each}
      </div>
      <p class="loading-note"><LoaderCircle size={14} class="spin" />Reading your quests from Discord…</p>
    {:else if refused}
      <div class="state surface warn" role="alert">
        <KeyRound size={20} />
        <div>
          <strong>Discord ended this sign-in</strong>
          <p>
            It happens after signing out in the browser the token came from, after a password change, or when Discord
            closes the session itself. Connect again and {discordQuests.autoPilot ? "Auto-Pilot goes on by itself" : "your quests come back"}.
          </p>
        </div>
        <button class="btn small primary" onclick={() => (discordQuests.authOpen = true)}>Connect again</button>
      </div>
    {:else if showError}
      <div class="state surface" role="alert">
        <CircleAlert size={20} />
        <div>
          <strong>Your quests could not be read</strong>
          <p>{discordQuests.error}</p>
        </div>
        <button class="btn small" onclick={() => void discordQuests.load(true)}>Try again</button>
      </div>
    {:else if quests.length === 0}
      {#if restriction}
        <div class="state surface warn" role="status">
          <TriangleAlert size={20} />
          <div>
            <strong>{restriction.title}</strong>
            <p>{restriction.text}</p>
          </div>
          <button class="btn small" disabled={discordQuests.refreshing} onclick={() => void discordQuests.refreshQuests()}>
            <RefreshCw size={13} class={discordQuests.refreshing ? "spin" : ""} />Ask again
          </button>
        </div>
      {:else}
        <div class="state surface">
          <Sparkles size={20} />
          <div>
            <strong>
              No quests returned for {account ? `@${account.username}` : "this account"}
            </strong>
            <p>
              The latest response contained an empty quest list. Refresh to check again.
            </p>
          </div>
          <button class="btn small" disabled={discordQuests.refreshing} onclick={() => void discordQuests.refreshQuests()}>
            <RefreshCw size={13} class={discordQuests.refreshing ? "spin" : ""} />Ask again
          </button>
        </div>
      {/if}
    {:else if !discordQuests.showSettled && discordQuests.base.length === 0}
      <div class="state surface">
        <CheckCheck size={20} />
        <div>
          <strong>
            {#if discordQuests.unsupported > 0}
              Nothing here can be finished from this PC
            {:else}
              Every quest left is claimed or expired
            {/if}
          </strong>
          <p>
            {#if discordQuests.unsupported > 0}
              {discordQuests.unsupported === 1 ? "One quest needs" : `${discordQuests.unsupported} quests need`} Discord
              itself — an activity or a console — so they are hidden. Everything this page can finish is done.
            {:else}
              {discordQuests.hidden === 1 ? "One quest is" : `${discordQuests.hidden} quests are`} hidden because their
              reward is claimed or their time is up. Nothing is waiting for you.
            {/if}
          </p>
        </div>
        <div class="state-actions">
          {#if discordQuests.unsupported > 0}
            <button class="btn small" onclick={() => (discordQuests.showUnsupported = true)}>Show activities</button>
          {/if}
          {#if discordQuests.hidden > 0}
            <button class="btn small" onclick={() => (discordQuests.showSettled = true)}>Show claimed &amp; expired</button>
          {/if}
        </div>
      </div>
    {:else if visible.length === 0}
      <div class="state surface">
        <ListFilter size={20} />
        <div>
          <strong>Nothing matches these filters</strong>
          <p>
            There {discordQuests.base.length === 1 ? "is 1 quest" : `are ${discordQuests.base.length} quests`} here,
            just none of them under this tab, type or search.
            {#if !discordQuests.showSettled && discordQuests.hidden > 0}
              A further {discordQuests.hidden} claimed or expired {discordQuests.hidden === 1 ? "quest is" : "quests are"} hidden.
            {/if}
          </p>
        </div>
        <div class="state-actions">
          {#if !discordQuests.showSettled && discordQuests.hidden > 0}
            <button class="btn small" onclick={() => (discordQuests.showSettled = true)}>Show hidden</button>
          {/if}
          <button class="btn small" onclick={clearFilters}>Clear filters</button>
        </div>
      </div>
    {:else}
      <div class="grid">
        {#each visible as quest (quest.id)}
          <QuestCard {quest} {now} />
        {/each}
      </div>
    {/if}

    {#if discordQuests.activityOpen}
      <ActivityDrawer />
    {/if}
  {/if}
</div>

{#if discordQuests.authOpen}
  <AuthModal />
{/if}

<style>
  .page {
    min-width: 0;
  }

  /* The live card's slot: empty when nothing runs, and the anchor a start scrolls to. */
  .hud-slot {
    scroll-margin-top: 12px;
  }

  .onboarding {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 16px;
    align-items: center;
    padding: 20px;
    border-radius: var(--radius-lg);
  }

  .spark {
    display: grid;
    place-items: center;
    width: 46px;
    height: 46px;
    border: 1px solid rgb(var(--accent-rgb) / 0.24);
    border-radius: 14px;
    background: linear-gradient(160deg, rgb(var(--accent-rgb) / 0.2), rgb(var(--accent-rgb) / 0.05));
    color: rgb(var(--accent-soft-rgb));
  }

  .copy h2 {
    font-size: 16px;
  }

  .copy p {
    margin-top: 4px;
    color: var(--text-2);
    font-size: 12px;
    line-height: 1.5;
    max-width: 74ch;
  }

  .copy ol {
    display: grid;
    gap: 3px;
    margin: 9px 0 0;
    padding-left: 18px;
    color: var(--text-3);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .copy li::marker {
    color: rgb(var(--accent-soft-rgb));
  }

  .copy strong {
    color: var(--text-2);
  }

  .alert {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-bottom: 12px;
    padding: 9px 12px;
    color: var(--text-2);
    font-size: 11.5px;
    line-height: 1.45;
  }

  .alert :global(svg) {
    flex: none;
  }

  .alert span {
    flex: 1;
  }

  .alert.warn {
    border-color: rgb(245 180 84 / 0.24);
    color: rgb(255 205 126 / 0.88);
  }

  /* The filters stay reachable while the grid scrolls: a long list should
     never make the user scroll back up to change a tab. */
  .toolbar {
    position: sticky;
    top: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 10px;
    margin: 0 0 12px;
    padding: 9px 11px;
    border: 1px solid var(--glass-border);
    border-radius: 13px;
    background: var(--surface-fill);
    box-shadow: var(--panel-depth);
  }

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .tab {
    height: 28px;
    padding: 0 11px;
    font-size: 11.5px;
  }

  .filters {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .search {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .search :global(svg) {
    position: absolute;
    left: 9px;
    color: var(--text-3);
    pointer-events: none;
  }

  .search .input {
    width: 190px;
    height: 28px;
    padding-left: 28px;
    font-size: 12px;
    border-radius: 8px;
  }

  .activity {
    height: 28px;
    font-size: 11.5px;
  }

  .settled {
    height: 28px;
    font-size: 11.5px;
    color: var(--text-3);
  }

  .settled.active {
    color: rgb(var(--accent-soft-rgb));
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 12px;
  }

  .skeleton {
    display: grid;
    overflow: hidden;
    border-radius: var(--radius-lg);
  }

  .sk-art {
    height: 92px;
    border-radius: 0;
  }

  .sk-body {
    display: grid;
    gap: 8px;
    padding: 12px;
  }

  .sk-line {
    height: 12px;
    width: 72%;
  }

  .sk-line.short {
    width: 44%;
    height: 10px;
  }

  .sk-bar {
    height: 6px;
    margin-top: 6px;
  }

  .loading-note {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-top: 12px;
    color: var(--text-3);
    font-size: 11.5px;
  }

  .state {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 18px;
    color: var(--text-2);
  }

  .state :global(svg) {
    flex: none;
    color: var(--text-3);
  }

  .state strong {
    display: block;
    color: var(--text-1);
    font-size: 13px;
  }

  .state p {
    margin-top: 2px;
    color: var(--text-3);
    font-size: 11.5px;
    line-height: 1.45;
    max-width: 76ch;
  }

  .state > div {
    flex: 1;
    min-width: 0;
  }

  .state-actions {
    display: flex;
    gap: 7px;
    flex: none;
  }

  .state.warn :global(svg) {
    color: #ffd9a8;
  }

  .state.warn {
    border-color: rgb(245 180 84 / 0.24);
  }

  @media (max-width: 760px) {
    .onboarding {
      grid-template-columns: 1fr;
    }

    .search .input {
      width: 140px;
    }
  }
</style>
