<script lang="ts">
  /* The browsers of this PC, and which of them reach MYLE. Pressing one opens how to set it up. */
  import Globe from "@lucide/svelte/icons/globe";
  import Puzzle from "@lucide/svelte/icons/puzzle";
  import { browserIcon, browserProblem, browserState } from "../password-manager/browsers";
  import BrowserFilling from "../password-manager/BrowserFilling.svelte";
  import Panel from "./Panel.svelte";
  import { CARDS, search } from "./search.svelte";
  import { settingsState as s } from "./state.svelte";

  let settingUp = $state(false);

  const setup = $derived(s.browsers);
  const browsers = $derived(setup?.installedBrowsers ?? []);
  const trouble = $derived(s.browsersError || browserProblem(setup)?.title);

  /** What the extension does for the user, or what is in its way. */
  const detail = $derived.by(() => {
    if (trouble) return trouble;
    if (!setup) return "Looking for your browsers…";
    if (!setup.enabled) return "Turned off: MYLE does not fill in on websites.";
    if (!browsers.length) return "No browser it works with was found on this PC.";
    return browsers.some((browser) => browser.contact) ? "Fills in your logins on websites." : "Add it to your browser, and MYLE fills in on websites.";
  });

  /** So that no browser is left alone in the last row. */
  const columns = $derived(browsers.length <= 3 ? browsers.length || 1 : browsers.length === 4 ? 2 : browsers.length <= 6 ? 3 : 4);

  function close() {
    settingUp = false;
    void s.loadBrowsers();
  }
</script>

<Panel icon={Puzzle} title="Browser extension" {detail} problem={!!trouble} area="browser" away={search.away(CARDS.browser)}>
  {#snippet aside()}<button class="btn small" onclick={() => (settingUp = true)}>Set up</button>{/snippet}
  <div class="browsers" class:paused={setup && !setup.enabled} style:--columns={columns}>
    {#each browsers as browser (browser.name)}
      {@const icon = browserIcon(browser.name)}
      {@const state = browserState(browser, setup?.bundledVersion ?? null)}
      <button class="browser" onclick={() => (settingUp = true)}>
        {#if icon}<img src={icon} width="26" height="26" alt="" draggable="false" />{:else}<Globe size={24} strokeWidth={1.6} />{/if}
        <span>
          <strong>{browser.name}</strong>
          <small class={state.tone}>{state.label}</small>
        </span>
      </button>
    {/each}
  </div>
</Panel>

{#if settingUp}<BrowserFilling onclose={close} />{/if}

<style>
  /* They fill the card, up to a point. */
  .browsers { display: grid; flex: 1; grid-template-columns: repeat(auto-fit, minmax(max(116px, 100% / var(--columns) - 8px), 1fr)); grid-auto-rows: minmax(48px, 76px); gap: 8px; transition: opacity var(--dur-med); }

  .paused { opacity: 0.5; }

  .browser { display: flex; align-items: center; gap: 10px; min-width: 0; padding: 9px 10px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); text-align: left; transition: background var(--dur-fast), scale 140ms var(--ease-out); }

  .browser:hover { background: color-mix(in srgb, var(--text-1) 5%, var(--well)); }

  .browser > :global(:is(img, svg)) { flex: none; }

  .browser span { display: grid; min-width: 0; }

  strong,
  small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  strong { font-size: var(--fs-md); line-height: 1.3; }

  small { color: var(--text-3); font-size: var(--fs-xs); }

  .ok { color: var(--ok); }

  .warn { color: var(--warn); }

  /* A column of its own: large, each under its logo. */
  @container room (min-width: 1900px) {
    .browsers { grid-auto-rows: minmax(76px, 150px); }

    .browser { flex-direction: column; justify-content: center; text-align: center; }

    .browser > :global(:is(img, svg)) { width: 46px; height: 46px; }
  }
</style>
