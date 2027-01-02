<script lang="ts">
  /* The dashboard: the pages with their cards, the bar below them, and the views the bar turns to. MYLE tells it once a second what the PC does (docs/plans/touch-dashboard.md). */
  import { onMount, untrack, type Component } from "svelte";
  import { innerHeight, innerWidth } from "svelte/reactivity/window";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import FlaskConical from "@lucide/svelte/icons/flask-conical";
  import Gauge from "@lucide/svelte/icons/gauge";
  import House from "@lucide/svelte/icons/house";
  import { errorMessage } from "../lib/errors";
  import { level, watched, type Level } from "./alarm";
  import { dashboard, type Begin, type Kind, type Now, type Options } from "./api";
  import { Approval } from "./approval.svelte";
  import Bar from "./Bar.svelte";
  import Cards from "./Cards.svelte";
  import { instead, readBy, whole } from "./cards";
  import Detail from "./Detail.svelte";
  import Editor from "./Editor.svelte";
  import { enlarged, gridFor } from "./grid";
  import { History } from "./history.svelte";
  import { Layouts, widgetsOn, withPage } from "./layouts.svelte";
  import { DEFAULTS, showsOf, textOf } from "./options";
  import { Player } from "./player.svelte";
  import Plots from "./Plots.svelte";
  import Profiles from "./Profiles.svelte";
  import Sensors from "./Sensors.svelte";
  import Settings from "./Settings.svelte";
  import { leaveFocus } from "./touch";
  import type TrialView from "./Trial.svelte";
  import { Channels } from "./voice/channels.svelte";
  import Close from "./voice/Close.svelte";
  import { LiveVoice } from "./voice/live.svelte";
  import { Messages } from "./voice/messages.svelte";
  import { standing } from "./voice/model";
  import Place from "./voice/Place.svelte";
  import Voice from "./voice/Voice.svelte";
  import VoiceView from "./voice/VoiceView.svelte";
  import type { Profile, Widget } from "./widgets";

  type View = "Page" | "Voice" | "Sensors" | "Trial" | "Settings" | "Profiles" | "Editor";
  const EVERYTHING: Kind[] = ["cpu", "board", "memory", "gpu", "disk", "volume", "network"];
  /** So long a choice can be taken back, and so long after the last move of a slider it is kept. */
  const UNDO_FOR = 10_000, KEEP_AFTER = 300;

  const history = new History();
  const say = (text: string) => { problem = text; };
  const discord = new LiveVoice(say), channels = new Channels(say), messages = new Messages(say), layouts = new Layouts(say), player = new Player(say);
  let begin = $state.raw<Begin>();
  let now = $state.raw<Now>();
  let options = $state.raw<Options>(DEFAULTS);
  /** What the last change was about, and the way back. */
  let before = $state.raw<{ what: string; back: () => void }>();
  let view = $state<View>("Page");
  /** Which page of the profile is in view. */
  let at = $state(0);
  /** What was being made in the editor, when it was left and is wanted again. */
  let begun = $state.raw<Profile>();
  /** The card whose graphs are open. */
  let open = $state<number | null>(null);
  /** Whose large buttons are open. */
  let friend = $state<string | null>(null);
  let problem = $state("");
  /** In debug builds: a view for the trials. */
  let Trial = $state.raw<typeof TrialView>();

  const devices = $derived(now?.devices ?? []);
  const approval = new Approval(() => devices);
  const units = $derived({ ...options, fans: now?.fans });
  /** An ordinary window always has the keyboard. */
  const editing = $derived(begin?.onPanel === false || now?.editing === true);
  /** How often it was called when the page began: only what comes after that is answered. */
  let calledBefore = $state<number>();
  const calls = $derived(now && calledBefore !== undefined ? now.called - calledBefore : 0);

  const width = $derived(innerWidth.current ?? 1024);
  const height = $derived(innerHeight.current ?? 600);
  const grid = $derived(gridFor(width, height));
  const profile = $derived(layouts.profile);
  const page = $derived(profile?.pages[at] ?? profile?.pages[0]);
  const widgets = $derived(page ? widgetsOn(page, grid) : []);
  /** Every card with limits of its own, on whichever page it is. */
  const limited = $derived((profile?.pages ?? []).flatMap((page) => widgetsOn(page, grid).filter(({ warn }) => warn).map((widget) => ({ page: page.id, widget }))));
  /** How far past them each is, by the numbers of its page and of itself. */
  let levels = $state.raw<Record<number, Record<number, Level>>>({});
  const kinds = $derived(view === "Sensors" || view === "Editor" ? EVERYTHING : readBy([...widgets, ...limited.map(({ widget }) => widget)]));
  const opened = $derived(widgets.find(({ id }) => id === open));
  const person = $derived(discord.shown.voice?.people.find(({ id }) => id === friend));
  const hasVoice = $derived(view === "Page" && widgets.some(({ kind }) => kind === "voice"));
  /** Yours on Discord, where nothing else on the view says it. */
  const mine = $derived(view === "Voice" || hasVoice ? undefined : standing(discord.shown));
  const voice = $derived(discord.shown.faded ? null : discord.shown.voice);
  const where = $derived(voice?.channelId);
  /** The channels are in sight: always in their own view, and on a page while you are in none. */
  const looks = $derived(!!voice && (view === "Voice" || (hasVoice && !voice.channel)));
  const pageKey = (index: number) => `page ${index}`;
  /** The pages after the first have a number for a picture. */
  const views = $derived<{ key: string; name: string; icon: Component<{ size?: number }> | number; level?: Level }[]>([
    ...(profile?.pages ?? []).map(({ id, name }, index) => ({ key: pageKey(index), name, icon: index ? index + 1 : House, level: Math.max(0, ...Object.values(levels[id] ?? {})) as Level })),
    { key: "Voice", name: "Voice", icon: AudioLines },
    { key: "Sensors", name: "Sensors", icon: Gauge },
    ...(Trial ? [{ key: "Trial", name: "Trial", icon: FlaskConical }] : []),
  ]);
  const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
  const time = $derived.by(() => {
    // Looked at once a second, with everything else.
    void now;
    return clock.format(new Date());
  });

  async function start() {
    problem = "";
    try {
      const first = await dashboard.feed(kinds, (next) => {
        calledBefore ??= next.called;
        history.add(next.devices);
        now = next;
        layouts.heard(next.profile, next.layouts);
        compare(next);
      });
      options = { ...DEFAULTS, ...first.options };
      history.pace = options.pace;
      layouts.given = first.layouts;
      begin = first;
      discord.start();
      messages.start();
      if (first.trial) Trial = (await import("./Trial.svelte")).default;
    } catch (error) {
      problem = errorMessage(error);
    }
  }
  /** Each card with limits, against what was just read. */
  function compare({ devices, fans }: Now) {
    const next: typeof levels = {};
    for (const { page, widget } of limited) (next[page] ??= {})[widget.id] = level(watched(widget, devices, { ...options, fans }), widget.warn!, levels[page]?.[widget.id] ?? 0);
    levels = next;
  }
  async function attempt(what: () => Promise<void>) {
    try {
      await what();
      problem = "";
    } catch (error) {
      problem = errorMessage(error);
    }
  }

  let forget: ReturnType<typeof setTimeout>, keep: ReturnType<typeof setTimeout>;
  let unsaved: Options | undefined;
  async function save() {
    clearTimeout(keep);
    const chosen = unsaved;
    unsaved = undefined;
    if (chosen) await dashboard.setOptions(chosen);
  }
  function apply(next: Options) {
    options = unsaved = next;
    history.pace = next.pace;
    clearTimeout(keep);
    keep = setTimeout(() => void attempt(save), KEEP_AFTER);
  }
  function choose(change: Partial<Options>) {
    const what = Object.keys(change).join(), was = options;
    // One move of the slider is one change, however many steps it had.
    remember(what, what === "dim" && before?.what === what ? before.back : () => apply(was));
    apply({ ...options, ...change });
  }
  /** Another layout, and the way back to this one. `false`: it could not be kept. */
  async function keepProfile(next: Profile): Promise<boolean> {
    const was = layouts.profiles.find(({ id }) => id === next.id), kept = await layouts.save(next);
    if (kept && was) remember("layout", () => void layouts.save(was));
    return kept;
  }
  async function edited(next: Profile | null, page: number, left?: Profile) {
    // What cannot be kept is not thrown away for that: the editor stays, and says why.
    if (next && !(await keepProfile(next))) return;
    at = page;
    turnTo("Page");
    // "Cancel" is beside "Done": what was made until then is there again with the same button as everything else.
    if (left) remember("draft", () => { turnTo("Editor"); begun = left; });
  }
  function remember(what: string, back: () => void) {
    before = { what, back };
    clearTimeout(forget);
    forget = setTimeout(() => { before = undefined; }, UNDO_FOR);
  }
  function undo() {
    before?.back();
    before = undefined;
  }
  function turnTo(next: View) {
    view = next;
    open = friend = null;
    begun = undefined;
    approval.problem = "";
  }
  /** From the bar: a page, or a view. */
  function turn(key: string) {
    const index = (profile?.pages ?? []).findIndex((_, index) => pageKey(index) === key);
    if (index >= 0) at = index;
    turnTo(index >= 0 ? "Page" : key as View);
  }
  /** How soon a touch shows: told once the picture after it is there. */
  function touched() {
    if (begin?.trial) requestAnimationFrame(() => void dashboard.drawn());
  }

  // What is not on screen is not read.
  let asked = "";
  $effect(() => {
    if (!begin || kinds.join() === asked) return;
    asked = kinds.join();
    void attempt(() => dashboard.show(kinds));
  });
  $effect(() => {
    // After every step into a channel or out of one, they are looked at anew. Not whenever somebody speaks.
    void where;
    if (looks) return untrack(() => channels.watch());
  });
  $effect(() => {
    if (begin && widgets.some(({ kind }) => kind === "media")) void player.start();
  });
  // Another profile begins with its first page. Whatever is open meanwhile stays.
  const shownProfile = $derived(profile?.id);
  $effect(() => {
    void shownProfile;
    untrack(() => { at = 0; open = null; });
  });
  // Whoever leaves and comes back later does not bring their buttons along.
  $effect(() => {
    if (friend && !person) friend = null;
  });
  $effect(() => {
    const root = document.documentElement;
    root.dataset.text = textOf(options);
    root.style.setProperty("--larger", String(enlarged(grid, width, height)));
  });

  onMount(() => {
    void start();
    return leaveFocus(() => editing);
  });
