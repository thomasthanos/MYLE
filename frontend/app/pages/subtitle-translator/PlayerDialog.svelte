<script module lang="ts">
  export type PlayerSelection = { track: number; version: "original" | "reviewed" | "burned" };
  /** The episode to open on: its place in the folder, the one to go on with, or the first enhanced one still to watch. */
  export type PlayerStart = number | "continue" | "enhanced" | null;
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import AudioLines from "@lucide/svelte/icons/audio-lines";
  import Captions from "@lucide/svelte/icons/captions";
  import Check from "@lucide/svelte/icons/check";
  import FileUp from "@lucide/svelte/icons/file-up";
  import Film from "@lucide/svelte/icons/film";
  import Gauge from "@lucide/svelte/icons/gauge";
  import Maximize from "@lucide/svelte/icons/maximize";
  import Minimize from "@lucide/svelte/icons/minimize";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import RotateCw from "@lucide/svelte/icons/rotate-cw";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import Volume2 from "@lucide/svelte/icons/volume-2";
  import X from "@lucide/svelte/icons/x";
  import Select from "../../../lib/components/Select.svelte";
  import { portal } from "../../../lib/portal";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { formatRelative } from "../../../lib/format";
  import { clock as time, nextEpisode, percentOf, playerKey, WATCH_EVENT, watchApi, type Watch, type WatchList } from "./watched";
  import type { EnhancementKind } from "./EnhanceDialog.svelte";

  type Playlist = { token: string; paths: string[]; index: number; enhanced: boolean[] };
  type Track = { id: number; name: string };
  type Playback = {
    mode: "idle" | "loading" | "playing" | "paused" | "ended" | "error";
    position: number; duration: number; audioId: number; subtitleId: number;
    audio: Track[]; subtitles: Track[]; subtitleFile: string | null; notice: string | null;
  };
  /** The mouse over the video, which is a window of its own in front of the page. */
  type Pointer = "move" | "click" | "double";
  type Control = { type: "pause" | "play" } | { type: "seek" | "speed" | "volume" | "audio" | "subtitle"; value: number };
  type SavedPlayer = { speed: number; volume: number; autoNext: boolean; preferEnhanced: boolean };

  const controlsDelay = 3000;
  /** How long the engine may still answer with the state from before Play or Pause. */
  const toggleDelay = 900;
  /** How often the list looks for enhancements that finished since. */
  const enhancedEvery = 3000;
  /** How often the place in the episode is kept on this PC, and sent to the account. */
  const saveEvery = 5000;
  const sendEvery = 60_000;
  const speeds = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
  const speedOptions = speeds.map((value) => ({ value: String(value), label: value + "×" }));
  let { selection, enhancement, start = null, onclose }: {
    selection: PlayerSelection | null; enhancement: EnhancementKind | null; start?: PlayerStart; onclose: () => void;
  } = $props();
  let playlist = $state<Playlist>();
  let playback = $state<Playback>();
  let current = $state(0);
  let stage: HTMLElement;
  let sheet: HTMLElement;
  let transport: HTMLElement;
  let center = $state<HTMLElement>();
  let episodeList = $state<HTMLOListElement>();
  let busy = $state(true);
  let fullscreen = $state(false);
  let switchingFullscreen = $state(false);
  let controlsVisible = $state(true);
  let hovering = $state(false);
  let issue = $state("");
  let scrubbing = $state<number | null>(null);
  const saved = readSaved();
  let watches = $state<Watch[]>([]);
  /** Where the user was before this, offered while another episode plays. */
  let goOn = $state<number | null>(null);
  let speed = $state(saved.speed);
  let volume = $state(saved.volume);
  let autoNext = $state(saved.autoNext);
  /** Episodes with a finished enhancement, by their place in the list. */
  let enhanced = $state<boolean[]>([]);
  let preferEnhanced = $state(saved.preferEnhanced);
  let playingEnhanced = $state(false);
  let findingEnhanced = false;
  let live = false;
  let polling = false;
  let episodeGeneration = 0;
  let layoutFrame = 0;
  let movingControls = false;
  let hideControlsTimer = 0;
  let hoverTimer = 0;
  let toggled: { mode: "playing" | "paused"; until: number } | null = null;
  let lastLayout = "";
  let lastSave = 0;
  let lastSend = Date.now();
  let watchReads = 0;
  let handledEnd = false;

  const selectedPath = $derived(playlist?.paths[current]);
  const subtitleOptions = $derived([
    { value: "-1", label: "Subtitles off" },
    ...(playback?.subtitles.filter((track) => track.id !== -1).map(trackOption) ?? []),
  ]);
  const audioOptions = $derived(playback?.audio.filter((track) => track.id !== -1).map(trackOption) ?? []);
  const activeAudio = $derived(audioOptions.find(({ value }) => value === String(playback?.audioId))?.label);
  const activeSubtitle = $derived(playback?.subtitleFile || subtitleOptions.find(({ value }) => value === String(playback?.subtitleId))?.label);
  const watchedCount = $derived(watches.filter((watch) => watch.watched).length);
  const versionTip = $derived(playingEnhanced ? "Playing the enhanced version\nSwitch to the original" : "Enhanced version ready\nSwitch to it");
  const mode = $derived(playback?.mode);
  const playable = $derived(!busy && !!playback && ["playing", "paused", "ended"].includes(playback.mode));
  /** Play or Pause in the middle of the video: always while paused, else with the pointer. */
  const centerVisible = $derived(playable && (mode === "paused" || (mode === "playing" && (fullscreen ? controlsVisible : hovering))));

  function readSaved(): SavedPlayer {
    try {
      const state = JSON.parse(localStorage.getItem(playerKey) ?? "{}") as Partial<SavedPlayer>;
      return {
        speed: state.speed && speeds.includes(state.speed) ? state.speed : 1,
        volume: typeof state.volume === "number" && Number.isFinite(state.volume) ? Math.min(100, Math.max(0, state.volume)) : 75,
        autoNext: state.autoNext !== false,
        preferEnhanced: state.preferEnhanced !== false,
      };
    } catch { return { speed: 1, volume: 75, autoNext: true, preferEnhanced: true }; }
  }

  /** Keeps the choices on this PC, next to earlier progress that was not taken over yet. */
  function keepChoices() {
    try {
      const before = JSON.parse(localStorage.getItem(playerKey) ?? "{}") as object;
      localStorage.setItem(playerKey, JSON.stringify({ ...before, speed, volume, autoNext, preferEnhanced }));
    } catch { /* Playback still works if local storage is unavailable. */ }
  }

  /** These two follow the account. */
  function keepPreferences() {
    keepChoices();
    void watchApi.preferences(speed, autoNext).catch(() => {});
  }

  /** Keeps the place in this episode. A preview is a short sample, not the episode. */
  async function save(send = false, ended = false) {
    const path = selectedPath;
    if (!path || !playback || enhancement === "preview") return;
    if (!ended && (!playback.duration || (mode !== "playing" && mode !== "paused"))) return;
    lastSave = Date.now();
    if (send) lastSend = lastSave;
    try { await watchApi.save(path, playback.position, playback.duration, ended, send); }
    catch { /* The next save tries again. */ }
  }

  async function readWatched(): Promise<WatchList | undefined> {
    if (!playlist) return;
    const read = ++watchReads;
    try {
      const list = await watchApi.list(playlist.paths);
      if (live && read === watchReads) watches = list.episodes;
      return list;
    } catch { /* The list keeps what it knew. */ }
  }

  async function mark(index: number) {
    if (!playlist) return;
    try { await watchApi.mark(playlist.paths[index], !watches[index]?.watched); }
    catch (error) { if (live) issue = String(error); }
  }

  function title(path: string) { return filename(path).replace(/\.[^.]+$/, ""); }
  function filename(path: string) { return path.split(/[\\/]/).at(-1) ?? path; }
  function trackOption(track: Track) { return { value: String(track.id), label: track.name }; }

  /** Plays an episode from where it was left, or from `from`. */
  async function load(index: number, from?: number) {
    if (!playlist?.paths[index] || !live) return;
    const generation = ++episodeGeneration;
    const kept = save(true);
    busy = true;
    issue = "";
    playback = undefined;
    scrubbing = null;
    handledEnd = false;
    toggled = null;
    current = index;
    if (goOn === index) goOn = null;
    try {
      await kept;
      if (enhancement === "preview") from = 0;
      from ??= (await readWatched())?.episodes[index]?.resume ?? 0;
      if (!live || generation !== episodeGeneration) return;
      const opened = await invoke<{ enhanced: boolean }>("subtitle_translator_player_load", {
        token: playlist.token, index, start: Math.round(from),
        enhanced: preferEnhanced,
      });
      if (live && generation === episodeGeneration) playingEnhanced = opened.enhanced;
    } catch (error) {
      if (live && generation === episodeGeneration) issue = String(error);
    } finally {
      if (live && generation === episodeGeneration) busy = false;
    }
  }

  /** Episodes become available here as the enhancement that is running finishes them. */
  async function findEnhanced() {
    if (!playlist || !live || findingEnhanced) return;
    findingEnhanced = true;
    try {
      const found = await invoke<boolean[]>("subtitle_translator_player_enhanced", { token: playlist.token });
      if (live) enhanced = found;
    } catch { /* The list keeps what it knew; the next look tries again. */ }
    finally { findingEnhanced = false; }
  }

  /** Plays the other version of this episode, from the same place. */
  function switchVersion() {
    if (busy || (!playingEnhanced && !enhanced[current])) return;
    preferEnhanced = !playingEnhanced;
    keepChoices();
    void load(current, playable && mode !== "ended" ? playback?.position : undefined);
  }

  function firstEpisode(opened: Playlist) {
    if (typeof start === "number") return opened.paths[start] ? start : opened.index;
    if (start === "continue") return nextEpisode(watches) ?? opened.index;
    if (start !== "enhanced") return opened.index;
    const ready = opened.paths.map((_, index) => index).filter((index) => opened.enhanced[index]);
    return ready.find((index) => !watches[index]?.watched) ?? ready[0] ?? opened.index;
  }

  async function poll() {
    if (!playlist || !live || busy || polling) return;
    const generation = episodeGeneration;
    polling = true;
    try {
      const status = await invoke<Playback>("subtitle_translator_player_status", { token: playlist.token });
      if (!live || generation !== episodeGeneration) return;
      const settled = status.mode !== "playing" && status.mode !== "paused";
      if (toggled && (settled || status.mode === toggled.mode || Date.now() > toggled.until)) toggled = null;
      playback = toggled ? { ...status, mode: toggled.mode } : status;
      if (playback.mode === "playing" && Date.now() - lastSave >= saveEvery) void save(Date.now() - lastSend >= sendEvery);
      if (status.mode === "ended" && !handledEnd) {
        handledEnd = true;
        await save(true, true);
        if (autoNext && current + 1 < playlist.paths.length) await load(current + 1);
      }
    } catch (error) {
      if (live) issue = String(error);
    } finally { polling = false; }
  }

  async function control(control: Control) {
    if (!playlist) return;
    try { await invoke("subtitle_translator_player_control", { token: playlist.token, control }); }
    catch (error) { if (live) issue = String(error); }
  }

  function toggle() {
    if (!playable) return;
    if (!playback || playback.mode === "ended") return void load(current, 0);
    const next = playback.mode === "playing" ? "paused" : "playing";
    toggled = { mode: next, until: Date.now() + toggleDelay };
    playback = { ...playback, mode: next };
    void control({ type: next === "paused" ? "pause" : "play" });
    if (next === "paused") void save(true);
  }

  function pointer(what: Pointer) {
    if (what === "move") return hover();
    sheet.focus({ preventScroll: true });
    // The first click of a double click has paused or resumed already: that is undone.
    toggle();
    if (what === "double") void changeFullscreen(!fullscreen);
    else hover();
  }

  /** The pointer is on the video: its controls show until it rests for a while. */
  function hover() {
    revealControls();
    hovering = true;
    window.clearTimeout(hoverTimer);
    hoverTimer = window.setTimeout(() => hovering = false, controlsDelay);
  }

  function seek(value: number) {
    if (!playback?.duration) return;
    const next = Math.max(0, Math.min(playback.duration, value));
    playback = { ...playback, position: next };
    void control({ type: "seek", value: next });
  }

  async function importSubtitles() {
    if (!playlist) return;
    issue = "";
    try { await invoke("subtitle_translator_player_import_subtitles", { token: playlist.token }); }
    catch (error) { if (live) issue = String(error); }
  }

  async function changeFullscreen(next: boolean) {
    if (!playlist || switchingFullscreen || fullscreen === next) return;
    switchingFullscreen = true;
    try {
      await invoke("subtitle_translator_player_fullscreen", { token: playlist.token, fullscreen: next });
      if (!live) return;
      fullscreen = next;
      sheet.focus({ preventScroll: true });
    } catch (error) {
      if (live) issue = String(error);
    } finally {
      if (live) switchingFullscreen = false;
    }
  }

  function revealControls() {
    if (!fullscreen) return;
    controlsVisible = true;
    window.clearTimeout(hideControlsTimer);
    if (mode !== "playing") return;
    hideControlsTimer = window.setTimeout(() => {
      if (!live || !fullscreen || mode !== "playing") return;
      if (scrubbing !== null || transport.querySelector('[aria-expanded="true"]')) {
        revealControls();
        return;
      }
      if (transport.contains(document.activeElement)) sheet.focus({ preventScroll: true });
      controlsVisible = false;
    }, controlsDelay);
  }

  $effect(() => {
    if (fullscreen) revealControls();
    else {
      window.clearTimeout(hideControlsTimer);
      controlsVisible = true;
    }
  });

  function scheduleLayout() {
    cancelAnimationFrame(layoutFrame);
    layoutFrame = requestAnimationFrame(() => {
      if (!live || !playlist || !stage || !sheet) return;
      const video = stage.getBoundingClientRect();
      const frame = sheet.getBoundingClientRect();
      const ratio = window.devicePixelRatio || 1;
      const show = mode === "playing" || mode === "paused";
      const menuId = transport?.querySelector('[aria-expanded="true"]')?.getAttribute("aria-controls");
      const menu = menuId ? document.getElementById(menuId) : null;
      const tooltip = !fullscreen || controlsVisible ? document.querySelector<HTMLElement>('.tooltip.placed[role="tooltip"]') : null;
      // The Win32 video overlaps the webview. Cut out only the visible shapes in front of it.
      const overlays = [centerVisible ? center : null, fullscreen ? transport : null, menu, tooltip].flatMap((element) => {
        if (!element) return [];
        const rect = element.getBoundingClientRect();
        if (rect.left >= video.right || rect.right <= video.left || rect.top >= video.bottom || rect.bottom <= video.top) return [];
        return [{
          left: Math.round(rect.left * ratio),
          top: Math.round(rect.top * ratio),
          right: Math.round(rect.right * ratio),
          bottom: Math.round(rect.bottom * ratio),
          radius: Math.round(parseFloat(getComputedStyle(element).borderTopLeftRadius) * ratio) || 0,
        }];
      });
      const bounds = {
        left: Math.round(Math.max(video.left, frame.left) * ratio),
        top: Math.round(Math.max(video.top, frame.top) * ratio),
        right: show ? Math.round(Math.min(video.right, frame.right) * ratio) : 0,
        bottom: show ? Math.round(Math.min(video.bottom, frame.bottom) * ratio) : 0,
        overlays,
        hideCursor: fullscreen && !controlsVisible && mode === "playing",
      };
      if (movingControls) scheduleLayout();
      const key = JSON.stringify(bounds);
      if (lastLayout === key) return;
      lastLayout = key;
      void invoke("subtitle_translator_player_layout", { token: playlist.token, bounds })
        .catch((error) => { if (live) issue = String(error); });
    });
  }

  function controlsTransition(event: TransitionEvent) {
    if (event.target !== transport || event.propertyName !== "transform") return;
    movingControls = event.type === "transitionrun";
    scheduleLayout();
  }

  $effect(() => {
    void playlist; void mode; void fullscreen; void controlsVisible; void centerVisible; void center;
    scheduleLayout();
  });

  $effect(() => {
    episodeList?.children.item(current)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  function keydown(event: KeyboardEvent) {
    if (event.key === "Tab") revealControls();
    if (event.defaultPrevented) return;
    if (event.key === "Escape" && !sheet?.querySelector("[aria-expanded=true]")) {
      event.preventDefault();
      if (fullscreen) void changeFullscreen(false);
      else onclose();
      return;
    }
    // The key's place, not its letter: it types φ with a Greek keyboard.
    if (event.code === "KeyF" && !event.ctrlKey && !event.altKey && !event.metaKey) {
      event.preventDefault();
      if (!event.repeat) void changeFullscreen(!fullscreen);
      return;
    }
    revealControls();
    const target = event.target instanceof HTMLElement ? event.target : null;
    // A slider and an open menu use the arrows themselves; a button that was just clicked does not.
    if (target?.closest("input, [role=listbox], [aria-expanded=true]")) return;
    if (event.key === " " && playable && !target?.closest("button")) { event.preventDefault(); toggle(); }
    if ((event.key === "ArrowRight" || event.key === "ArrowLeft") && playable) {
      event.preventDefault();
      seek((playback?.position ?? 0) + (event.key === "ArrowRight" ? 10000 : -10000));
    }
  }

  onMount(() => {
    live = true;
    const observer = new ResizeObserver(scheduleLayout);
    observer.observe(stage);
    observer.observe(transport);
    const menus = new MutationObserver(scheduleLayout);
    menus.observe(transport, { subtree: true, childList: true, attributes: true, attributeFilter: ["aria-expanded", "style"] });
    const isTooltip = (node: Node) => node instanceof Element && node.matches('.tooltip[role="tooltip"]');
    const tooltips = new MutationObserver((changes) => {
      if (changes.some(({ target, addedNodes, removedNodes }) => isTooltip(target)
        || Array.from(addedNodes).some(isTooltip) || Array.from(removedNodes).some(isTooltip))) scheduleLayout();
    });
    tooltips.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style"] });
    const timer = window.setInterval(poll, 300);
    const enhancedTimer = window.setInterval(findEnhanced, enhancedEvery);
    window.addEventListener("resize", scheduleLayout);
    const leave = () => void save(true);
    window.addEventListener("pagehide", leave);
    const changes = listen(WATCH_EVENT, () => void readWatched());
    const pointers = listen<Pointer>("subtitle-player-pointer", ({ payload }) => { if (live) pointer(payload); });
    void (async () => {
      try {
        const opened = await invoke<Playlist>("subtitle_translator_player_open", { selection, enhancement });
        if (!live) {
          await invoke("subtitle_translator_player_close", { token: opened.token });
          return;
        }
        playlist = opened;
        enhanced = opened.enhanced;
        // Asked for an enhanced episode: an earlier switch to the originals does not count.
        if (start === "enhanced" || (typeof start === "number" && opened.enhanced[start])) preferEnhanced = true;
        const preferences = (await readWatched())?.preferences;
        if (!live) return;
        if (preferences) {
          if (speeds.includes(preferences.speed)) speed = preferences.speed;
          autoNext = preferences.autoNext;
        }
        keepChoices();
        await control({ type: "volume", value: volume });
        await control({ type: "speed", value: speed });
        const first = firstEpisode(opened);
        const next = nextEpisode(watches);
        if (next !== first) goOn = next;
        await load(first);
      } catch (error) {
        if (live) { issue = String(error); busy = false; }
      }
    })();
    return () => {
      live = false;
      void save(true);
      observer.disconnect();
      menus.disconnect();
      tooltips.disconnect();
      cancelAnimationFrame(layoutFrame);
      window.clearInterval(timer);
      window.clearInterval(enhancedTimer);
      window.clearTimeout(hideControlsTimer);
      window.clearTimeout(hoverTimer);
      void pointers.then((stop) => stop()).catch(() => {});
      window.removeEventListener("resize", scheduleLayout);
      window.removeEventListener("pagehide", leave);
      void changes.then((stop) => stop()).catch(() => {});
      if (playlist) void invoke("subtitle_translator_player_close", { token: playlist.token }).catch(() => {});
    };
  });
</script>

<svelte:window onkeydown={keydown} onpointermove={revealControls} onpointerdown={revealControls} />
<div class="backdrop" class:fullscreen role="presentation" {@attach portal}>
  <div class="player myle-video-player glass glass--3" class:fullscreen bind:this={sheet} onscroll={scheduleLayout}
    role="dialog" aria-modal="true" aria-label="MYLE Player" tabindex="-1" {@attach dialogFocus}>
    <header>
      <Film size={20} aria-hidden="true" />
      <div class="heading">
        <h2 id="player-title">MYLE Player</h2>
        {#if selectedPath}<p class="muted" title={selectedPath}>{filename(selectedPath)}</p>{/if}
      </div>
      {#if playback && playingEnhanced}<span class="playing-version"><Sparkles size={13} aria-hidden="true" /> Playing enhanced</span>
      {:else if playback && enhanced[current]}<span class="playing-version original">Playing original</span>{/if}
      <button class="icon-btn" type="button" aria-label="Close player" data-tip="Close player" onclick={onclose}><X size={20} /></button>
    </header>

    <div class="layout" class:solo={!playlist}>
      {#if playlist && !fullscreen}
        <aside class="episode-rail" aria-label="Episodes">
          <div class="rail-heading">
            <h3>Episodes</h3>
            <span>{watchedCount} of {playlist.paths.length} watched</span>
          </div>
          {#if goOn !== null && playlist.paths[goOn]}
            {@const index = goOn}
            {@const resume = watches[index]?.resume}
            <button class="btn small primary go-on" type="button" disabled={busy} title={filename(playlist.paths[index])} onclick={() => load(index)}>
              <Play size={13} aria-hidden="true" /><span>Continue {title(playlist.paths[index])}{resume ? " at " + time(resume) : ""}</span>
            </button>
          {/if}
          <ol class="episode-list" bind:this={episodeList}>
            {#each playlist.paths as path, index (path)}
              {@const watch = watches[index]}
              {@const playing = index === current && playback && playback.duration > 0 && mode !== "ended" ? playback : null}
              {@const position = playing?.position ?? watch?.resume ?? 0}
              {@const duration = playing?.duration ?? watch?.duration ?? 0}
              {@const status = position ? time(position) + (duration ? " / " + time(duration) : "")
                : watch?.watched ? "Watched" + (watch.marked > 1 ? " · " + formatRelative(watch.marked) : "") : "Not started"}
              <li class:current={current === index}>
                <button class="episode" aria-current={current === index ? "true" : undefined}
                  type="button" disabled={busy} title={filename(path)}
                  aria-label={`${filename(path)}, ${enhanced[index] ? "enhanced, " : ""}${watch?.watched && position ? "watched, " : ""}${status}`}
                  onclick={() => { if (index !== current) void load(index); }}>
                  <span class="episode-heading">
                    <span class="episode-title" class:seen={watch?.watched}>{title(path)}</span>
                    {#if enhanced[index]}<Sparkles size={12} aria-hidden="true" />{/if}
                  </span>
                  {#if position}<span class="watch-track" aria-hidden="true"><span class="watch-fill" style:width={percentOf(position, duration) + "%"}></span></span>{/if}
                  <span class="watch-status" aria-hidden="true">{status}</span>
                </button>
                {#if enhancement !== "preview"}
                  <button class="mark" type="button" aria-pressed={!!watch?.watched} aria-label={"Watched: " + title(path)}
                    data-tip={watch?.watched ? "Mark as not watched" : "Mark as watched"} onclick={() => mark(index)}>
                    <Check size={13} strokeWidth={2.6} aria-hidden="true" />
                  </button>
                {/if}
              </li>
            {/each}
          </ol>
          {#if playlist.paths.length > 1}
            <label class="next-option">
              <input type="checkbox" checked={autoNext} onchange={(event) => { autoNext = event.currentTarget.checked; keepPreferences(); }} />
              Auto-play next episode
            </label>
          {/if}
        </aside>
      {/if}
      <div class="screen">
        <div class="stage" bind:this={stage}>
          {#if busy || playback?.mode === "loading"}<p role="status">Opening video…</p>
          {:else if playback?.mode === "ended"}<p>Episode finished</p>
          {:else if playback?.mode === "error"}<p role="alert">This video could not be played.</p>
          {:else if !playback && issue}<p role="alert">{issue}</p>
          {/if}
          {#if centerVisible}
            <!-- The keyboard has Space and the button below for this. -->
            <button class="center-toggle" type="button" tabindex="-1" aria-hidden="true" bind:this={center}
              onclick={() => { toggle(); hover(); }} onpointermove={hover}>
              {#if mode === "playing"}<Pause size={38} />{:else}<Play size={38} />{/if}
            </button>
          {/if}
        </div>
        <div class="transport" bind:this={transport} class:controls-hidden={fullscreen && !controlsVisible}
          inert={fullscreen && !controlsVisible} ontransitionrun={controlsTransition}
          ontransitionend={controlsTransition} ontransitioncancel={controlsTransition}>
          {#if playback?.notice || (playback && issue)}<p class="feedback" role="alert">{issue || playback?.notice}</p>{/if}
          <label class="timeline">
            <span class="time">{time(scrubbing ?? playback?.position ?? 0)}</span>
            <input type="range" min="0" max={playback?.duration || 1} step="1"
              value={scrubbing ?? playback?.position ?? 0} disabled={!playable}
              aria-label="Playback position" aria-valuetext={time(scrubbing ?? playback?.position ?? 0)}
              oninput={(event) => scrubbing = Number(event.currentTarget.value)}
              onpointercancel={() => scrubbing = null}
              onchange={(event) => { seek(Number(event.currentTarget.value)); scrubbing = null; }} />
            <span class="time">{time(playback?.duration ?? 0)}</span>
          </label>
          <div class="transport-controls">
            <div class="playback-buttons">
              {#if playlist && playlist.paths.length > 1}
                <button class="icon-btn" type="button" aria-label="Previous episode" data-tip="Previous episode" disabled={busy || current === 0} onclick={() => load(current - 1)}><SkipBack size={18} /></button>
              {/if}
              <button class="icon-btn" type="button" aria-label="Back 10 seconds" data-tip="Back 10 seconds" disabled={!playable} onclick={() => seek((playback?.position ?? 0) - 10000)}><RotateCcw size={17} /></button>
              <button class="btn primary play-toggle" type="button" aria-label={mode === "playing" ? "Pause" : "Play"}
                data-tip={mode === "playing" ? "Pause" : "Play"} disabled={!playable} onclick={toggle}>
                {#if mode === "playing"}<Pause size={18} />{:else}<Play size={18} />{/if}
              </button>
              <button class="icon-btn" type="button" aria-label="Forward 10 seconds" data-tip="Forward 10 seconds" disabled={!playable} onclick={() => seek((playback?.position ?? 0) + 10000)}><RotateCw size={17} /></button>
              {#if playlist && playlist.paths.length > 1}
                <button class="icon-btn" type="button" aria-label="Next episode" data-tip="Next episode" disabled={busy || current + 1 >= playlist.paths.length} onclick={() => load(current + 1)}><SkipForward size={18} /></button>
              {/if}
            </div>
            <div class="playback-options">
              {#if enhanced[current] || playingEnhanced}
                <button class="btn small version-toggle" type="button" aria-pressed={playingEnhanced} aria-label="Enhanced version"
                  data-tip={versionTip} disabled={busy} onclick={switchVersion}><Sparkles size={14} aria-hidden="true" /> {playingEnhanced ? "Enhanced" : "Original"}</button>
              {/if}
              <Select value={String(speed)} options={speedOptions} placement="top" animate={false} ariaLabel="Playback speed"
                tip={`Playback speed · ${speed}×`} onchange={(value) => { speed = Number(value); keepPreferences(); void control({ type: "speed", value: speed }); }}>
                {#snippet icon()}<Gauge size={18} aria-hidden="true" />{/snippet}
              </Select>
              {#if audioOptions.length > 1}
                <Select value={String(playback?.audioId ?? -1)} options={audioOptions} placement="top" animate={false}
                  ariaLabel="Audio track" tip={activeAudio ? `Audio track\n${activeAudio}` : "Audio track"}
                  onchange={(value) => control({ type: "audio", value: Number(value) })}>
                  {#snippet icon()}<AudioLines size={17} aria-hidden="true" />{/snippet}
                </Select>
              {/if}
              <Select value={String(playback?.subtitleId ?? -1)} options={subtitleOptions} placement="top" animate={false}
                disabled={!playable} ariaLabel="Subtitle track" tip={activeSubtitle ? `Subtitles\n${activeSubtitle}` : "Subtitles"}
                onchange={(value) => control({ type: "subtitle", value: Number(value) })}>
                {#snippet icon()}<Captions size={18} aria-hidden="true" />{/snippet}
              </Select>
              <button class="icon-btn" type="button" disabled={!playable || mode === "ended"} aria-label="Import subtitles"
                data-tip="Import subtitles" onclick={importSubtitles}><FileUp size={17} /></button>
              <label class="volume" data-tip="Volume"><Volume2 size={17} /><input type="range" min="0" max="100" step="1" bind:value={volume} aria-label="Volume"
                oninput={(event) => { volume = Number(event.currentTarget.value); keepChoices(); void control({ type: "volume", value: volume }); }} /></label>
              <button class="icon-btn" type="button" aria-label={fullscreen ? "Exit fullscreen" : "Fullscreen"}
                data-tip={fullscreen ? "Exit fullscreen (Esc)" : "Fullscreen (F)"}
                aria-keyshortcuts={fullscreen ? "Escape F" : "F"} disabled={!playlist || switchingFullscreen} onclick={() => changeFullscreen(!fullscreen)}>
                {#if fullscreen}<Minimize size={18} />{:else}<Maximize size={18} />{/if}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 125; display: grid; place-items: center; padding: 18px; background: var(--modal-backdrop, #000b); }
  .player { display: flex; flex-direction: column; width: min(1240px, 100%); max-height: 100%; overflow: hidden; border: 1px solid var(--panel-rim); border-radius: var(--radius-lg); background: var(--bg-solid-panel); box-shadow: var(--panel-edge); outline: none; }
  header { display: flex; flex: none; align-items: center; gap: 12px; padding: 13px 17px; border-bottom: 1px solid var(--glass-border); }
  header > :global(svg) { color: rgb(var(--accent-soft-rgb)); }
  .heading { flex: 1; min-width: 0; }
  .heading h2 { margin: 0; font-size: 19px; }
  .heading p { margin: 2px 0 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: 13px; }
  .layout { display: grid; grid-template-columns: clamp(185px, 22%, 236px) minmax(0, 1fr); grid-template-rows: minmax(0, auto); min-height: 0; }
  .layout.solo { grid-template-columns: minmax(0, 1fr); }
  .episode-rail { display: flex; flex-direction: column; min-width: 0; min-height: 0; contain: size; border-right: 1px solid var(--glass-border); }
  .rail-heading { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; padding: 14px 14px 9px; }
  .rail-heading h3 { margin: 0; font-size: 15px; }
  .rail-heading span { color: var(--text-3); font-size: 12px; font-variant-numeric: tabular-nums; }
  .episode-list { flex: 1; min-height: 0; overflow-y: auto; overscroll-behavior: contain; scrollbar-gutter: stable; list-style: none; margin: 0; padding: 0 7px; }
  .episode-list::-webkit-scrollbar, .transport :global(.select-menu::-webkit-scrollbar) { width: 9px; }
  .episode-list::-webkit-scrollbar-thumb, .transport :global(.select-menu::-webkit-scrollbar-thumb) { border-width: 2px; background-color: var(--scroll-thumb-hover); }
  .episode-list li { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; border: 1px solid transparent; border-radius: 8px; }
  .episode-list li:hover { background: var(--hover); }
  .episode-list li.current { background: var(--selected); border-color: rgb(var(--accent-rgb) / 0.26); }
  .episode { display: grid; gap: 5px; min-width: 0; padding: 8px 4px 8px 9px; border: 0; border-radius: 8px; background: transparent; color: var(--text-1); text-align: left; font-size: 12px; cursor: pointer; }
  .episode:focus-visible, .mark:focus-visible { outline: 2px solid rgb(var(--accent-rgb)); outline-offset: -2px; }
  .episode-heading { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .episode-heading :global(svg) { flex: none; color: rgb(var(--accent-soft-rgb)); }
  .episode-title { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .episode-title.seen { color: var(--text-2); }
  .mark { display: grid; place-items: center; width: 22px; height: 22px; margin-right: 6px; padding: 0; border: 1px solid var(--text-3); border-radius: 50%; background: transparent; color: transparent; cursor: pointer; }
  .mark:hover { border-color: rgb(var(--accent-soft-rgb)); color: var(--text-2); }
  .mark[aria-pressed="true"] { border-color: transparent; background: rgb(var(--accent-rgb)); color: #fff; }
  .btn.go-on { display: flex; align-items: center; justify-content: center; gap: 6px; min-width: 0; margin: 0 10px 9px; }
  .go-on span { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .playing-version { display: flex; flex: none; align-items: center; gap: 6px; padding: 4px 10px; border: 1px solid rgb(var(--accent-rgb) / 0.4); border-radius: 999px; background: var(--selected); color: var(--text-1); font-size: 12px; }
  .playing-version.original { border-color: var(--glass-border); background: transparent; color: var(--text-2); }
  .version-toggle { min-height: 30px; border-radius: 999px; }
  .version-toggle[aria-pressed="true"] { background: var(--selected); border-color: rgb(var(--accent-rgb) / 0.4); color: var(--text-1); }
  .watch-status { color: var(--text-3); font-size: 11px; font-variant-numeric: tabular-nums; }
  .watch-track { display: block; height: 3px; border-radius: 999px; overflow: hidden; background: var(--glass-border); }
  .watch-fill { display: block; height: 100%; border-radius: inherit; background: rgb(var(--accent-soft-rgb)); }
  .next-option { display: flex; align-items: center; gap: 7px; padding: 10px; border-top: 1px solid var(--glass-border); color: var(--text-2); font-size: 12px; }
  .screen { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .stage { position: relative; min-height: 130px; aspect-ratio: 16 / 9; max-height: min(64dvh, 680px); background: #07080b; color: #e8eaf1; display: grid; place-items: center; }
  .stage p { max-width: 48ch; text-align: center; margin: 14px; }
  /* The video is cut out to this exact circle, so it is solid and does not move. */
  .center-toggle { position: absolute; inset: 0; width: 84px; height: 84px; margin: auto; display: grid; place-items: center; padding: 0; border: 1px solid rgb(var(--accent-rgb) / 0.45); border-radius: 42px; background: #12141c; color: #fff; cursor: pointer; }
  .center-toggle:hover { background: #1d2130; }
  .transport { display: grid; flex: none; gap: 8px; padding: 10px 15px 13px; }
  .timeline, .transport-controls, .playback-buttons, .playback-options, .volume { display: flex; align-items: center; gap: 8px; }
  .timeline input { flex: 1; min-width: 0; }
  .time { font-variant-numeric: tabular-nums; min-width: 5ch; text-align: center; font-size: 12px; color: var(--text-2); }
  .transport-controls, .playback-options { flex-wrap: wrap; }
  .playback-buttons { gap: 3px; }
  .playback-options { margin-inline-start: auto; gap: 5px; }
  .playback-options { --select-menu-width: 132px; }
  .transport :global(.select-menu) { gap: 2px; padding: 5px; max-height: min(310px, 48dvh, var(--popover-space, 310px)); }
  .transport :global(.select-menu .menu-item) { min-height: 30px; padding: 5px 8px; }
  .play-toggle { min-width: 46px; height: 36px; border-radius: 999px; padding: 0; justify-content: center; }
  .volume { padding: 0 3px; color: var(--text-2); }
  .volume input { width: clamp(42px, 10vw, 88px); }
  input[type="range"], input[type="checkbox"] { accent-color: rgb(var(--accent-rgb)); }
  .feedback { color: var(--danger-text, var(--text-2)); font-size: 12px; margin: 0; overflow-wrap: anywhere; }
  @media (max-width: 690px) {
    .backdrop { padding: 8px; }
    .layout { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto auto; overflow: auto; }
    .episode-rail { grid-row: 2; contain: none; max-height: 220px; border-right: 0; border-top: 1px solid var(--glass-border); }
    .playback-options { margin-inline-start: 0; }
    .playing-version { display: none; }
  }
  .backdrop.fullscreen { --modal-inset: 0px; --modal-radius: 0px; padding: 0; background: #000; }
  .player.fullscreen { width: 100%; height: 100%; max-height: none; overflow: hidden; border: 0; border-radius: 0; background: #000; box-shadow: none; }
  .fullscreen header { display: none; }
  .fullscreen .layout { height: 100%; grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); overflow: hidden; }
  .fullscreen .screen { position: relative; height: 100%; }
  .fullscreen .stage { width: 100%; height: 100%; min-height: 0; max-height: none; aspect-ratio: auto; background: #000; }
  .fullscreen .transport {
    --hud-inset: clamp(16px, 3dvh, 32px);
    position: absolute;
    inset: auto 0 var(--hud-inset);
    z-index: 1;
    width: min(760px, calc(100% - 32px));
    margin-inline: auto;
    padding: 11px 16px 13px;
    border: 1px solid var(--glass-border);
    border-radius: 18px;
    background: var(--float-bg);
    box-shadow: var(--panel-edge);
    color: var(--text-1);
    transform: translateY(0);
    transition: transform 190ms var(--ease-out);
  }
  .fullscreen .transport.controls-hidden { transform: translateY(calc(100% + var(--hud-inset))); pointer-events: none; }
  :global(body:has(.myle-video-player) .tooltip.placed) { animation: none; }
  @media (prefers-reduced-motion: reduce) {
    .fullscreen .transport { transition: none; }
  }
</style>
