<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import { errorMessage } from "../lib/errors";
  import Logo from "../lib/components/Logo.svelte";
  import ProgressBar from "../lib/components/ProgressBar.svelte";
  import UpdateProgress from "../lib/components/UpdateProgress.svelte";
  import Titlebar from "./Titlebar.svelte";
  import type { Progress, SetupApi, SetupState, Stage } from "./api";

  let { info, api }: { info: SetupState; api: SetupApi } = $props();

  const steps = ["Close", "Remove", "Finish"];
  const stages: Record<string, { step: number; percent: number; label: string }> = {
    closingApp: { step: 0, percent: 0, label: "Closing MYLE…" },
    preparing: { step: 0, percent: 6, label: "Getting ready…" },
    shortcuts: { step: 1, percent: 10, label: "Removing shortcuts…" },
    removingFiles: { step: 1, percent: 16, label: "Removing files…" },
    registering: { step: 1, percent: 80, label: "Removing MYLE from Installed apps…" },
    removingData: { step: 1, percent: 88, label: "Removing local settings and data…" },
    finishing: { step: 2, percent: 96, label: "Finishing up…" },
  };

  let screen = $state<"options" | "working" | "done" | "error">("options");
  let choice = $state<"keep" | "remove" | null>(null);
  let stage = $state<Stage>("closingApp");
  let files = $state({ done: 0, total: 0, file: "" });
  let error = $state("");
  const busy = $derived(screen === "working");
  const current = $derived(stages[stage] ?? stages.closingApp);
  const percent = $derived(
    stage === "removingFiles" && files.total > 0
      ? current.percent + Math.floor(64 * Math.min(1, files.done / files.total))
      : current.percent,
  );
  const phase = $derived(
    screen === "options" ? "awaiting-choice" : busy ? "removing" : screen === "done" ? "removed" : "error",
  );

  function onEvent(event: Progress) {
    if (event.event === "stage") stage = event.data.stage;
    else files = event.data;
  }

  async function start() {
    if (!choice || busy || screen === "done") return;
    stage = "closingApp";
    files = { done: 0, total: 0, file: "" };
    screen = "working";
    try {
      await api.uninstall(choice === "remove", onEvent);
      screen = "done";
    } catch (cause) {
      error = errorMessage(cause);
      screen = "error";
    }
  }

  function close() {
    if (!busy) void api.exit();
  }
</script>

<svelte:window onkeydown={(event) => { if (event.key === "Escape") close(); }} />