</script>

<svelte:document onpointerdown={touched} />

{#snippet discordCard({ h }: Widget)}
  {@const series = instead(widgets, devices, units).slice(0, h > 2 ? 2 : 1)}
  <Voice shown={discord.shown} actions={discord} onopen={(id) => { friend = id; }}>
    {#if voice && channels.favourites.length}
      <div class="favourites" data-scrolls>{#each channels.favourites as place (place.id)}<Place {place} {voice} onjoin={(moves) => channels.join(place, moves)} />{/each}</div>
    {:else}
      <div class="graphs" style:--count={series.length}><Plots {series} {history} {units} /></div>
    {/if}
  </Voice>
{/snippet}

<main>
{#if view === "Editor" && profile}
  <Editor profile={layouts.profiles.find(({ id }) => id === begun?.id) ?? profile} {begun} {at} {grid} {width} {height} text={textOf(options)} {devices} {history} {units} {problem} ontype={begin?.onPanel ? dashboard.setMode : undefined} ondone={edited} />
{:else}
  <div class="view">
    {#if !begin}
      <!-- Not for long enough to say anything. -->
    {:else if view === "Sensors"}
      <Sensors {devices} {units} {approval} />
    {:else if view === "Voice"}
      <div class="whole">
        <VoiceView shown={discord.shown} actions={discord} {channels} {messages} shows={showsOf(options)} onshow={(shows) => choose({ messages: shows })} onopen={(id) => { friend = id; }} />
        {#if person}<Close {person} actions={discord} onclose={() => { friend = null; }} />{/if}
      </div>
    {:else if view === "Settings"}
      <Settings {options} {grid} {page} profile={profile?.name ?? ""} cards={devices.filter(({ kind }) => kind === "gpu")} discord={discord.shown} {approval} onconnect={discord.connect} onchange={choose}
        onready={(ready) => { if (profile && page) void keepProfile(withPage(profile, { ...page, ready, own: {} })); }} onedit={() => turnTo("Editor")} onprofiles={() => turnTo("Profiles")} />
    {:else if view === "Profiles"}
      <Profiles {layouts} {grid} onclose={() => turnTo("Settings")} />
    {:else if view === "Trial" && Trial && now?.trial}
      <Trial trial={now.trial} {editing} onPanel={begin.onPanel} onproblem={(text) => { problem = text; }} />
    {:else}
      <Cards {widgets} {grid} {devices} {history} {units} levels={page && levels[page.id]} {player} onopen={({ id }) => { open = id; }} voice={discordCard}>
        {#if !widgets.length}<button class="glass empty" onclick={() => turnTo("Editor")}>This page is empty. Tap to put something on it.</button>{/if}
        {#if opened}<Detail card={whole(opened, devices, units)} {history} {units} onclose={() => { open = null; }} />
        {:else if person}<Close {person} actions={discord} onclose={() => { friend = null; }} />{/if}
      </Cards>
    {/if}
  </div>
  <Bar {views} view={view === "Page" ? pageKey(Math.max(0, profile?.pages.indexOf(page!) ?? 0)) : view} onturn={turn} settings={view === "Settings" || view === "Profiles"} onsettings={() => turnTo(view === "Settings" ? "Page" : "Settings")} problem={problem || (view === "Settings" ? approval.problem : "") || (layouts.given?.lost ? "Your settings could not be read. Older ones: Settings, Profile." : "")} onretry={begin ? undefined : start}
    note={now?.tookFocus ? "A touch took the keyboard from your game." : begin?.onPanel && editing ? "Typing. The game waits." : ""}
    onundo={before && undo} standing={mine} message={view === "Voice" ? null : messages.fresh} onmessage={() => turnTo("Voice")} {time} onputaway={() => attempt(dashboard.putAway)} onclose={() => attempt(() => save().then(dashboard.close))} />
{/if}
</main>
{#if options.dim}<div class="dim" aria-hidden="true" style:opacity={options.dim / 100}></div>{/if}
{#key calls}
  {#if calls > 0}<div class="here" aria-hidden="true"></div>{/if}
{/key}

<style>
  main { display: grid; grid-template-rows: minmax(0, 1fr) auto; gap: var(--gap); height: 100%; padding: var(--gap); background: var(--shell-fill); }

  .view { min-width: 0; min-height: 0; }

  .empty { width: 100%; height: 100%; color: var(--text-2); font: inherit; font-size: var(--fs-lg); cursor: pointer; }

  .graphs { height: 100%; }

  .whole { position: relative; height: 100%; }

  /* In no channel: the favourites stand where the friends will. */
  .favourites { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: minmax(64px, 140px); gap: 10px; height: 100%; overflow-y: auto; }

  /* For the night: the panel's own light cannot be changed from here. */
  .dim { position: fixed; inset: 0; background: #000; pointer-events: none; }

  /* Called while it was open: its edge lights up once, to be found. */
  .here { position: fixed; inset: 0; border: 6px solid var(--accent); opacity: 0; pointer-events: none; animation: here 900ms var(--ease-out); }

  @keyframes here { 0%, 40% { opacity: 1; } 100% { opacity: 0; } }
</style>
