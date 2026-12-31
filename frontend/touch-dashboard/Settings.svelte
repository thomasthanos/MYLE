<script lang="ts">
  /* What can be chosen. Every choice counts at once; the bar takes the last one back. */
  import type { Device, Options } from "./api";
  import type { Approval } from "./approval.svelte";
  import Choice from "./Choice.svelte";
  import { LAYOUT_NAMES, places, size, type Grid } from "./grid";
  import { DARKEST, DEFAULTS, LAYOUT_LABELS, PACES, TEXT_SIZES, layoutOf, textOf } from "./options";
  import Slide from "./Slide.svelte";
  import { IN_SHORT, missing, type Shown } from "./voice/model";

  let { options, cards, grid, discord, approval, onconnect, onchange }: {
    options: Options;
    /** The graphics cards of this PC, the one with the most memory first. */
    cards: Device[];
    grid: Grid;
    discord: Shown;
    approval: Approval;
    /** Whatever Discord is missing. */
    onconnect: () => void;
    onchange: (change: Partial<Options>) => void;
  } = $props();

  const layout = $derived(layoutOf(options));
  const { columns, rows } = $derived(size(grid));
  /** Where there is nothing to be turned on. */
  const NONE: Partial<Record<string, string>> = { driverMissing: "PawnIO is missing", notSupported: "Not supported" };
</script>

<!-- On a screen that is not high enough for all of it, it moves up and down. -->
<section aria-label="Settings" data-scrolls>
  <div class="layouts" role="radiogroup" aria-label="Layout">
    {#each LAYOUT_NAMES as name (name)}
      <button class="btn" class:primary={name === layout} role="radio" aria-checked={name === layout} onclick={() => onchange({ layout: name })}>
        <span class="picture" aria-hidden="true" style:grid-template={`repeat(${rows}, 1fr) / repeat(${columns}, 1fr)`} style:aspect-ratio={`${columns * 1.1} / ${rows}`}>
          {#each places(name, grid) as { part, x, y, w, h } (part)}<i class:voice={part === "voice"} style:grid-area={`${y + 1} / ${x + 1} / span ${h} / span ${w}`}></i>{/each}
        </span>
        {LAYOUT_LABELS[name]}
      </button>
    {/each}
  </div>
  <div class="glass rows">
    <div><span>Text size</span><Choice label="Text size" value={textOf(options)} options={TEXT_SIZES} onchoose={(text) => onchange({ text })} /></div>
    <div><span>Refresh</span><Choice label="Refresh" value={options.pace} options={PACES} onchoose={(pace) => onchange({ pace })} /></div>
    <div><span>Temperature</span><Choice label="Temperature" value={options.fahrenheit} options={[{ value: false, label: "°C" }, { value: true, label: "°F" }]} onchoose={(fahrenheit) => onchange({ fahrenheit })} /></div>
    <div><span>Network</span><Choice label="Network" value={options.bits} options={[{ value: false, label: "MB/s" }, { value: true, label: "Mbps" }]} onchoose={(bits) => onchange({ bits })} /></div>
    {#if cards.length > 1}
      <div class="wide"><span>Graphics card</span><Choice label="Graphics card" value={cards.find(({ id }) => id === options.card)?.id ?? cards[0]!.id} options={cards.map(({ id, name }) => ({ value: id, label: name }))} onchoose={(card) => onchange({ card: card === cards[0]!.id ? null : card })} /></div>
    {/if}
    <div><span>Discord</span><b>{IN_SHORT[discord.standing]}</b>{#if missing(discord).button}<button class="btn" onclick={onconnect}>{missing(discord).button}</button>{/if}</div>
    <div><span>Keep volumes when closed</span><Choice label="Keep volumes when the dashboard is closed" value={options.keep} options={[{ value: true, label: "On" }, { value: false, label: "Off" }]} onchoose={(keep) => onchange({ keep })} /></div>
    <div><span>All temperatures</span>
      {#if approval.why === "needsApproval"}<b>{approval.asking ? "Windows is asking you" : "Need one approval"}</b><button class="btn" disabled={approval.asking} onclick={approval.approve}>Turn on</button>
      {:else if NONE[approval.why ?? ""]}<b>{NONE[approval.why ?? ""]}</b>
      {:else}<Choice label="All temperatures" value={approval.on} options={[{ value: true, label: "On" }, { value: false, label: "Off" }]} onchoose={approval.use} />{/if}</div>
    <div class="wide"><span>Darker screen</span><Slide label="Darker screen" min={0} max={DARKEST} bind:value={() => options.dim, (dim) => onchange({ dim })}><strong>{options.dim ? `${options.dim}%` : "Off"}</strong></Slide>
      <button class="btn" onclick={() => onchange(DEFAULTS)}>Reset all</button></div>
  </div>
</section>

<style>
  section { display: grid; grid-template-rows: minmax(116px, 1fr) auto; gap: var(--gap); height: 100%; min-height: 0; overflow-y: auto; overscroll-behavior: contain; }

  .layouts { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--gap); min-height: 0; }

  .layouts .btn { flex-direction: column; gap: 10px; height: 100%; min-height: 0; padding: 12px; border-radius: var(--radius-md); font-size: var(--fs-md); }

  .picture { display: grid; flex: 0 1 auto; gap: 3px; min-height: 0; height: 100%; max-width: 100%; }

  .picture i { border-radius: 4px; background: currentColor; opacity: 0.3; }

  .picture .voice { opacity: 0.75; }

  .rows { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px 28px; padding: 14px 18px; }

  .rows > div { display: flex; align-items: center; gap: 14px; min-width: 0; }

  .rows > div > span { flex: 0 0 7.2em; font-size: var(--fs-md); }

  .rows > div > :global(:is(.choice, .slide)) { flex: 1; min-width: 0; }

  .rows b { flex: 1; min-width: 0; font-size: var(--fs-md); line-height: 1.2; }

  .rows .btn { flex: none; font-size: var(--fs-md); }

  .wide { grid-column: 1 / -1; }

  .wide strong { margin-left: auto; font-size: var(--fs-lg); }

  @media (width < 760px) {
    .rows { grid-template-columns: minmax(0, 1fr); }
  }

  /* On the 7" screen everything is in sight at once: the names of the layouts stand beside their pictures. */
  @media (height < 700px) and (width >= 960px) {
    section { grid-template-rows: minmax(72px, 1fr) auto; }

    .layouts .btn { flex-direction: row; gap: 14px; }
  }
</style>
