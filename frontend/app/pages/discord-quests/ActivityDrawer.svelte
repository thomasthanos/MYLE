<script lang="ts">
  // The engine's own record, and the switches that change how it runs. Folded
  // away by default so the quests have the page.
  import ScrollText from "@lucide/svelte/icons/scroll-text";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { discordQuests } from "./state.svelte";

  const logs = $derived(discordQuests.logs);
  const settings = $derived(discordQuests.settings);
  const access = $derived(discordQuests.access);
  const quests = $derived(discordQuests.quests);
  const answer = $derived(
    discordQuests.listFailed ? "Could not load the latest quest list." :
    `Quests loaded by MYLE: ${quests.length}${
      access && access.excluded > 0 ? `, ${access.excluded} left out` : ""
    }${access?.suspendedUntil ? ", quest access paused" : ""}${
      access?.enrolmentBlockedUntil ? ", new quests blocked" : ""
    }`,
  );
  const time = new Intl.DateTimeFormat(undefined, { timeStyle: "medium" });

  let scroller = $state<HTMLDivElement>();

  // Follow the newest line, as a console does.
  $effect(() => {
    logs.length;
    if (!scroller) return;
    scroller.scrollTop = scroller.scrollHeight;
  });
</script>

<section class="drawer surface" aria-label="Engine activity and settings">
  <div class="columns">
    <div class="logs">
      <header>
        <h3><ScrollText size={13} />Engine activity</h3>
        <button class="btn ghost small" disabled={logs.length === 0} onclick={() => void discordQuests.clearLogs()}>
          <Trash2 size={12} />Clear
        </button>
      </header>
      <div class="lines" bind:this={scroller}>
        {#if logs.length === 0}
          <p class="empty">Nothing yet. What the engine does appears here as it happens.</p>
        {:else}
          {#each logs as line, index (index)}
            {@const clock = time.format(new Date(line.at * 1000))}
            <p class="line {line.level}"><span class="clock">{clock}</span><span class="text">{line.text}</span></p>
          {/each}
        {/if}
      </div>
    </div>

    <div class="settings">
      <header><h3><Settings2 size={13} />How it runs</h3></header>

      <label class="row">
        <span class="copy">
          <strong>Rich Presence</strong>
          <span>Show the fake game on your Discord profile while a game quest runs.</span>
        </span>
        <input
          type="checkbox"
          class="switch"
          checked={settings?.richPresence ?? false}
          disabled={!settings || discordQuests.settingsBusy}
          onchange={(event) => void discordQuests.patchSettings({ richPresence: event.currentTarget.checked })}
        />
      </label>

      <label class="row">
        <span class="copy">
          <strong>Notify me about completed quests</strong>
          <span>One corner notice when the session ends, even while MYLE is in the tray.</span>
        </span>
        <input
          type="checkbox"
          class="switch"
          checked={settings?.notifyOnComplete ?? false}
          disabled={!settings || discordQuests.settingsBusy}
          onchange={(event) => void discordQuests.patchSettings({ notifyOnComplete: event.currentTarget.checked })}
        />
      </label>

      <label class="row">
        <span class="copy">
          <strong>Accept quests for me</strong>
          <span>Auto-Pilot accepts what is only available, because nothing is counted before Discord has the quest.</span>
        </span>
        <input
          type="checkbox"
          class="switch"
          checked={settings?.autoEnrol ?? false}
          disabled={!settings || discordQuests.settingsBusy}
          onchange={(event) => void discordQuests.patchSettings({ autoEnrol: event.currentTarget.checked })}
        />
      </label>

      <div class="row">
        <span class="copy">
          <strong>Video report every</strong>
          <span>Seconds between video timestamps. Discord ignores anything under 5.</span>
        </span>
        <input
          class="input number"
          type="number"
          min="5"
          max="60"
          step="5"
          value={settings?.videoIntervalSeconds ?? 10}
          disabled={!settings || discordQuests.settingsBusy}
          onchange={(event) =>
            void discordQuests.patchSettings({ videoIntervalSeconds: Number(event.currentTarget.value) || 10 })}
        />
      </div>

      <div class="row">
        <span class="copy">
          <strong>Check a game quest every</strong>
          <span>Seconds between looks at the progress Discord reports. It counts a game quest itself, from the game it sees running.</span>
        </span>
        <input
          class="input number"
          type="number"
          min="10"
          max="120"
          step="5"
          value={settings?.heartbeatIntervalSeconds ?? 15}
          disabled={!settings || discordQuests.settingsBusy}
          onchange={(event) =>
            void discordQuests.patchSettings({ heartbeatIntervalSeconds: Number(event.currentTarget.value) || 15 })}
        />
      </div>

      <p class="answer">{answer}</p>

      <button class="btn small cache" onclick={() => void discordQuests.clearCache()}>
        <Trash2 size={12} />Clear cached game files
      </button>
    </div>
  </div>
</section>

<style>
  .drawer {
    margin-top: 14px;
    padding: 13px 14px;
    border-radius: var(--radius-lg);
  }

  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    gap: 18px;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 8px;
  }

  h3 {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    color: var(--text-2);
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }

  h3 :global(svg) {
    color: var(--text-3);
  }

  .lines {
    height: 178px;
    overflow-y: auto;
    padding: 8px 10px;
    border: 1px solid rgb(255 255 255 / 0.06);
    border-radius: 10px;
    background: rgb(0 0 0 / 0.24);
  }

  .line {
    display: flex;
    gap: 8px;
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  .line .clock {
    flex: none;
    color: rgb(255 255 255 / 0.24);
    font-variant-numeric: tabular-nums;
  }

  .line .text {
    color: var(--text-2);
  }

  .line.warn .text {
    color: #ffd9a8;
  }

  .line.error .text {
    color: #ff9a9c;
  }

  .empty {
    color: var(--text-3);
    font-size: 11.5px;
  }

  .settings {
    display: grid;
    align-content: start;
    gap: 9px;
    min-width: 0;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 8px;
    border-bottom: 1px solid rgb(255 255 255 / 0.05);
  }

  .row:last-of-type {
    border-bottom: 0;
    padding-bottom: 0;
  }

  .copy {
    display: grid;
    gap: 1px;
    min-width: 0;
  }

  .copy strong {
    color: var(--text-1);
    font-size: 12px;
    font-weight: 600;
  }

  .copy span {
    color: var(--text-3);
    font-size: 10.75px;
    line-height: 1.4;
  }

  .number {
    width: 72px;
    flex: none;
    height: 28px;
    padding: 0 8px;
    font-size: 12px;
    font-variant-numeric: tabular-nums;
  }

  .row .switch {
    flex: none;
  }

  .cache {
    justify-self: start;
    margin-top: 2px;
  }

  .answer {
    color: var(--text-3);
    font-size: 10.5px;
    line-height: 1.4;
  }

  @media (max-width: 900px) {
    .columns {
      grid-template-columns: 1fr;
    }
  }
</style>
