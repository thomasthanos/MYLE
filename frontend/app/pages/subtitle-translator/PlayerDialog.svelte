<script module lang="ts">
  export type PlayerSelection = { track: number; version: "original" | "reviewed" | "carried" | "burned" };
  /** The episode to open on: its place in the folder, the one to go on with, or the first enhanced one still to watch. */
  export type PlayerStart = number | "continue" | "enhanced" | null;
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, untrack } from "svelte";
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
  import VolumeX from "@lucide/svelte/icons/volume-x";
  import X from "@lucide/svelte/icons/x";
  import Badge from "../../../lib/components/Badge.svelte";
  import Select from "../../../lib/components/Select.svelte";
  import { portal } from "../../../lib/portal";
  import { dialogFocus } from "../../../lib/dialog-focus";
  import { nextEpisode, percentOf, playerKey, WATCH_EVENT, watchApi, type Watch, type WatchList } from "./watched";
  import type { EnhancementKind } from "./EnhanceDialog.svelte";
  import { barForKey, barZone, CURSOR, GLANCE, LEAVE, REST } from "./player-bar";
  import { ago, formatClock } from "../../../lib/format";
  import { errorMessage } from "../../../lib/errors";

  type Playlist = { token: string; paths: string[]; index: number; enhanced: boolean[] };
  type Track = { id: number; name: string };
  type Playback = {
    mode: "idle" | "loading" | "playing" | "paused" | "ended" | "error";
    position: number; duration: number; audioId: number; subtitleId: number;
    audio: Track[]; subtitles: Track[]; subtitleFile: string | null; notice: string | null;
  };
  /** The mouse over the video, which is a window of its own in front of the page. */
  type Pointer = "move" | "low" | "click" | "double";
  type Control = { type: "pause" | "play" } | { type: "seek" | "speed" | "volume" | "audio" | "subtitle"; value: number };
  type SavedPlayer = { speed: number; volume: number; autoNext: boolean; preferEnhanced: boolean };

  /** How long the button in the middle stays after the pointer rested, in the window. */
  const hoverDelay = 3000;
  /** How long the engine may still answer with the state from before Play or Pause. */
  const toggleDelay = 900;
  /** How often the list looks for enhancements that finished since. */
  const enhancedEvery = 3000;
  /** How often the place in the episode is kept on this PC, and sent to the account. */
  const saveEvery = 5000;
  const sendEvery = 60_000;
  const time = (ms: number) => formatClock(ms / 1000);
  const speeds = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
  const speedOptions = speeds.map((value) => ({ value: String(value), label: value + "×" }));
  let { selection, enhancement, start = null, file = null, onclose }: {
    selection: PlayerSelection | null; enhancement: EnhancementKind | null; start?: PlayerStart;
    /** Only this video, which need not be open on the page. */
    file?: string | null; onclose: () => void;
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
  let cursorAwake = $state(true);
  let leavingBar = false;
  let cursorTimer = 0;
  let suppressLowUntil = 0;
  let hovering = $state(false);
  let issue = $state("");
  let scrubbing = $state<number | null>(null);
  const saved = readSaved();
  let watches = $state<Watch[]>([]);
  /** Where the user was before this, offered while another episode plays. */
  let goOn = $state<number | null>(null);
  let speed = $state(saved.speed);
  let volume = $state(saved.volume);
  let lastVolume = $state(saved.volume > 0 ? saved.volume : 75);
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
  let seekFeedbackTimer = 0;
  let seekPulse = $state<{ direction: -1 | 1; id: number } | null>(null);
  let seekPulseId = 0;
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
  const centerVisible = $derived(playable && (mode === "paused" || (mode === "playing" && !fullscreen && hovering)));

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
    catch (error) { if (live) issue = errorMessage(error); }
  }

  /** The name without its group and quality marks: "[Group] Show - 01 (BD 720p) [A1B2].mkv" is "Show - 01". */
  function title(path: string) {
    const name = filename(path).replace(/\.[^.]+$/, "");
    return name.replace(/\[[^\]]*\]|\([^)]*\)/g, " ").replace(/\s+/g, " ").trim() || name;
  }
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
      if (live && generation === episodeGeneration) issue = errorMessage(error);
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
      if (live) issue = errorMessage(error);
    } finally { polling = false; }
  }

  async function control(control: Control) {
    if (!playlist) return;
    try { await invoke("subtitle_translator_player_control", { token: playlist.token, control }); }
    catch (error) { if (live) issue = errorMessage(error); }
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
    if (what === "move" || what === "low") return moved(what === "low");
    sheet.focus({ preventScroll: true });
    // The first click of a double click has paused or resumed already: that is undone.
    toggle();
    if (what === "double") void changeFullscreen(!fullscreen);
    else moved(false);
  }

  /** The pointer moved on the video: low is where the bar is in fullscreen. */
  function moved(low: boolean) {
    if (!fullscreen) return hover();
    if (!controlsVisible && low && (movingControls || Date.now() < suppressLowUntil)) return;
    cursorAwake = true;
    window.clearTimeout(cursorTimer);
    cursorTimer = window.setTimeout(() => cursorAwake = false, CURSOR);
    if (low) showBar(REST);
    else if (controlsVisible && !leavingBar) {
      leavingBar = true;
      hideBar(LEAVE);
    }
  }

  /** In the window: the button in the middle shows until the pointer rests for a while. */
  function hover() {
    hovering = true;
    window.clearTimeout(hoverTimer);
    hoverTimer = window.setTimeout(() => hovering = false, hoverDelay);
  }

  /** The page gets the pointer only where it draws over the video, and while there is none. */
  function pagePointer(event: PointerEvent) {
    if (!fullscreen) return;
    const target = event.target instanceof Element ? event.target : null;
    moved(!!target?.closest(".transport, [role=listbox]") || event.clientY >= zone());
  }

  function setVolume(next: number) {
    const clamped = Math.min(100, Math.max(0, Math.round(next)));
    if (clamped > 0) lastVolume = clamped;
    volume = clamped;
    keepChoices();
    void control({ type: "volume", value: volume });
  }

  function toggleMute() {
    setVolume(volume > 0 ? 0 : lastVolume);
  }

  /** From where on the pointer is after the bar, in CSS pixels. */
  function zone(ratio = 1) {
    const inset = parseFloat(getComputedStyle(transport).bottom) || 0;
    return barZone(stage.clientHeight, transport.offsetHeight, inset, ratio);
  }

  function seek(value: number, direction?: -1 | 1) {
    if (!playback?.duration) return;
    const next = Math.max(0, Math.min(playback.duration, value));
    playback = { ...playback, position: next };
    void control({ type: "seek", value: next });
    if (direction) {
      seekPulse = { direction, id: ++seekPulseId };
      window.clearTimeout(seekFeedbackTimer);
      seekFeedbackTimer = window.setTimeout(() => seekPulse = null, 520);
    }
  }

  async function importSubtitles() {
    if (!playlist) return;
    issue = "";
    try { await invoke("subtitle_translator_player_import_subtitles", { token: playlist.token }); }
    catch (error) { if (live) issue = errorMessage(error); }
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
      if (live) issue = errorMessage(error);
    } finally {
      if (live) switchingFullscreen = false;
    }
  }

  function showBar(time: number) {
    if (!fullscreen) return;
    controlsVisible = true;
    leavingBar = false;
    hideBar(time);
  }

  function hideBar(time: number) {
    window.clearTimeout(hideControlsTimer);
    hideControlsTimer = window.setTimeout(() => {
      if (!live || !fullscreen) return;
      // In use, or the only thing there is to press.
      if (scrubbing !== null || mode === "ended" || mode === "error" || transport.matches(":hover") || transport.querySelector('[aria-expanded="true"]')) return showBar(REST);
      if (transport.contains(document.activeElement)) sheet.focus({ preventScroll: true });
      suppressLowUntil = Date.now() + 260;
      controlsVisible = leavingBar = false;
    }, time);
  }

  $effect(() => {
    if (fullscreen) untrack(() => showBar(GLANCE));
    else {
      window.clearTimeout(hideControlsTimer);
      controlsVisible = true;
    }
  });

  // What went wrong is said in the bar.
  $effect(() => {
    if (mode === "ended" || mode === "error" || issue || playback?.notice) untrack(() => showBar(REST));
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
      const overlays = [centerVisible ? center : null, transport, menu, tooltip].flatMap((element) => {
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
        hideCursor: fullscreen && !controlsVisible && !cursorAwake && mode === "playing",
        barFrom: fullscreen ? zone(ratio) : null,
      };
      if (movingControls) scheduleLayout();
      const key = JSON.stringify(bounds);
      if (lastLayout === key) return;
      lastLayout = key;
      void invoke("subtitle_translator_player_layout", { token: playlist.token, bounds })
        .catch((error) => { if (live) issue = errorMessage(error); });
    });
  }

  function controlsTransition(event: TransitionEvent) {
    if (event.target !== transport || event.propertyName !== "transform") return;
    movingControls = event.type === "transitionrun";
    if (!controlsVisible && !movingControls) suppressLowUntil = Date.now() + 120;
    scheduleLayout();
  }

  $effect(() => {
    void playlist; void mode; void fullscreen; void controlsVisible; void cursorAwake; void centerVisible; void center;
    scheduleLayout();
  });

  $effect(() => {
    episodeList?.children.item(current)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  function keydown(event: KeyboardEvent) {
    const show = barForKey(event.key, controlsVisible && transport.contains(document.activeElement));
    if (show) showBar(show);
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
    const target = event.target instanceof HTMLElement ? event.target : null;
    // A slider and an open menu use the arrows themselves; a button that was just clicked does not.
    if (target?.closest("input, [role=listbox], [aria-expanded=true]")) return;
    if (event.key === " " && playable && !target?.closest("button")) { event.preventDefault(); toggle(); }
    if ((event.key === "ArrowRight" || event.key === "ArrowLeft") && playable) {
      event.preventDefault();
      const direction = event.key === "ArrowRight" ? 1 : -1;
      seek((playback?.position ?? 0) + direction * 10000, direction);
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
        const opened = await invoke<Playlist>("subtitle_translator_player_open", { selection, enhancement, file });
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
        if (live) { issue = errorMessage(error); busy = false; }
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
      window.clearTimeout(cursorTimer);
      window.clearTimeout(seekFeedbackTimer);
      void pointers.then((stop) => stop()).catch(() => {});
      window.removeEventListener("resize", scheduleLayout);
      window.removeEventListener("pagehide", leave);
      void changes.then((stop) => stop()).catch(() => {});
      if (playlist) void invoke("subtitle_translator_player_close", { token: playlist.token }).catch(() => {});
    };
  });
</script>

<svelte:window onkeydown={keydown} onpointermove={pagePointer} onpointerdown={pagePointer} />
<div class="backdrop" class:fullscreen role="presentation" {@attach portal}>
  <div class="player myle-video-player glass glass--3" class:fullscreen bind:this={sheet} onscroll={scheduleLayout}
    role="dialog" aria-modal="true" aria-label="MYLE Player" tabindex="-1" {@attach dialogFocus}>
    <header>
      <span class="tile" aria-hidden="true"><Film size={17} /></span>
      <div class="heading">
        <h2 id="player-title">MYLE Player</h2>
        {#if selectedPath}<p class="muted" title={selectedPath}>{filename(selectedPath)}</p>{/if}
      </div>
      {#if playback && playingEnhanced}<Badge icon={Sparkles}>Enhanced</Badge>{:else if playback && enhanced[current]}<Badge>Original</Badge>{/if}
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
            <button class="btn primary go-on" type="button" disabled={busy} title={filename(playlist.paths[index])} onclick={() => load(index)}>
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
                : watch?.watched ? "Watched" + (watch.marked > 1 ? " · " + ago(watch.marked) : "") : "Not started"}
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
              <input type="checkbox" class="check" checked={autoNext} onchange={(event) => { autoNext = event.currentTarget.checked; keepPreferences(); }} />
              Go on with the next episode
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
            <button class="center-toggle" class:is-play={mode !== "playing"} type="button" tabindex="-1" aria-hidden="true" bind:this={center}
              onclick={() => { toggle(); moved(false); }} onpointermove={() => { if (!fullscreen) hover(); }}>
              {#if mode === "playing"}<Pause size={34} />{:else}<Play size={34} />{/if}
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
              style:--progress={(playback?.duration ? percentOf(scrubbing ?? playback?.position ?? 0, playback.duration) : 0) + "%"}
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
              <button class="icon-btn" type="button" aria-label="Back 10 seconds" data-tip="Back 10 seconds" disabled={!playable} onclick={() => seek((playback?.position ?? 0) - 10000, -1)}>
                <span class="seek-icon" aria-hidden="true">
                  {#key seekPulse?.id ?? 0}<span class="seek-glyph" class:seek-back={seekPulse?.direction === -1}><RotateCcw size={20} /></span>{/key}
                  {#if seekPulse?.direction === -1}<span class="seek-seconds">10</span>{/if}
                </span>
              </button>
              <button class="btn primary play-toggle" type="button" aria-label={mode === "playing" ? "Pause" : "Play"}
                data-tip={mode === "playing" ? "Pause" : "Play"} disabled={!playable} onclick={toggle}>
                {#if mode === "playing"}<Pause size={21} />{:else}<Play size={21} />{/if}
              </button>
              <button class="icon-btn" type="button" aria-label="Forward 10 seconds" data-tip="Forward 10 seconds" disabled={!playable} onclick={() => seek((playback?.position ?? 0) + 10000, 1)}>
                <span class="seek-icon" aria-hidden="true">
                  {#key seekPulse?.id ?? 0}<span class="seek-glyph" class:seek-forward={seekPulse?.direction === 1}><RotateCw size={20} /></span>{/key}
                  {#if seekPulse?.direction === 1}<span class="seek-seconds">10</span>{/if}
                </span>
              </button>
              {#if playlist && playlist.paths.length > 1}
                <button class="icon-btn" type="button" aria-label="Next episode" data-tip="Next episode" disabled={busy || current + 1 >= playlist.paths.length} onclick={() => load(current + 1)}><SkipForward size={18} /></button>
              {/if}
            </div>
            {#if fullscreen && selectedPath}
              <div class="dock-meta">
                <span class="dock-title" title={selectedPath}>{title(selectedPath)}</span>
                {#if playlist && playlist.paths.length > 1}
                  <span class="dock-ep">Ep {current + 1}/{playlist.paths.length}</span>
                {/if}
              </div>
            {/if}
            <div class="playback-options">
              {#if enhanced[current] || playingEnhanced}
                <button class="btn small" type="button" aria-pressed={playingEnhanced} aria-label="Enhanced version"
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
              <div class="volume">
                  <button class="icon-btn volume-btn" type="button" aria-label={volume === 0 ? "Unmute" : "Mute"}
                  data-tip={volume === 0 ? "Unmute" : "Mute"} onclick={toggleMute}>
                  {#if volume === 0}<VolumeX size={17} />{:else}<Volume2 size={17} />{/if}
                </button>
                <input type="range" min="0" max="100" step="1" value={volume}
                  style:--progress={volume + "%"} aria-label="Volume"
                  oninput={(event) => setVolume(Number(event.currentTarget.value))} />
              </div>
              <button class="icon-btn" type="button" aria-label={fullscreen ? "Exit fullscreen" : "Fullscreen"}
                data-tip={fullscreen ? "Exit fullscreen (Esc)" : "Fullscreen [F]"}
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
  .backdrop { position: fixed; inset: 0; z-index: 125; display: grid; place-items: center; padding: 18px; background: rgb(0 0 0 / 0.78); }
  .player { display: flex; flex-direction: column; width: min(1320px, 100%); max-height: calc(100dvh - 36px); overflow: hidden; border-radius: var(--radius-lg); outline: none; }
  header { display: flex; flex: none; align-items: center; gap: 12px; padding: 11px 14px 11px 16px; border-bottom: 1px solid var(--line); }
  .tile { display: grid; flex: none; place-items: center; width: 32px; height: 32px; border-radius: var(--radius-sm); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }
  .heading { flex: 1; min-width: 0; }
  .heading h2 { font-size: var(--fs-lg); font-weight: 700; }
  .heading p { overflow: hidden; color: var(--text-3); white-space: nowrap; text-overflow: ellipsis; font-size: var(--fs-sm); }
  .layout { display: grid; grid-template-columns: clamp(185px, 22%, 236px) minmax(0, 1fr); grid-template-rows: minmax(0, auto); min-height: 0; }
  .layout.solo { grid-template-columns: minmax(0, 1fr); }
  .episode-rail { display: flex; flex-direction: column; min-width: 0; min-height: 0; contain: size; border-right: 1px solid var(--line); }
  .rail-heading { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; padding: 14px 14px 10px 16px; }
  .rail-heading h3 { font-size: var(--fs-md); font-weight: 700; }
  .rail-heading span { color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }
  .episode-list { flex: 1; min-height: 0; overflow-y: auto; overscroll-behavior: contain; scrollbar-gutter: stable; list-style: none; margin: 0; padding: 0 8px 10px; }
  .episode-list::-webkit-scrollbar, .transport :global(.select-menu::-webkit-scrollbar) { width: 9px; }
  .episode-list::-webkit-scrollbar-thumb, .transport :global(.select-menu::-webkit-scrollbar-thumb) { border-width: 2px; background-color: var(--scroll-thumb-hover); }
  .episode-list li { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; margin-bottom: 2px; border-radius: var(--radius-sm); }
  .episode-list li:hover { background: var(--hover); }
  .episode-list li.current { background: var(--well); box-shadow: var(--sunk); }
  .episode { display: grid; gap: 6px; min-width: 0; padding: 9px 4px 9px 9px; border-radius: var(--radius-sm); color: var(--text-1); text-align: left; font-size: var(--fs-sm); }
  .episode:focus-visible, .mark:focus-visible { outline-offset: -2px; }
  .episode-heading { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .episode-heading :global(svg) { flex: none; color: var(--text-3); }
  .episode-title { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .episode-title.seen { color: var(--text-2); }
  .mark { display: grid; place-items: center; width: 24px; height: 24px; margin-right: 7px; border-radius: 50%; color: var(--text-3); opacity: 0.45; }
  .mark:hover { background: var(--hover); color: var(--text-1); opacity: 1; }
  .mark[aria-pressed="true"] { background: color-mix(in srgb, var(--ok) 16%, transparent); color: var(--ok); opacity: 1; }
  .btn.go-on { min-width: 0; margin: 0 10px 10px; }
  .go-on span { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .watch-status { color: var(--text-3); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }
  .watch-track { display: block; height: 3px; border-radius: 999px; overflow: hidden; background: rgb(255 255 255 / 0.12); }
  .watch-fill { display: block; height: 100%; border-radius: inherit; background: var(--accent); }
  .next-option { display: flex; align-items: center; gap: 10px; padding: 12px 16px; border-top: 1px solid var(--line); font-size: var(--fs-sm); cursor: pointer; }
  .screen { position: relative; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .stage { position: relative; min-height: 130px; aspect-ratio: 16 / 9; max-height: min(68dvh, 760px); background: #000; color: #e8e8ea; display: grid; place-items: center; }
  .stage p { max-width: 48ch; margin: 14px; padding: 9px 14px; border-radius: var(--radius-sm); background: rgb(24 24 26 / 0.9); text-align: center; }
  /* The native video is cut out around this button so it stays above the picture. */
  .center-toggle { position: absolute; inset: 0; width: 76px; height: 76px; margin: auto; display: grid; place-items: center; padding: 0; border: 1px solid rgb(255 255 255 / 0.18); border-radius: 50%; background: linear-gradient(180deg, rgb(32 32 38 / 0.86), rgb(16 16 20 / 0.92)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.16), 0 14px 38px rgb(0 0 0 / 0.55); color: #fff; transition: transform 180ms cubic-bezier(0.22, 1, 0.36, 1), background 160ms ease, border-color 160ms ease; }
  .center-toggle.is-play :global(svg) { transform: translateX(2px); }
  .center-toggle:hover { transform: scale(1.06); border-color: rgb(255 255 255 / 0.3); background: linear-gradient(180deg, rgb(44 44 52 / 0.92), rgb(24 24 30 / 0.96)); }
  .center-toggle:active { transform: scale(0.95); }
  .transport { position: absolute; inset: auto 0 22px; z-index: 1; display: grid; width: min(900px, calc(100% - 48px)); margin-inline: auto; gap: 11px; padding: 14px 20px 15px; border: 1px solid rgb(255 255 255 / 0.11); border-radius: 22px; background: linear-gradient(180deg, rgb(28 28 33 / 0.93), rgb(16 16 20 / 0.96)); box-shadow: inset 0 1px 0 rgb(255 255 255 / 0.1), 0 20px 48px rgb(0 0 0 / 0.62); color: #f3f3f4; }
  .timeline, .transport-controls, .playback-buttons, .playback-options, .volume { display: flex; align-items: center; gap: 8px; }
  .timeline { gap: 12px; }
  .timeline input { flex: 1; min-width: 0; }
  .time { min-width: 4.5ch; color: rgb(255 255 255 / 0.72); font-size: var(--fs-sm); font-weight: 500; font-variant-numeric: tabular-nums; text-align: center; letter-spacing: 0.01em; }
  .transport-controls, .playback-options { flex-wrap: wrap; }
  .transport-controls { justify-content: space-between; gap: 12px; }
  .dock-meta { display: flex; align-items: baseline; justify-content: center; gap: 8px; flex: 1; min-width: 0; padding-inline: 8px; }
  .dock-title { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; font-size: var(--fs-sm); font-weight: 600; color: rgb(255 255 255 / 0.86); }
  .dock-ep { flex: none; font-size: var(--fs-xs); font-weight: 500; color: rgb(255 255 255 / 0.5); font-variant-numeric: tabular-nums; }
  .playback-buttons { gap: 6px; }
  .playback-buttons .icon-btn { width: 38px; height: 38px; border: 1px solid transparent; border-radius: 50%; background: transparent; color: rgb(255 255 255 / 0.84); }
  .playback-buttons .icon-btn:hover:not(:disabled) { border-color: rgb(255 255 255 / 0.08); background: rgb(255 255 255 / 0.1); color: #fff; }
  .playback-buttons .icon-btn:disabled { opacity: 0.3; }
  .transport .icon-btn:not(:disabled), .transport .play-toggle:not(:disabled) { transition: background 150ms ease, color 150ms ease, border-color 150ms ease, transform 150ms ease, opacity 150ms ease; }
  .transport .icon-btn:active:not(:disabled), .transport .play-toggle:active:not(:disabled) { transform: scale(0.94); }
  .seek-icon { position: relative; display: grid; place-items: center; }
  .seek-glyph { display: grid; place-items: center; }
  .seek-glyph.seek-back { animation: seek-back 420ms ease-out; }
  .seek-glyph.seek-forward { animation: seek-forward 420ms ease-out; }
  .seek-seconds { position: absolute; top: 50%; left: 50%; color: currentColor; font-size: var(--fs-xs); font-weight: 700; line-height: 1; transform: translate(-50%, -50%); }
  @keyframes seek-back { 35% { opacity: 0.65; transform: rotate(-35deg) scale(1.12); } 100% { opacity: 1; transform: rotate(0) scale(1); } }
  @keyframes seek-forward { 35% { opacity: 0.65; transform: rotate(35deg) scale(1.12); } 100% { opacity: 1; transform: rotate(0) scale(1); } }
  .playback-options { margin-inline-start: auto; padding-inline-start: 12px; border-inline-start: 1px solid rgb(255 255 255 / 0.08); gap: 4px; }
  .playback-options { --select-menu-width: 132px; }
  .playback-options :global(.icon-btn), .playback-options :global(.select-trigger) { width: 36px; height: 36px; border-radius: 50%; color: rgb(255 255 255 / 0.8); }
  .playback-options :global(.icon-btn:hover:not(:disabled)), .playback-options :global(.select-trigger:hover:not(:disabled)) { background: rgb(255 255 255 / 0.1); color: #fff; }
  .transport :global(.select-menu) { gap: 2px; padding: 5px; max-height: min(310px, 48dvh, var(--popover-space, 310px)); }
  .transport :global(.select-menu .menu-item) { min-height: 30px; padding: 5px 8px; }
  .play-toggle { min-width: 46px; width: 46px; height: 46px; border-radius: 50%; padding: 0; box-shadow: 0 4px 16px rgb(0 0 0 / 0.35); }
  .play-toggle:hover:not(:disabled) { transform: scale(1.05); }
  .volume { gap: 6px; padding: 0 6px 0 2px; color: rgb(255 255 255 / 0.78); }
  .volume-btn { width: 34px; height: 34px; border-radius: 50%; color: rgb(255 255 255 / 0.8); }
  .volume-btn:hover { background: rgb(255 255 255 / 0.1); color: #fff; }
  .volume input { width: clamp(60px, 8vw, 96px); }
  .timeline input[type="range"], .volume input[type="range"] { height: 5px; padding: 0; border: 0; border-radius: 999px; outline: none; background: linear-gradient(to right, rgb(var(--accent-rgb)) 0 var(--progress, 0%), rgb(255 255 255 / 0.18) var(--progress, 0%) 100%); cursor: pointer; appearance: none; }
  .timeline input[type="range"]::-webkit-slider-runnable-track, .volume input[type="range"]::-webkit-slider-runnable-track { height: 5px; border-radius: 999px; background: transparent; }
  .timeline input[type="range"]::-webkit-slider-thumb, .volume input[type="range"]::-webkit-slider-thumb { width: 14px; height: 14px; margin-top: -4.5px; border: 2px solid #fff; border-radius: 50%; background: rgb(var(--accent-rgb)); box-shadow: 0 0 10px rgb(var(--accent-rgb) / 0.45), 0 1px 4px rgb(0 0 0 / 0.55); appearance: none; transition: transform 140ms ease; }
  .timeline input[type="range"]:hover:not(:disabled)::-webkit-slider-thumb, .timeline input[type="range"]:active:not(:disabled)::-webkit-slider-thumb { transform: scale(1.18); }
  .volume input[type="range"]::-webkit-slider-thumb { width: 12px; height: 12px; margin-top: -3.5px; }
  .timeline input[type="range"]::-moz-range-track, .volume input[type="range"]::-moz-range-track { height: 100%; border-radius: 999px; background: transparent; }
  .timeline input[type="range"]::-moz-range-thumb, .volume input[type="range"]::-moz-range-thumb { width: 11px; height: 11px; border: 2px solid #fff; border-radius: 50%; background: rgb(var(--accent-rgb)); box-shadow: 0 0 10px rgb(var(--accent-rgb) / 0.45), 0 1px 4px rgb(0 0 0 / 0.55); }
  .timeline input[type="range"]:focus-visible, .volume input[type="range"]:focus-visible { outline: 2px solid rgb(var(--accent-soft-rgb)); outline-offset: 5px; }
  .timeline input[type="range"]:disabled { cursor: default; opacity: 0.45; }
  input[type="checkbox"] { accent-color: rgb(var(--accent-rgb)); }
  .feedback { color: var(--danger); font-size: var(--fs-sm); overflow-wrap: anywhere; }
  @media (max-width: 690px) {
    .backdrop { padding: 8px; }
    .player { max-height: calc(100dvh - 16px); border-radius: var(--radius-md); }
    .layout { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto auto; overflow: auto; }
    .episode-rail { grid-row: 2; contain: none; max-height: 220px; border-right: 0; border-top: 1px solid var(--glass-border); }
    .transport { bottom: 10px; width: calc(100% - 20px); padding: 12px 13px 13px; border-radius: var(--radius-md); }
    .playback-buttons .icon-btn { width: 36px; height: 36px; }
    .play-toggle { min-width: 42px; width: 42px; height: 42px; }
    .center-toggle { width: 68px; height: 68px; }
    .transport-controls { justify-content: center; }
    .dock-meta { display: none; }
    .playback-options { margin-inline-start: 0; padding-inline-start: 0; border-inline-start: 0; justify-content: center; }
  }
  .backdrop.fullscreen { --modal-inset: 0px; --modal-radius: 0px; padding: 0; background: #000; }
  .player.fullscreen { width: 100%; height: 100%; max-height: none; overflow: hidden; border: 0; border-radius: 0; background: #000; box-shadow: none; }
  .fullscreen header { display: none; }
  .fullscreen .layout { height: 100%; grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); overflow: hidden; }
  .fullscreen .screen { position: relative; height: 100%; }
  .fullscreen .stage { width: 100%; height: 100%; min-height: 0; max-height: none; aspect-ratio: auto; background: #000; }
  .fullscreen .transport {
    --hud-inset: clamp(16px, 2.8dvh, 30px);
    bottom: var(--hud-inset);
    transform: translateY(0);
    transition: transform 150ms cubic-bezier(0.22, 1, 0.36, 1);
  }
  .fullscreen .transport.controls-hidden { transform: translateY(calc(100% + var(--hud-inset) + 4px)); pointer-events: none; }
  :global(body:has(.myle-video-player) .tooltip.placed) { animation: none; }
  @media (prefers-reduced-motion: reduce) {
    .fullscreen .transport, .transport .icon-btn, .transport .play-toggle, .center-toggle { transition: none; }
    .seek-glyph.seek-back, .seek-glyph.seek-forward { animation: none; }
  }
</style>
