<script lang="ts">
  /* A page in the making: the page itself, smaller, with its own cards; what can be put on it; and what can be chosen for the card that was touched. Whatever a finger drags, a button does as well: on a small screen the finger hides what it drags. Nothing is kept before "Done". */
  import { tick, untrack } from "svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import MoveDiagonal from "@lucide/svelte/icons/move-diagonal-2";
  import Plus from "@lucide/svelte/icons/plus";
  import Undo from "@lucide/svelte/icons/undo-2";
  import { errorMessage } from "../lib/errors";
  import { rangeOf, watches } from "./alarm";
  import type { Device } from "./api";
  import { add, put, step } from "./arrange";
  import Cards from "./Cards.svelte";
  import { whole, type Choice as Units } from "./cards";
  import Choice from "./Choice.svelte";
  import { BAR, GAP, LAYOUT_NAMES, enlarged, ready, size, type Grid } from "./grid";
  import type { History } from "./history.svelte";
  import { isOwn, readyOf, widgetsOn, withPage } from "./layouts.svelte";
  import NameField from "./NameField.svelte";
  import { LAYOUT_LABELS } from "./options";
  import PickReading from "./PickReading.svelte";
  import { deviceOf, say, titled } from "./readings";
  import Step from "./Step.svelte";
  import Thumb from "./Thumb.svelte";
  import { TAP, noClick, noGliding } from "./touch";
  import { COLOURS, MOST, NAMES, leastOf, nextId, sameSensor, sizesOf, type Cells, type Look, type Profile, type Sensor, type Widget, type WidgetKind } from "./widgets";

  let { profile, begun, at, grid, width, height, text, devices, history, units, problem = "", changed = $bindable(false), ontype, ondone }: {
    profile: Profile;
    /** What was made of it before, and left without keeping it. */
    begun?: Profile;
    /** The page that was in view. */
    at: number;
    grid: Grid;
    /** Of the dashboard, and how large its letters are: the cards are as there, and made smaller as a whole. */
    width: number;
    height: number;
    text: string;
    devices: Device[];
    history: History;
    units: Units;
    problem?: string;
    /** There is something to be kept. */
    changed?: boolean;
    /** Takes the keyboard from the game while a name is typed. */
    ontype?: (on: boolean) => Promise<void>;
    /** `null`: it stays as it was, whatever was made of it until then (`left`). And the page that is in view now. */
    ondone: (profile: Profile | null, at: number, left?: Profile) => void;
  } = $props();

  interface Drag { id: number; pointer: number; x: number; y: number; from: Widget; /** By its corner. */ corner: boolean; /** More than a tap. */ moves: boolean; across: number; down: number; now: Widget[] }
  /** What can be put on a page. */
  const NEW: { name: string; kind: WidgetKind; look?: Look }[] = [
    ...(["voice", "cpu", "gpu", "memory", "drives", "network", "cooling"] as const).map((kind) => ({ name: NAMES[kind], kind })),
    { name: "Number", kind: "reading", look: "number" }, { name: "Graph", kind: "reading", look: "graph" }, { name: NAMES.media, kind: "media" }, { name: NAMES.clock, kind: "clock" },
  ];
  const WAYS: { name: string; icon: typeof ArrowUp; way: [number, number] }[] = [{ name: "left", icon: ArrowLeft, way: [-1, 0] }, { name: "up", icon: ArrowUp, way: [0, -1] }, { name: "down", icon: ArrowDown, way: [0, 1] }, { name: "right", icon: ArrowRight, way: [1, 0] }];
  const NO_ROOM = "There is no room for that. Make another card smaller, or take one away.";

  // What is made here is a copy: readings and profiles go on changing meanwhile.
  let draft = $state.raw(untrack(() => begun ?? profile));
  /** Every step until here. */
  let past = $state.raw<Profile[]>(untrack(() => (begun ? [profile] : [])));
  let index = $state(untrack(() => Math.min(at, draft.pages.length - 1)));
  let chosen = $state<number | null>(null);
  let drag = $state.raw<Drag>();
  let note = $state("");
  /** Which of its readings is being picked. */
  let picking = $state<number | null>(null);
  let room = $state({ w: 0, h: 0 });
  let paper = $state<HTMLElement>();
  let panel = $state<HTMLElement>();

  const page = $derived(draft.pages[index]!);
  const widgets = $derived(widgetsOn(page, grid));
  const shown = $derived(drag?.now ?? widgets);
  const one = $derived(shown.find(({ id }) => id === chosen));
  const real = $derived({ w: width - 2 * GAP, h: height - BAR - 3 * GAP });
  const scale = $derived(Math.min(room.w / real.w, room.h / real.h) || 0.01);
  const cells = $derived(size(grid));

  $effect(() => { changed = past.length > 0; });

  function keep(next: Profile) {
    past = [...past.slice(-60), draft];
    draft = next;
    note = "";
  }
  /** `false`: it cannot be. */
  function arrange(next: Widget[] | undefined): boolean {
    if (next) keep(withPage(draft, { ...page, own: { ...page.own, [grid]: next } }));
    else note = NO_ROOM;
    return !!next;
  }
  function undo() {
    const before = past.at(-1);
    if (!before) return;
    draft = before;
    past = past.slice(0, -1);
    index = Math.min(index, before.pages.length - 1);
    note = "";
  }
  /** Something else about the card. It may have to be larger for it. */
  function change(what: Partial<Widget>) {
    if (!one) return;
    const next = { ...one, ...what }, [w, h] = leastOf(next);
    if (watches(next) !== watches(one)) delete next.warn;
    arrange(put(widgets, { ...next, w: Math.max(w, next.w), h: Math.max(h, next.h) }, grid));
  }
  function bring({ kind, look }: (typeof NEW)[number]) {
    const [w, h] = sizesOf({ kind, look })[look === "number" ? 1 : 0]!;
    const sensors: Sensor[] = [{ kind: "cpu", metric: look === "number" && devices.some(({ kind, readings }) => kind === "cpu" && readings.temperature?.value !== undefined) ? "temperature" : "load" }];
    const fresh: Widget = { id: nextId(widgets), kind, x: 0, y: 0, w, h, ...(look ? { look, sensors } : {}) };
    if (arrange(add(widgets, fresh, grid))) chosen = fresh.id;
  }
  function takeAway() {
    const gone = chosen;
    chosen = null;
    arrange(widgets.filter(({ id }) => id !== gone));
  }
  /** Another device for a card, or back to the one that stands for its kind. */
  const about = (kind: Device["kind"], id: string) => change({ sensors: devices.find((device) => device.id === id)?.main ? undefined : [{ kind, device: id, metric: "load" }] });
  function toggle(line: Sensor) {
    const hidden = one?.hidden ?? [], rest = hidden.filter((other) => !sameSensor(other, line));
    change({ hidden: rest.length < hidden.length ? rest : [...hidden, line] });
  }
  function pick(sensor: Sensor) {
    const sensors = [...(one?.sensors ?? [])];
    sensors[picking ?? 0] = sensor;
    picking = null;
    change({ sensors });
  }
  /** The limits come at the very end: they are brought into sight. */
  async function warn(usual?: [number, number]) {
    change({ warn: usual });
    await tick();
    if (usual) panel?.scrollTo({ top: panel.scrollHeight, behavior: "smooth" });
  }
  /** Each limit keeps a step between itself and the other, on the side where it was. */
  function warnAt(which: 0 | 1, value: number) {
    const range = one && rangeOf(one), warn = one?.warn;
    if (!range || !warn) return;
    const other = warn[1 - which]!, above = which === 1 ? range.usual[1] > range.usual[0] : range.usual[0] > range.usual[1];
    const held = above ? Math.max(value, other + range.step) : Math.min(value, other - range.step);
    change({ warn: which ? [warn[0], held] : [held, warn[1]] });
  }

  function addPage() {
    const id = nextId(draft.pages);
    keep({ ...draft, pages: [...draft.pages, { id, name: `Page ${draft.pages.length + 1}`, ready: "", own: { [grid]: [] } }] });
    index = draft.pages.length - 1;
    chosen = null;
  }
  function dropPage() {
    keep({ ...draft, pages: draft.pages.filter((one) => one !== page) });
    index = Math.max(0, index - 1);
    chosen = null;
  }
  async function type(on: boolean): Promise<boolean> {
    try {
      await ontype?.(on);
      return true;
    } catch (error) {
      note = errorMessage(error);
      return false;
    }
  }

  function down(event: PointerEvent, from: Widget, corner: boolean) {
    if (drag || event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { id: from.id, pointer: event.pointerId, x: event.clientX, y: event.clientY, from, corner, moves: false, across: 0, down: 0, now: widgets };
  }
  function move(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId || !paper) return;
    const across = event.clientX - drag.x, down = event.clientY - drag.y, box = paper.getBoundingClientRect(), { from } = drag;
    if (!drag.moves && Math.hypot(across, down) < TAP) return;
    chosen = from.id;
    const columns = Math.round((across / box.width) * cells.columns), rows = Math.round((down / box.height) * cells.rows);
    // By its corner it grows from where it is, and not over the edge.
    const wanted = drag.corner ? { ...from, w: Math.min(from.w + columns, cells.columns - from.x), h: Math.min(from.h + rows, cells.rows - from.y) } : { ...from, x: from.x + columns, y: from.y + rows };
    // Where it cannot be, it stays where it could be last.
    drag = { ...drag, moves: true, across: (across / box.width) * real.w, down: (down / box.height) * real.h, now: put(widgets, wanted, grid) ?? drag.now };
  }
  function up(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    const { moves, now, id } = drag;
    drag = undefined;
    chosen = id;
    if (moves && JSON.stringify(now) !== JSON.stringify(widgets)) arrange(now);
  }
  function stop(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = undefined;
  }
  function key(event: KeyboardEvent, { id }: Widget) {
    const way = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[event.key];
    if (event.key === "Delete" && chosen === id) takeAway();
    if (!way) return;
    event.preventDefault();
    chosen = id;
    arrange(step(widgets, id, way as [number, number], grid));
  }
  const named = ({ kind, sensors = [] }: Widget) => {
    const device = sensors[0] && deviceOf(sensors[0], devices, units.card);
    return kind === "reading" ? (device ? titled(device, sensors[0]!.metric, units) : NAMES.reading) : NAMES[kind];
  };
  const sizes = $derived(one ? sizesOf(one).map(([w, h], index) => ({ value: index, label: "SML"[index]!, w: Math.min(w, cells.columns), h: Math.min(h, cells.rows) })) : []);
  const own = $derived(one ? devices.filter(({ kind }) => kind === one.kind && (kind === "gpu" || kind === "network")) : []);
  const lines = $derived(one && one.kind !== "voice" && one.kind !== "reading" ? whole(one, devices, units).rows.filter(({ sensor }) => sensor) : []);
  const place = ({ x, y, w, h }: Cells) => `--x:${x};--y:${y};--w:${w};--h:${h}`;