<div class="uninstall" data-phase={phase}>
  <Titlebar label="Uninstall" {busy} onclose={close} />

  <main>
    <div class="art"><UpdateProgress ring={156} value={screen === "done" ? 1 : busy ? percent / 100 : 0} label="Uninstall progress"><Logo size={108} /></UpdateProgress></div>

    {#key screen}
      <section class="panel" aria-label="Uninstall MYLE">
        {#if screen === "options"}
          <h1>Uninstall MYLE?</h1>
          <p class="lead">Version {info.version} goes, and MYLE closes first. What about your settings and data on this PC?</p>

          <fieldset>
            <legend class="sr-only">Local settings and data</legend>
            <label class="choice">
              <input type="radio" name="data-choice" value="keep" bind:group={choice} aria-labelledby="keep-title" aria-describedby="keep-detail" />
              <span>
                <strong id="keep-title">Keep them</strong>
                <small id="keep-detail">They are there if you install MYLE again.</small>
              </span>
            </label>
            <label class="choice erase">
              <input type="radio" name="data-choice" value="remove" bind:group={choice} aria-labelledby="remove-title" aria-describedby="remove-detail" />
              <span>
                <strong id="remove-title">Delete them too</strong>
                <small id="remove-detail">The settings, the sign-in and the vault with your passwords. Only your account or a backup brings those back.</small>
              </span>
            </label>
          </fieldset>
          <p class="note">Your Game Saves backups stay either way.</p>
        {:else if busy}
          <div class="status-heading">
            <h1>Uninstalling MYLE…</h1>
            <span class="percent" aria-hidden="true">{percent}%</span>
          </div>
          <p class="lead" role="status">{current.label}</p>
          <div class="bar"><ProgressBar value={percent / 100} label="Uninstall progress" /></div>
          <p class="path" title={files.file}>{stage === "removingFiles" ? files.file : ""}</p>
          <ol class="steps" aria-label="Uninstall stages">
            {#each steps as step, index (step)}
              <li class:completed={index < current.step} aria-current={index === current.step ? "step" : undefined}>
                <span></span>{step}
              </li>
            {/each}
          </ol>
        {:else if screen === "done"}
          <div class="status-heading">
            <h1>MYLE was removed</h1>
            <span class="check" aria-hidden="true"><Check size={17} strokeWidth={2.3} /></span>
          </div>
          <p class="lead" role="status">
            {choice === "remove" ? "Your local settings and data were removed." : "Your settings and data were kept."}
          </p>
        {:else}
          <h1>Uninstall could not finish</h1>
          <p class="lead error selectable" role="alert">{error}</p>
        {/if}
      </section>
    {/key}
  </main>

  {#if !busy}
    <footer>
      {#if screen === "options"}
        <button type="button" class="btn" onclick={close}>Cancel</button>
        <button type="button" class="btn primary" class:danger={choice === "remove"} disabled={!choice} onclick={start}>Uninstall</button>
      {:else if screen === "done"}
        <button type="button" class="btn primary" onclick={close}>Finish</button>
      {:else}
        <button type="button" class="btn" onclick={close}>Close</button>
        <button type="button" class="btn primary" onclick={start}>Try again</button>
      {/if}
    </footer>
  {/if}
</div>

<style>
  .uninstall { display: grid; grid-template-rows: auto minmax(0, 1fr) auto; height: 100dvh; }

  main { min-height: 0; padding: 0 28px; overflow: auto; }

  .art { display: grid; place-items: center; height: clamp(126px, 34vh, 184px); }

  h1 { font-family: inherit; font-size: var(--fs-2xl); }

  [data-phase="error"] h1,
  .error { color: var(--danger); }

  .lead { margin-top: 5px; color: var(--text-2); font-size: var(--fs-md); overflow-wrap: anywhere; }

  .note { margin-top: 12px; color: var(--text-3); font-size: var(--fs-sm); }

  fieldset { display: grid; gap: 8px; min-width: 0; margin: 15px 0 0; padding: 0; border: 0; }

  .choice { position: relative; display: flex; align-items: center; min-height: 52px; padding: 8px 14px; border: 1px solid var(--btn-border); border-radius: var(--tile-radius); cursor: pointer; transition: background var(--dur-fast); }

  .choice:hover { background: var(--hover); }

  .choice:has(:checked) { border-color: transparent; background: var(--btn-fill); box-shadow: var(--btn-sheen), 0 0 0 1.5px var(--accent); }

  .erase:has(:checked) { box-shadow: var(--btn-sheen), 0 0 0 1.5px var(--danger); }

  .choice:has(:focus-visible) { outline: 2px solid var(--accent); outline-offset: 3px; }

  /* The whole card is the choice. */
  .choice input { position: absolute; inset: 0; margin: 0; opacity: 0; cursor: pointer; }

  .choice strong,
  .choice small { display: block; }

  .choice strong { font-size: var(--fs-md); }

  .choice small { color: var(--text-3); font-size: var(--fs-sm); }

  .status-heading { display: flex; align-items: center; justify-content: space-between; gap: 8px; }

  .percent { font-size: var(--fs-xl); font-weight: 700; font-variant-numeric: tabular-nums; }

  .bar { margin-top: 16px; }

  .path { height: 18px; margin-top: 8px; overflow: hidden; color: var(--text-3); font-family: var(--font-mono); font-size: var(--fs-xs); text-overflow: ellipsis; white-space: nowrap; }

  .steps { display: grid; grid-template-columns: repeat(3, 1fr); margin: 14px 0 0; padding: 14px 0 0; border-top: 1px solid var(--line); list-style: none; }

  .steps li { position: relative; display: grid; justify-items: center; gap: 7px; color: var(--text-3); font-size: var(--fs-sm); }

  .steps li + li::before { position: absolute; top: 4px; right: calc(50% + 12px); left: calc(-50% + 12px); border-top: 1px solid var(--btn-border); content: ""; }

  .steps li span { width: 9px; height: 9px; border: 1px solid var(--text-3); border-radius: 50%; }

  .steps .completed span { border-color: transparent; background: var(--ok); }

  .steps [aria-current="step"] { color: var(--text-1); font-weight: 700; }

  .steps [aria-current="step"] span { border-color: transparent; background: var(--accent); box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.2); }

  .check { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: color-mix(in srgb, var(--ok) 16%, transparent); color: var(--ok); }

  footer { display: flex; justify-content: flex-end; gap: 8px; padding: 14px 20px 18px; }

  footer .btn { min-width: 88px; height: 36px; }

  @media (max-height: 510px) {
    .art { height: 114px; overflow: hidden; }

    .art > :global(.ring) { scale: 0.62; }
  }

  @media (prefers-reduced-motion: no-preference) {
    .panel { animation: reveal 240ms var(--ease-out) both; }
  }

  @keyframes reveal {
    from { opacity: 0.45; transform: translateY(5px); }
  }
</style>
