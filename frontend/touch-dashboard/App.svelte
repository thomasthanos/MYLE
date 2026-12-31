<script lang="ts">
  /* The first dashboard: live readings, and something to press and to drag, to try touches beside a game. The real screens come in later stages (docs/plans/touch-dashboard.md). */
  import { onMount } from "svelte";
  import Cpu from "@lucide/svelte/icons/cpu";
  import Gpu from "@lucide/svelte/icons/gpu";
  import MemoryStick from "@lucide/svelte/icons/memory-stick";
  import Minus from "@lucide/svelte/icons/minus";
  import X from "@lucide/svelte/icons/x";
  import { errorMessage } from "../lib/errors";
  import { dashboard, type Begin, type Kind, type Now } from "./api";
  import { level, line, text } from "./readings";
  import Sensors from "./Sensors.svelte";
  import Slide from "./Slide.svelte";
  import { leaveFocus } from "./touch";
  import Trial from "./Trial.svelte";

  /** What each view shows, and MYLE therefore reads. */
  const VIEWS: Record<"Home" | "Sensors", Kind[]> = {
    Home: ["cpu", "gpu", "memory"],
    Sensors: ["cpu", "memory", "gpu", "disk", "volume", "network"],
  };
  let view = $state<keyof typeof VIEWS>("Home");
  let begin = $state.raw<Begin>();
  let now = $state.raw<Now>();
  let problem = $state("");
  let taps = $state(0);
  let volume = $state(100);

  /** An ordinary window always has the keyboard. */
  const editing = $derived(begin?.onPanel === false || now?.editing === true);
  /** How often it was called when the page began: only what comes after that is answered. */
  let calledBefore = $state<number>();
  const calls = $derived(now && calledBefore !== undefined ? now.called - calledBefore : 0);
  const cards = $derived.by(() => {
    const main = (kind: Kind) => now?.devices.find((device) => device.kind === kind && device.main);
    const cpu = main("cpu"), gpu = main("gpu"), memory = main("memory");
    const full = level(memory);
    return [
      { icon: Cpu, title: "CPU", value: text(cpu, "load"), level: level(cpu), details: [line(cpu, ["temperature", "clock", "power"])] },
      { icon: Gpu, title: gpu?.name ?? "GPU", value: text(gpu, "load"), level: level(gpu), details: [line(gpu, ["temperature", "power", "fan"]), line(gpu, ["used"])] },
      { icon: MemoryStick, title: "RAM", value: full === undefined ? "–" : `${Math.round(full)}%`, level: full, details: [line(memory, ["used"])] },
    ];
  });

  async function start() {
    problem = "";
    try {
      begin = await dashboard.feed(VIEWS[view], (next) => {
        calledBefore ??= next.called;
        now = next;
      });
    } catch (error) {
      problem = errorMessage(error);
    }
  }
  async function attempt(what: () => Promise<void>) {
    try {
      await what();
    } catch (error) {
      problem = errorMessage(error);
    }
  }
  function turnTo(next: keyof typeof VIEWS) {
    view = next;
    void attempt(() => dashboard.show(VIEWS[next]));
  }
  /** How soon a touch shows: told once the picture after it is there. */
  function touched() {
    if (begin?.trial) requestAnimationFrame(() => void dashboard.drawn());
  }

  onMount(() => {
    void start();
    return leaveFocus(() => editing);
  });
</script>

<svelte:document onpointerdown={touched} />

<main>
  {#if view === "Sensors"}
    <Sensors devices={now?.devices ?? []} />
  {:else}
    <div class="home">
      <section class="readings" aria-label="Readings">
        {#each cards as card, index (index)}
          <article class="glass">
            <h2><card.icon size={22} aria-hidden="true" /> {card.title}</h2>
            <strong>{card.value}</strong>
            <div class="bar" aria-hidden="true"><i style:transform={`scaleX(${(card.level ?? 0) / 100})`}></i></div>
            {#each card.details as detail, at (at)}<p>{detail}</p>{/each}
          </article>
        {/each}
      </section>

      <section class="controls" aria-label="Try it">
        <button class="btn tap" onclick={() => taps++}>
          <strong>{taps}</strong>
          {taps === 1 ? "tap" : "taps"}
        </button>
        <Slide label="Drag me" min={0} max={200} rest={100} bind:value={volume} />
      </section>

      {#if begin?.trial && now?.trial}
        <Trial trial={now.trial} {editing} onPanel={begin.onPanel} onproblem={(text) => { problem = text; }} />
      {/if}
    </div>
  {/if}

  <footer>
    {#each Object.keys(VIEWS) as (keyof typeof VIEWS)[] as name (name)}
      <button class="btn" class:primary={view === name} aria-pressed={view === name} onclick={() => turnTo(name)}>{name}</button>
    {/each}
    {#if problem}
      <p class="problem" role="alert">{problem}</p>
      {#if !begin}<button class="btn" onclick={start}>Try again</button>{/if}
    {:else if now?.tookFocus}
      <p class="problem" role="alert">A touch took the keyboard from your game.</p>
    {:else}
      <p>{begin?.onPanel && editing ? "Typing. The game waits." : ""}</p>
    {/if}
    <button class="btn leave" aria-label="Put the dashboard away" onclick={() => attempt(dashboard.putAway)}><Minus size={28} /></button>
    <button class="btn leave close" aria-label="Close the dashboard" onclick={() => attempt(dashboard.close)}><X size={28} /></button>
  </footer>
</main>
{#key calls}
  {#if calls > 0}<div class="here" aria-hidden="true"></div>{/if}
{/key}

<style>
  main { display: grid; grid-template-rows: minmax(0, 1fr) auto; gap: var(--gap); height: 100%; padding: var(--gap); background: var(--shell-fill); }

  .home { display: grid; grid-template-rows: auto 1fr auto; gap: var(--gap); min-height: 0; }

  .readings { display: grid; grid-template-columns: repeat(3, 1fr); gap: var(--gap); }

  article { display: grid; align-content: start; gap: 4px; min-width: 0; padding: 12px 18px; }

  h2 { display: flex; align-items: center; gap: 8px; overflow: hidden; color: var(--text-2); font-size: var(--fs-md); white-space: nowrap; }

  article strong { font-size: var(--fs-3xl); font-variant-numeric: tabular-nums; line-height: 1.1; }

  .bar { height: 10px; overflow: hidden; border-radius: 999px; background: var(--well); box-shadow: var(--sunk); }

  .bar i { display: block; height: 100%; background: var(--accent); transform-origin: left; }

  article p { min-height: 1.5em; overflow: hidden; color: var(--text-2); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; text-overflow: ellipsis; white-space: nowrap; }

  .controls { display: grid; grid-template-columns: 1fr 2fr; gap: var(--gap); min-height: 96px; }

  .controls :global(.slide) { height: 100%; }

  .tap { flex-direction: column; gap: 0; height: 100%; font-size: var(--fs-lg); }

  .tap strong { font-size: var(--fs-3xl); font-variant-numeric: tabular-nums; line-height: 1; }

  footer { display: flex; align-items: center; gap: var(--gap); }

  footer p { flex: 1; min-width: 0; font-size: var(--fs-md); }

  .problem { color: var(--danger); font-weight: 700; }

  .leave { width: 72px; padding: 0; }

  /* Called while it was open: its edge lights up once, to be found. */
  .here { position: fixed; inset: 0; border: 6px solid var(--accent); opacity: 0; pointer-events: none; animation: here 900ms var(--ease-out); }

  @keyframes here { 0%, 40% { opacity: 1; } 100% { opacity: 0; } }
</style>