</script>

{#snippet discord()}
  <div class="glass discord"><AudioLines size={54} /><b>Discord</b><span>Your friends, and you</span></div>
{/snippet}

<div class="frame"><div class="editor">
  <header>
    <nav aria-label="Pages">
      {#each draft.pages as { id, name }, number (id)}<button class="btn" class:primary={number === index} aria-pressed={number === index} onclick={() => { index = number; chosen = null; }}><span>{name}</span></button>{/each}
      {#if draft.pages.length < MOST.pages}<button class="btn square" aria-label="Another page" onclick={addPage}><Plus size={24} /></button>{/if}
    </nav>
    <p role="status" class:note>{note || problem}</p>
    <button class="btn" disabled={!past.length} onclick={undo}><Undo size={22} /> Undo</button>
    <button class="btn" onclick={() => ondone(null, Math.min(index, profile.pages.length - 1), past.length ? draft : undefined)}>Cancel</button>
    <button class="btn primary" onclick={() => ondone(past.length ? draft : null, index)}>Done</button>
  </header>

  <div class="canvas" bind:clientWidth={room.w} bind:clientHeight={room.h}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div bind:this={paper} class="paper dashboard-sizes" data-no-tooltip data-text={text} style:--larger={enlarged(grid, width, height)} style:width={`${real.w}px`} style:height={`${real.h}px`} style:transform={`scale(${scale})`} style:--scale={scale} style:--columns={cells.columns} style:--rows={cells.rows}
      onclick={(event) => { if (event.target === event.currentTarget) chosen = null; }}>
      <Cards widgets={shown} {grid} {devices} {history} {units} edited onopen={() => {}} voice={discord}>
        {#each shown as widget (widget.id)}
          <button class="over" class:chosen={widget.id === chosen} class:dragged={drag?.moves && widget.id === drag.id} style={place(widget)} aria-label={`${named(widget)}, ${widget.w} by ${widget.h}`} aria-pressed={widget.id === chosen}
            onpointerdown={(event) => down(event, widget, false)} onpointermove={move} onpointerup={up} onpointercancel={stop} onlostpointercapture={stop} onkeydown={(event) => key(event, widget)} {@attach noGliding} {@attach noClick}></button>
        {/each}
        {#if drag?.moves}<div class="ghost" style={place(drag.from)} style:translate={drag.corner ? undefined : `${drag.across}px ${drag.down}px`} style:--more={`${drag.corner ? drag.across : 0}px`} style:--lower={`${drag.corner ? drag.down : 0}px`}></div>{/if}
        {#if one && !(drag?.moves && !drag.corner)}
          <button class="corner" tabindex="-1" style={place(one)} aria-label={`The size of ${named(one)}`} onpointerdown={(event) => down(event, one, true)} onpointermove={move} onpointerup={up} onpointercancel={stop} onlostpointercapture={stop} {@attach noGliding} {@attach noClick}><span><MoveDiagonal size={26} /></span></button>
        {/if}
      </Cards>
    </div>
  </div>

  <div class="add">
    {#each NEW as one (one.name)}<button class="btn" aria-label={`Add ${one.name}`} disabled={widgets.length >= MOST.widgets || (one.kind === "voice" && widgets.some(({ kind }) => kind === "voice"))} onclick={() => bring(one)}><Plus size={18} /> {one.name}</button>{/each}
  </div>

  <section bind:this={panel} class="glass panel" data-scrolls aria-label={one ? named(one) : page.name}>
    {#if one}
      <div class="title"><h2>{named(one)}</h2><button class="btn" onclick={takeAway}>Remove</button></div>
      <div class="row"><Choice label="Size" value={sizes.find(({ w, h }) => w === one.w && h === one.h)?.value ?? -1} options={sizes} onchoose={(index) => { const { w, h } = sizes[index]!; arrange(put(widgets, { ...one, w, h }, grid)); }} /></div>
      <div class="ways">{#each WAYS as { name, icon: Icon, way } (name)}<button class="btn" aria-label={`Move it ${name}`} onclick={() => arrange(step(widgets, one.id, way, grid))}><Icon size={24} /></button>{/each}</div>
      {#if one.kind === "reading"}
        <div class="row"><Choice label="Look" value={one.look ?? "number"} options={[{ value: "number", label: "Number" }, { value: "bar", label: "Bar" }, { value: "graph", label: "Graph" }]} onchoose={(look) => change({ look, ...(look === "graph" ? {} : { sensors: one.sensors?.slice(0, 1) }) })} /></div>
        {#each one.sensors ?? [] as sensor, number (number)}
          {@const device = deviceOf(sensor, devices, units.card)}
          <div class="row"><span>{number ? "And" : "Shows"}</span><button class="btn picks" onclick={() => { picking = number; }}>{device ? titled(device, sensor.metric, units) : "Pick one"}</button>
            {#if number}<button class="btn square" aria-label="Without this one" onclick={() => change({ sensors: one.sensors!.filter((_, index) => index !== number) })}>✕</button>{/if}</div>
        {/each}
        {#if one.look === "graph"}
          {#if (one.sensors?.length ?? 0) < MOST.sensors}<button class="btn" onclick={() => { picking = one.sensors?.length ?? 0; }}><Plus size={20} /> One more</button>{/if}
          <div class="row"><span>Goes back</span><Choice label="How far back it goes" value={one.minutes ?? 5} options={[{ value: 1, label: "1 min" }, { value: 5, label: "5 min" }]} onchoose={(minutes) => change({ minutes })} /></div>
        {/if}
      {/if}
      {#if own.length > 1}
        <div class="many" role="radiogroup" aria-label="Which one">{#each own as { id, name, main } (id)}{@const on = one.sensors?.[0]?.device ? one.sensors[0].device === id : main}<button class="btn" class:primary={on} role="radio" aria-checked={on} onclick={() => about(one.kind as Device["kind"], id)}>{name}</button>{/each}</div>
      {/if}
      {#if lines.length > 1}
        <div class="many" role="group" aria-label="Which lines">{#each lines as { label, sensor }, index (index)}{@const on = !one.hidden?.some((other) => sameSensor(other, sensor!))}<button class="btn" class:off={!on} aria-pressed={on} onclick={() => toggle(sensor!)}><span>{label}</span></button>{/each}</div>
      {/if}
      {#if one.kind !== "voice"}
        <div class="ways" role="radiogroup" aria-label="Colour">{#each [undefined, ...COLOURS] as colour (colour)}<button class="btn" class:on={one.colour === colour} role="radio" aria-checked={one.colour === colour} aria-label={colour ?? "As the others"} onclick={() => change({ colour })}><i data-colour={colour}></i></button>{/each}</div>
      {/if}
      {#if rangeOf(one)}
        {@const range = rangeOf(one)!}
        {@const inWords = (value: number) => (watches(one) === "used" ? `${value}%` : say(watches(one)!, value, units))}
        <div class="row"><span>Warn me</span><Choice label="Warn me" value={!!one.warn} options={[{ value: false, label: "Off" }, { value: true, label: range.usual[1] < range.usual[0] ? "Below" : "Above" }]} onchoose={(on) => void warn(on ? range.usual : undefined)} /></div>
        {#if one.warn}
          <div class="row first"><span>First</span><Step label="First" value={one.warn[0]} text={inWords(one.warn[0])} step={range.step} least={range.least} most={range.most} onchange={(value) => warnAt(0, value)} /></div>
          <div class="row second"><span>Then</span><Step label="Then" value={one.warn[1]} text={inWords(one.warn[1])} step={range.step} least={range.least} most={range.most} onchange={(value) => warnAt(1, value)} /></div>
        {/if}
      {/if}
    {:else}
      <h2>{draft.name}</h2>
      <p>Pick a card to change it, or drag it to another place.</p>
      <div class="row"><span>Name</span><NameField value={page.name} label="The name of this page" ontype={ontype && type} onname={(name) => keep(withPage(draft, { ...page, name }))} /></div>
      <h3>Begin again from</h3>
      <div class="begin">{#each LAYOUT_NAMES as name (name)}<button class="btn" class:primary={!isOwn(page) && readyOf(page) === name} aria-label={LAYOUT_LABELS[name]} onclick={() => keep(withPage(draft, { ...page, ready: name, own: {} }))}><Thumb widgets={ready(name, grid)} {grid} /></button>{/each}</div>
      {#if draft.pages.length > 1}<button class="btn" onclick={dropPage}>Delete this page</button>{/if}
    {/if}
  </section>

  {#if picking !== null && one}<PickReading {devices} {units} picked={one.sensors?.[picking]} onpick={pick} onclose={() => { picking = null; }} />{/if}
</div></div>

<style>
  /* It is as wide and as high as it can be: on the dashboard, and in MYLE's window. */
  .frame { container: editor / size; height: 100%; }

  .editor { position: relative; display: grid; grid-template: "top top" auto "canvas panel" minmax(0, 1fr) "add panel" auto / minmax(0, 1fr) clamp(290px, 33%, 380px); gap: var(--gap); height: 100%; min-height: 0; }

  @container editor (orientation: portrait) {
    .editor { grid-template: "top" auto "canvas" minmax(0, 2fr) "add" auto "panel" minmax(0, 1fr) / minmax(0, 1fr); }
  }

  header { display: flex; grid-area: top; align-items: center; gap: 8px; min-width: 0; }

  nav { display: flex; flex: 0 1 auto; gap: 8px; min-width: 0; }

  nav .btn { min-width: var(--touch); }

  nav .btn span { max-width: 7em; overflow: hidden; text-overflow: ellipsis; }

  .btn { font-size: var(--fs-md); }

  header > .btn { flex: none; }

  .square { flex: none; width: var(--touch); padding: 0; }

  header p { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; flex: 1; min-width: 0; overflow: hidden; color: var(--danger); font-size: var(--fs-sm); font-weight: 700; line-height: 1.2; }

  header .note { color: var(--warn); }

  .canvas { position: relative; grid-area: canvas; min-width: 0; min-height: 0; }

  .paper { position: absolute; top: 0; left: 50%; translate: -50% 0; transform-origin: top; border-radius: var(--radius-md); background: radial-gradient(circle, var(--text-3) 2px, transparent 2.5px) calc((100% + var(--gap)) / var(--columns) / -2) calc((100% + var(--gap)) / var(--rows) / -2) / calc((100% + var(--gap)) / var(--columns)) calc((100% + var(--gap)) / var(--rows)); }

  .discord { display: grid; place-content: center; justify-items: center; gap: 4px; height: 100%; color: var(--text-2); font-size: var(--fs-md); }

  .discord b { color: var(--text-1); font-size: var(--fs-xl); }

  /* In a single row. */
  @container (height < 180px) {
    .discord { grid-auto-flow: column; align-items: center; gap: 14px; }

    .discord span { display: none; }
  }

  .over, .ghost, .corner {
    position: absolute;
    left: calc((100% + var(--gap)) * var(--x) / var(--columns));
    top: calc((100% + var(--gap)) * var(--y) / var(--rows));
    width: calc((100% + var(--gap)) * var(--w) / var(--columns) - var(--gap) + var(--more, 0px));
    height: calc((100% + var(--gap)) * var(--h) / var(--rows) - var(--gap) + var(--lower, 0px));
  }

  .over { border: 0; border-radius: var(--radius-md); background: transparent; touch-action: none; cursor: grab; }

  .chosen { outline: 5px solid var(--accent); outline-offset: 2px; }

  .dragged { z-index: 1; cursor: grabbing; }

  /* Where the finger has it, while the card itself is where it will be. */
  .ghost { z-index: 2; border: 4px dashed var(--accent); border-radius: var(--radius-md); pointer-events: none; }

  /* As large as a finger however small the page is, on the corner or inside the edge. */
  .corner {
    --half: calc(28px / var(--scale));
    z-index: 2;
    left: min(calc((100% + var(--gap)) * (var(--x) + var(--w)) / var(--columns) - var(--gap) - var(--half)), calc(100% - 2 * var(--half)));
    top: min(calc((100% + var(--gap)) * (var(--y) + var(--h)) / var(--rows) - var(--gap) - var(--half)), calc(100% - 2 * var(--half)));
    display: grid;
    place-items: center;
    width: calc(2 * var(--half));
    height: calc(2 * var(--half));
    padding: 0;
    border: 0;
    background: none;
    touch-action: none;
    cursor: nwse-resize;
  }

  .corner span { display: grid; place-items: center; width: calc(38px / var(--scale)); height: calc(38px / var(--scale)); border-radius: 50%; background: var(--accent); color: var(--bg-0); }

  .corner :global(svg) { width: calc(24px / var(--scale)); height: calc(24px / var(--scale)); }

  .add { display: flex; flex-wrap: wrap; grid-area: add; gap: 8px; }

  .add .btn { flex: 1 0 auto; min-width: var(--touch); padding: 0 12px; }

  .panel { display: flex; flex-direction: column; grid-area: panel; gap: 10px; min-height: 0; padding: 12px 14px; overflow: hidden auto; overscroll-behavior: contain; font-size: var(--fs-md); }

  .panel > * { flex: none; }

  .title, .row { display: flex; align-items: center; gap: 10px; min-width: 0; }

  h2 { min-width: 0; font-size: var(--fs-lg); line-height: 1.15; overflow-wrap: anywhere; }

  .title h2 { flex: 1; }

  h3 { font-size: var(--fs-md); }

  .row > span { flex: 0 0 4.1em; color: var(--text-2); font-size: var(--fs-sm); line-height: 1.15; }

  .row :global(.choice) { flex: 1; gap: 6px; }

  .row :global(.choice .btn) { min-width: 0; padding: 0 4px; }

  .ways { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; }

  .ways .btn { min-width: 0; padding: 0; }

  .picks { flex: 1; min-width: 0; line-height: 1.15; white-space: normal; }

  .many { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }

  .many .btn { min-width: 0; padding: 0 8px; line-height: 1.1; white-space: normal; }

  .many span { overflow: hidden; text-overflow: ellipsis; }

  /* A line that is not wanted. */
  .off { opacity: 0.5; text-decoration: line-through; }

  i { width: 26px; height: 26px; border-radius: 50%; background: rgb(236 236 238); }

  i[data-colour="blue"] { background: rgb(63 125 240); }

  i[data-colour="cyan"] { background: rgb(22 170 191); }

  i[data-colour="pink"] { background: rgb(226 77 139); }

  /* Not by its shadow: that is the same for every button that was just touched (scale.css). */
  .on { outline: 3px solid var(--text-1); outline-offset: -3px; }

  .first :global(b) { color: var(--warn); }

  .second :global(b) { color: var(--danger); }

  .begin { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }

  .begin .btn { height: 72px; padding: 8px; }

  p { color: var(--text-2); line-height: 1.3; }

  /* There is no room for words between the buttons, so they have a line of their own. */
  @container editor (orientation: portrait) {
    header { display: grid; grid-template-columns: minmax(0, 1fr) repeat(3, auto); }

    header p { grid-area: 2 / 1 / auto / -1; }

    header p:empty { display: none; }
  }

  @container editor (width < 880px) {
    .add :global(svg) { display: none; }

    .add .btn { padding: 0 8px; }
  }
</style>
