<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Film from "@lucide/svelte/icons/film";
  import Folder from "@lucide/svelte/icons/folder";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Languages from "@lucide/svelte/icons/languages";
  import Play from "@lucide/svelte/icons/play";
  import ScanText from "@lucide/svelte/icons/scan-text";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import Badge from "../../../lib/components/Badge.svelte";
  import Banner from "../../../lib/components/Banner.svelte";
  import EmptyState from "../../../lib/components/EmptyState.svelte";
  import NumberField from "../../../lib/components/NumberField.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import SettingsDialog from "../github-releases/SettingsDialog.svelte";
  import type { AiView } from "../github-releases/api";
  import BurnedDialog, { type BurnedOptions } from "./BurnedDialog.svelte";
  import EnhanceDialog, { type EnhancementFiles, type EnhancementKind, type EnhancementOptions } from "./EnhanceDialog.svelte";
  import PlayerDialog, { type PlayerSelection, type PlayerStart } from "./PlayerDialog.svelte";
  import { dropFinished, enhanceQueue, unfinished } from "./episode-queue";
  import { spokenQuestion, type SpokenVideo } from "./spoken";
  import { bringEarlierProgress, nextEpisode, WATCH_EVENT, watchApi, type Watch } from "./watched";
  import { formatClock } from "../../../lib/format";
  import { errorMessage } from "../../../lib/errors";

  type Track = {
    index: number; title: string; language: string; codec: string;
    format: "ass" | "srt" | null; forced: boolean;
  };
  type Version = "original" | "reviewed" | "burned";
  type Output = { track: number; sourceLanguage: "english" | "russian"; original: string; reviewed: string | null; burned: string | null; cues: number };
  type PassUsage = { recheck: boolean; cached: number; requests: number; costUsd: number };
  type Episode = {
    name: string; shortName: string | null; stage: "pending" | "running" | "done" | "skipped" | "failed";
    detail: string | null; renameError: string | null; enhancementStatus: string | null;
    /** A finished enhancement of it is on the disk. */
    enhanced: boolean;
  };
  type View = {
    video: { path: string; tracks: Track[]; selected: number | null } | null;
    /** Chosen, and of no use to the translator before the subtitles in its picture are read. */
    picture: string | null;
    output: Output | null;
    progress: { label: string; done: number; total: number | null; cancelling: boolean; waitingUntil: number | null; api: PassUsage | null } | null;
    error: string | null; notice: string | null; budgetCents: number; spentUsd: number; hasKey: boolean;
    offPeakOnly: boolean; russianFallback: boolean; lastTranslation: PassUsage | null; lastRecheck: PassUsage | null;
    folder?: { path: string; selected: number | null; episodes: Episode[] } | null;
    outputFolder: string | null;
    enhancements: EnhancementFiles;
    /** Episodes left of an enhancement that ended because MYLE closed. */
    interrupted: number | null;
  };
  type Cue = { id: number; time: string; source: string; greek: string; flag: string | null };

  let view = $state<View>();
  let track = $state<number | null>(null);
  let budget = $state(0.05);
  let useGpu = $state(true);
  let offPeakOnly = $state(false);
  let russianFallback = $state(true);
  let version = $state<"original" | "reviewed">("original");
  let pending = $state(false);
  let importing = $state<"file" | "folder" | null>(null);
  let checkingAudio = $state(false);
  let error = $state("");
  let offerReview = $state(false);
  let reviewOnCompletion = false;
  let reviewing = $state(false);
  let reviewPanel: HTMLElement | undefined = $state();
  let onlyFlagged = $state(false);
  let cues = $state<Cue[]>([]);
  let chosen = $state(new Set<number>());
  let renamePreview = $state(false);
  let aiSettingsOpen = $state(false);
  let enhanceOpen = $state(false);
  let burnedOpen = $state(false);
  let playerOpen = $state(false);
  let playerSelection = $state<PlayerSelection | null>(null);
  let playerEnhancement = $state<EnhancementKind | null>(null);
  let playerStart = $state<PlayerStart>(null);
  let playerFile = $state<string | null>(null);
  let enhancementSelection = $state<number[] | null>(null);
  let included = $state(new Set<number>());
  let watches = $state<Watch[]>([]);
  let watchReads = 0;

  const active = $derived(view?.progress);
  const locked = $derived(!view || pending || !!active);
  const source = $derived(view?.video);
  const folder = $derived(view?.folder);
  const enhancedCount = $derived(folder?.episodes.filter((episode) => episode.enhanced).length ?? 0);
  /** The checked episodes an enhancement would take, and those it leaves out as enhanced already. */
  const toEnhance = $derived(enhanceQueue(folder?.episodes ?? [], included));
  const enhanceLabel = $derived(toEnhance.length < included.size ? `Enhance remaining (${toEnhance.length})`
    : toEnhance.length && toEnhance.every((index) => folder?.episodes[index]?.enhanced) ? "Enhance again" : "Enhance checked");
  const enhancementQueue = $derived(enhancementSelection && !view?.progress
    ? enhanceQueue(folder?.episodes ?? [], enhancementSelection) : enhancementSelection);
  const doneCount = $derived(folder?.episodes.filter((episode) => episode.stage === "done").length ?? 0);
  const remainingIncluded = $derived(folder?.episodes.filter((episode, index) => included.has(index) && episode.stage !== "done").length ?? 0);
  const renameCount = $derived(folder?.episodes.filter((episode) => episode.shortName).length ?? 0);
  const runningEpisode = $derived(folder?.episodes.findIndex((episode) => episode.stage === "running") ?? -1);
  const sourcePath = $derived(folder?.path ?? source?.path ?? view?.picture);
  const supported = $derived(source?.tracks.some((item) => item.format) ?? false);
  const result = $derived(view?.output && view.output.track === track ? view.output : null);
  const path = $derived(version === "reviewed" ? result?.reviewed : result?.original);
  /** One text, so that looking again at the same episodes does not read their progress again. */
  const watchPaths = $derived((folder ? folder.episodes.map((episode) => folder.path.replace(/[\\/]+$/, "") + "\\" + episode.name) : sourcePath ? [sourcePath] : []).join("\n"));
  const watchedCount = $derived(watches.filter((watch) => watch.watched).length);
  const next = $derived(nextEpisode(watches));
  /** Subtitles can only be in its picture: one video, without a track to translate. */
  const onlyPicture = $derived(!!view && !folder && (!!view.picture || (!!source && !supported)));
  const selectedEpisode = $derived(folder?.selected == null ? null : folder.episodes[folder.selected]);
  const canRetry = $derived(folder?.episodes.some((episode) => episode.stage === "failed" || episode.stage === "skipped"));
  const cents = $derived(Math.round(budget * 100));
  const validBudget = $derived(cents >= 0 && cents <= 10_000);
  const visibleCues = $derived(onlyFlagged ? cues.filter((cue) => cue.flag) : cues);
  const flaggedCount = $derived(cues.filter((cue) => cue.flag).length);
  const progressValue = $derived(active?.total ? Math.min(1, active.done / active.total) : null);
  const problem = $derived(message(error || view?.error || ""));
  const usageRows = $derived([
    active?.api?.recheck === false ? active.api : view?.lastTranslation,
    active?.api?.recheck === true ? active.api : view?.lastRecheck,
  ].filter((usage): usage is PassUsage => !!usage));
  const usd = new Intl.NumberFormat("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 6 });
  const localTime = new Intl.DateTimeFormat("en-GB", { dateStyle: "short", timeStyle: "short" });
  const statusHeading = $derived.by(() => {
    if (active?.cancelling) return "Stopping…";
    if (active?.waitingUntil) return "Waiting for off-peak pricing";
    if (active) return active.label;
    if (checkingAudio) return "Checking the audio language…";
    if (importing) return importing === "folder" ? "Choosing a folder…" : "Choosing a video…";
    if (problem) return "It needs you";
    if (!view) return "Loading translator…";
    if (view.notice?.startsWith("Preview ready, ")) return "Preview ready";
    if (view.notice === "Enhanced video ready." || view.notice === "Enhancement preview ready.") return view.notice.replace(/\.$/, "");
    if (folder && doneCount === folder.episodes.length) return "All episodes translated";
    if (folder) return canRetry ? "Ready to try again" : "Ready to translate";
    if (result?.burned) return "Video export ready";
    if (result) return "Subtitles ready";
    if (onlyPicture) return "No subtitle track in this file";
    if (source && !supported) return "No compatible subtitle track";
    return source ? "Ready to translate" : "";
  });
  const statusNote = $derived.by(() => {
    if (active?.waitingUntil) {
      return `Next request from ${localTime.format(active.waitingUntil * 1000)}. Keep MYLE open to resume.`;
    }
    if (active) return "";
    if (view?.notice && view.notice !== `${statusHeading}.`) return view.notice;
    if (onlyPicture) return "If you see English subtitles in the picture, MYLE can read them.";
    if (source && !supported) return "Choose a video with embedded ASS or SRT subtitles.";
    if (source && track === null) return "Select an English or Russian subtitle track.";
    return "";
  });

  function message(text: string) {
    if (text.startsWith("Add a DeepSeek key")) return "Add a DeepSeek key under API keys to translate new lines.";
    if (text.startsWith("DeepSeek could not complete the subtitle at ")) return `${text} Retry to continue with the lines that are still missing.`;
    return text;
  }

  function apply(next: View) {
    if (next.folder?.path !== view?.folder?.path || next.folder?.episodes.length !== view?.folder?.episodes.length) {
      renamePreview = false;
      included = unfinished(next.folder?.episodes ?? []);
    } else {
      included = dropFinished(included, view?.folder?.episodes ?? [], next.folder?.episodes ?? []);
    }
    if (!view || next.video?.path !== view.video?.path) {
      track = next.output?.track ?? next.video?.selected ?? null;
      reviewing = false;
      version = "original";
    }
    if (next.output?.reviewed && next.output.reviewed !== view?.output?.reviewed) version = "reviewed";
    if (!next.output?.reviewed) version = "original";
    view = next;
  }

  async function readWatched(paths: string) {
    const read = ++watchReads;
    try {
      const list = paths ? (await watchApi.list(paths.split("\n"))).episodes : [];
      if (read === watchReads) watches = list;
    } catch { if (read === watchReads) watches = []; }
  }

  // Once they are read there is a track, and nothing more to do in there.
  $effect(() => { if (!onlyPicture) burnedOpen = false; });

  $effect(() => void readWatched(watchPaths));

  async function finishJob(next: View) {
    const showReview = reviewOnCompletion;
    reviewOnCompletion = false;
    if (next.error || next.output?.track !== track) return;
    if (showReview || reviewing) await loadCues(showReview);
  }

  /** Asks for the page's state again, after the first answer did not come. */
  let askAgain = $state<(() => void) | null>(null);

  onMount(() => {
    let alive = true;
    let polling = false;
    askAgain = () => { error = ""; void refresh(true); };
    async function refresh(initial = false) {
      if (polling || (!initial && (pending || !view?.progress))) return;
      polling = true;
      try {
        const next = await invoke<View>("subtitle_translator_status");
        if (!alive || (!initial && pending)) return;
        if (initial) {
          budget = next.budgetCents / 100;
          offPeakOnly = next.offPeakOnly;
          russianFallback = next.russianFallback;
        }
        const finished = view?.progress && !next.progress;
        apply(next);
        if (finished) await finishJob(next);
      } catch (failure) {
        if (alive) error = errorMessage(failure);
      } finally {
        polling = false;
      }
    }
    void refresh(true);
    const timer = setInterval(() => void refresh(), 450);
    const changes = listen(WATCH_EVENT, () => { if (alive) void readWatched(watchPaths); });
    const otherPcs = () => void watchApi.refresh().catch(() => {});
    void bringEarlierProgress().then(otherPcs);
    window.addEventListener("focus", otherPcs);
    return () => {
      alive = false;
      clearInterval(timer);
      window.removeEventListener("focus", otherPcs);
      void changes.then((stop) => stop()).catch(() => {});
    };
  });

  async function action(run: () => Promise<void>) {
    pending = true;
    error = "";
    try { await run(); }
    catch (failure) { error = errorMessage(failure); }
    finally { pending = false; }
  }

  function command(name: string, args?: Record<string, unknown>) {
    return action(async () => {
      if (name === "import_folder") importing = "folder";
      try {
        const next = await invoke<View>(`subtitle_translator_${name}`, args);
        apply(next);
        if ((name === "translate" || name === "recheck") && !next.progress) await finishJob(next);
      } catch (failure) {
        if (name === "translate") reviewOnCompletion = false;
        throw failure;
      } finally {
        importing = null;
      }
    });
  }

  /**
   * Starts `run` for Japanese videos, and for English ones if the user agrees.
   * The backend checks each video again, and skips those in other languages.
   */
  async function ifSpokenFits(selected: number[] | null, run: (agreed: boolean) => Promise<void>) {
    let agreed: boolean | null = null;
    checkingAudio = true;
    await action(async () => {
      const { refusal, question } = spokenQuestion(await invoke<SpokenVideo[]>("subtitle_translator_spoken", { selected }));
      checkingAudio = false;
      if (refusal) throw refusal;
      if (!question) agreed = false;
      else if (await confirm(question)) agreed = true;
    });
    checkingAudio = false;
    if (agreed !== null) await run(agreed);
  }

  function translate() {
    return ifSpokenFits(null, (agreed) => {
      reviewing = false;
      reviewOnCompletion = offerReview;
      return command("translate", { track, budgetCents: cents, offPeakOnly, agreed });
    });
  }

  function runFolder() {
    const selected = [...included];
    const left = selected.filter((index) => folder?.episodes[index]?.stage !== "done");
    return ifSpokenFits(left, (agreed) => {
      reviewing = false;
      reviewOnCompletion = false;
      return command("run_folder", { budgetCents: cents, offPeakOnly, russianFallback, selected, agreed });
    });
  }

  function chooseEpisode(index: number, checked: boolean) {
    const updated = new Set(included);
    if (checked) updated.add(index);
    else updated.delete(index);
    included = updated;
  }

  function openEnhance(selected: number[] | null) {
    enhancementSelection = selected;
    enhanceOpen = true;
  }

  function startEnhancement(options: EnhancementOptions) {
    const selected = enhancementQueue ? [...enhancementQueue] : null;
    return ifSpokenFits(selected, (agreed) => {
      enhancementSelection = selected;
      return command("enhance", { options: { ...options, agreed }, selected });
    });
  }

  async function renameFolder() {
    if (!await confirm({
      title: "Rename episodes?",
      message: "Apply the names shown in the preview to the source videos and their matching subtitles and exports. Episodes with a name conflict will be skipped.",
      confirmLabel: "Rename episodes",
      cancelLabel: "Cancel",
    })) return;
    await command("rename_folder");
  }

  function selectTrack(next: number | null) {
    track = next;
    version = next === view?.output?.track && view.output.reviewed ? "reviewed" : "original";
    reviewing = false;
    cues = [];
    chosen = new Set();
  }

  async function loadCues(reset: boolean) {
    if (track === null) return;
    const currentTrack = track;
    const next = await invoke<Cue[]>("subtitle_translator_cues", { track });
    if (track !== currentTrack) return;
    cues = next;
    if (reset) {
      chosen = new Set(next.filter((cue) => cue.flag).map((cue) => cue.id));
      onlyFlagged = chosen.size > 0;
    }
    if (!reviewing) {
      reviewing = true;
      await tick();
      reviewPanel?.scrollIntoView({ block: "nearest" });
    }
  }

  function toggleCue(id: number, checked: boolean) {
    const next = new Set(chosen);
    if (checked) next.add(id);
    else next.delete(id);
    chosen = next;
  }

  function openAiSettings() {
    aiSettingsOpen = true;
  }

  function updateKeyStatus(settings: AiView) {
    if (view) view.hasKey = settings.providers.some((provider) => provider.id === "deepseek" && provider.ready);
  }

  async function closeAiSettings() {
    aiSettingsOpen = false;
    try {
      const current = await invoke<View>("subtitle_translator_status");
      if (view) view.hasKey = current.hasKey;
    } catch (failure) {
      error = errorMessage(failure);
    }
  }

  function readPicture(options: BurnedOptions) {
    return command("burned", { options });
  }

  function showSubtitle(kind: Version) {
    return action(() => invoke<void>("subtitle_translator_show_file", {
      track, version: kind,
    }));
  }

  /** Asks for a video, and opens it for the translator. */
  function chooseVideo() {
    return action(async () => {
      importing = "file";
      try {
        const path = await invoke<string | null>("subtitle_translator_choose_video");
        if (path) apply(await invoke<View>("subtitle_translator_import", { path }));
      } finally { importing = null; }
    });
  }

  /** Asks for a video and plays it at once. The page opens it as well when nothing runs, without being waited for. */
  async function watchVideo() {
    let path: string | null = null;
    await action(async () => { path = await invoke<string | null>("subtitle_translator_choose_video"); });
    if (!path) return;
    showPlayer(undefined, null, path);
    if (!view?.progress) void command("import", { path });
  }

  function showPlayer(kind?: Version, start: PlayerStart = null, file: string | null = null) {
    enhanceOpen = false;
    playerFile = file;
    playerSelection = kind && track !== null ? { track, version: kind } : null;
    playerEnhancement = null;
    playerStart = start;
    playerOpen = true;
  }

  function openEnhancement(kind: EnhancementKind) {
    enhanceOpen = burnedOpen = false;
    if (kind === "video" && folder?.selected != null) return showPlayer(undefined, folder.selected);
    playerStart = null;
    playerSelection = null;
    playerFile = null;
    playerEnhancement = kind;
    playerOpen = true;
  }

  function filename(file: string) { return file.split(/[\\/]/).at(-1) ?? file; }
  function trackName(item: Track) {
    const name = item.title || (item.language ? item.language.toUpperCase() : `Track ${item.index}`);
    return `${name} (${item.codec.toUpperCase()})${item.forced ? ", forced" : ""}${item.format ? "" : ", unsupported"}`;
  }

  /** The tracks as the custom menu lists them; "" is "none chosen yet". */
  const trackOptions = $derived<SelectOption<string>[]>([
    { value: "", label: supported ? "Choose a subtitle track" : "No ASS or SRT track" },
    ...(source?.tracks ?? []).map((item) => ({ value: String(item.index), label: trackName(item), disabled: !item.format })),
  ]);
  const versionOptions: SelectOption<Version>[] = [
    { value: "original", label: "Original translation" },
    { value: "reviewed", label: "Reviewed translation" },
  ];

  /** How an episode stands, in a word, and how it is coloured. */
  function stageOf(episode: Episode): { text: string; tone: "plain" | "good" | "warn" | "bad" | "info" } {
    switch (episode.stage) {
      case "running": return { text: "Translating", tone: "info" };
      case "done": return { text: "Translated", tone: "good" };
      case "skipped": return { text: "Skipped", tone: "warn" };
      case "failed": return { text: "Failed", tone: "bad" };
      default: return { text: active ? "Waiting" : "Not translated", tone: "plain" };
    }
  }

  const plural = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;
</script>

<PageHeader title="AI Subtitle Translator" subtitle="Turns the English or Russian subtitles of a video, or of a whole folder, into Greek.">
  <span class="page-status"><span class="light" class:on={view?.hasKey} class:off={view && !view.hasKey}></span>{view ? (view.hasKey ? "DeepSeek is ready" : "DeepSeek needs a key") : error ? "Not checked" : "Checking the key…"}</span>
  <button type="button" class="btn" disabled={locked} aria-haspopup="dialog" onclick={openAiSettings}><KeyRound size={14} /> API keys</button>
</PageHeader>

<div class="translator" lang="en">
  <section class="card surface source" aria-label="What is translated">
    {#if sourcePath}
      <div class="head">
        <span class="tile" aria-hidden="true">{#if folder}<Folder size={19} />{:else}<Film size={19} />{/if}</span>
        <div class="file">
          <strong title={sourcePath}>{filename(sourcePath) || sourcePath}</strong>
          <span title={sourcePath}>{folder ? `${plural(folder.episodes.length, "episode")}, one after the other` : sourcePath}</span>
        </div>
        <button type="button" class="btn small" disabled={locked} onclick={chooseVideo}>Another video</button>
        <button type="button" class="btn small" disabled={locked} onclick={() => command("import_folder")}>Another folder</button>
      </div>
    {:else}
      <EmptyState icon={Film} title="Choose what to translate">
        A video with English or Russian subtitles, in the file (MKV) or in the picture, or a folder with episodes.
        {#snippet actions()}
          <button type="button" class="btn primary" disabled={locked} onclick={chooseVideo}><Film size={15} /> Choose a video</button>
          <button type="button" class="btn" disabled={pending} aria-haspopup="dialog" onclick={watchVideo}><Play size={15} /> Just watch a video</button>
          <button type="button" class="btn" disabled={locked} onclick={() => command("import_folder")}><Folder size={15} /> Choose a folder</button>
        {/snippet}
      </EmptyState>
    {/if}

    {#if source}
      <div class="track">
        <div class="file">
          <strong id="subtitle-track">Subtitles to translate</strong>
          {#if selectedEpisode}<span title={selectedEpisode.name}>{selectedEpisode.name}</span>{/if}
        </div>
        <Select
          value={track === null ? "" : String(track)}
          options={trackOptions}
          disabled={locked || !supported}
          fullWidth
          ariaLabel="Subtitles to translate"
          onchange={(next) => selectTrack(next === "" ? null : Number(next))}
        />
      </div>
    {/if}

    {#if view?.interrupted}
      <Banner title="An enhancement stopped when MYLE closed">
        {view.interrupted} {view.interrupted === 1 ? "episode is" : "episodes are"} left.
        {#snippet actions()}
          <button type="button" class="btn small" disabled={locked} onclick={() => command("forget_enhancement")}>Forget it</button>
          <button type="button" class="btn small" disabled={locked} onclick={() => command("resume_enhancement")}><Play size={13} /> Continue</button>
        {/snippet}
      </Banner>
    {/if}

    {#if problem}
      <Banner tone="bad">{problem}{#snippet actions()}{#if view && !view.hasKey}<button type="button" class="btn small" disabled={locked} onclick={openAiSettings}>API keys</button>{:else if !view}<button type="button" class="btn small" onclick={() => askAgain?.()}>Try again</button>{/if}{/snippet}</Banner>
    {/if}

    {#if statusHeading && (sourcePath || active || importing)}
      <div class="status" class:working={!!active}>
        <div class="status-line"><strong role="status">{statusHeading}</strong>{#if progressValue !== null}<span>{Math.round(progressValue * 100)}%</span>{/if}</div>
        {#if active}<ProgressBar value={progressValue} label={statusHeading} />{/if}
        {#if folder && runningEpisode >= 0}
          <p title={folder.episodes[runningEpisode].name}>{runningEpisode + 1} of {folder.episodes.length}: {folder.episodes[runningEpisode].name}</p>
        {:else if active?.api && active.total}
          <p>{active.done} of {plural(active.total, "line")}</p>
        {/if}
        {#if statusNote}<p>{statusNote}</p>{/if}
      </div>
    {/if}

    {#if sourcePath || active}
      <div class="actions">
        {#if active}
          <button type="button" class="btn danger" disabled={pending || active.cancelling} onclick={() => command("cancel")}><X size={15} /> {active.cancelling ? "Stopping…" : "Cancel"}</button>
          {#if onlyPicture}
            <button type="button" class="btn" aria-haspopup="dialog" onclick={() => burnedOpen = true}><ScanText size={15} /> Show the details</button>
          {:else if sourcePath}
            <button type="button" class="btn" disabled={pending} aria-haspopup="dialog" onclick={() => showPlayer(undefined, enhancedCount ? "enhanced" : "continue")}>
              <Play size={15} /> {enhancedCount ? `Watch enhanced episodes (${enhancedCount})` : "Open player"}
            </button>
          {/if}
        {:else}
          {#if sourcePath && next !== null}
            <button type="button" class="btn wrap" class:primary={!folder || doneCount === folder.episodes.length} disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer(undefined, "continue")}>
              <Play size={15} /> Continue{folder ? " " + (folder.episodes[next]?.shortName ?? folder.episodes[next]?.name ?? "").replace(/\.[^.]+$/, "") : ""}{watches[next]?.resume ? " at " + formatClock(watches[next].resume / 1000) : ""}
            </button>
          {/if}
          {#if onlyPicture}
            <button type="button" class="btn primary" disabled={locked} aria-haspopup="dialog" onclick={() => burnedOpen = true}><ScanText size={15} /> Read them from the picture</button>
            {#if next === null}<button type="button" class="btn" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer()}><Play size={15} /> Just watch</button>{/if}
          {:else if !folder || doneCount < folder.episodes.length}
            <button type="button" class="btn" class:primary={!!folder || !result} disabled={locked || !validBudget || (folder ? remainingIncluded === 0 : track === null)} onclick={() => folder ? runFolder() : translate()}>
              <Languages size={15} /> {folder ? included.size < folder.episodes.length ? "Translate checked" : canRetry ? "Translate the rest" : "Translate the folder" : result ? "Translate again" : problem ? "Try again" : "Translate"}
            </button>
          {/if}
          {#if folder && source && supported && !result}
            <button type="button" class="btn" disabled={locked || !validBudget || track === null} onclick={translate}>Translate only this episode</button>
          {/if}
          {#if folder}
            <button type="button" class="btn" disabled={locked || !included.size} aria-haspopup="dialog" onclick={() => openEnhance([...included])}><Sparkles size={15} /> {enhanceLabel}</button>
          {/if}
          {#if source}
            <button type="button" class="btn" disabled={locked} aria-haspopup="dialog" onclick={() => openEnhance(null)}><Sparkles size={15} /> {folder ? "Enhance only this episode" : "Enhance the video"}</button>
          {/if}
          {#if (folder || source) && !onlyPicture && next === null}
            <button type="button" class="btn" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer()}><Play size={15} /> Open player</button>
          {/if}
        {/if}
      </div>
    {/if}

    {#if view?.enhancements?.video}
      <div class="row">
        <Sparkles size={16} aria-hidden="true" />
        <span class="name" title={view.enhancements.video}>{filename(view.enhancements.video)}</span>
        <button type="button" class="btn small" disabled={pending} onclick={() => openEnhancement("video")}><Play size={13} /> Play enhanced</button>
      </div>
    {/if}

    {#if view?.outputFolder}
      <div class="row quiet">
        <Folder size={16} aria-hidden="true" />
        <span class="name" title={view.outputFolder}>Saved in {view.outputFolder}</span>
        <button type="button" class="btn small" disabled={pending} onclick={() => action(() => invoke<void>("subtitle_translator_open_output"))}>Open folder</button>
      </div>
    {/if}
  </section>

  {#if result}
    <section class="card surface results" aria-labelledby="subtitle-results">
      <h2 class="section-title" id="subtitle-results">Greek subtitles <small>{plural(result.cues, "line")}, from {result.sourceLanguage === "russian" ? "Russian" : "English"}</small></h2>
      <div class="row">
        <ScanText size={16} aria-hidden="true" />
        <span class="name" title={path ?? undefined}>{path ? filename(path) : ""}</span>
        {#if result.reviewed}<Select bind:value={version} options={versionOptions} disabled={locked} ariaLabel="Which translation" size="sm" align="end" />{/if}
      </div>
      <div class="actions">
        <button type="button" class="btn" class:primary={!folder && next === null && !result.burned} disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer(version)}><Play size={15} /> Play with Greek subtitles</button>
        <button type="button" class="btn" disabled={locked} aria-expanded={reviewing} onclick={() => reviewing ? reviewing = false : void action(() => loadCues(true))}><ScanText size={15} /> {reviewing ? "Close the review" : "Review the lines"}</button>
        <button type="button" class="btn" disabled={locked} title="Makes a video that always shows them" onclick={() => command("burn", { track, version, encoding: useGpu ? "auto" : "cpu" })}><Film size={15} /> Burn into the video</button>
        <button type="button" class="btn" disabled={locked} onclick={() => showSubtitle(version)}>Show the file</button>
      </div>
      {#if result.burned}
        <div class="row">
          <Film size={16} aria-hidden="true" />
          <span class="name" title={result.burned}>{filename(result.burned)}</span>
          <button type="button" class="btn small primary" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer("burned")}><Play size={13} /> Play</button>
        </div>
      {/if}

      {#if reviewing}
        <div class="review" bind:this={reviewPanel}>
          <div class="head">
            <h3 class="section-title">Review <small>{chosen.size} of {cues.length} picked, {flaggedCount} may be wrong</small></h3>
            <label class="opt"><input type="checkbox" class="check" bind:checked={onlyFlagged} /> Only those that may be wrong</label>
            <button type="button" class="btn small primary" disabled={locked || chosen.size === 0 || !validBudget} onclick={() => command("recheck", { track, selected: [...chosen], budgetCents: cents, offPeakOnly })}>Translate {plural(chosen.size, "line")} again</button>
          </div>
          <div class="cues">
            {#each visibleCues as cue (cue.id)}
              <label class="cue">
                <input type="checkbox" class="check" checked={chosen.has(cue.id)} disabled={locked} onchange={(event) => toggleCue(cue.id, event.currentTarget.checked)} />
                <span class="lines">
                  <span class="when">{cue.time}{#if cue.flag}<em>{cue.flag}</em>{/if}</span>
                  <span class="from" lang={result.sourceLanguage === "russian" ? "ru" : "en"}>{cue.source}</span>
                  <span lang="el">{cue.greek}</span>
                </span>
              </label>
            {:else}
              <p>No line looks wrong. Untick the filter to see all of them.</p>
            {/each}
          </div>
        </div>
      {/if}
    </section>
  {/if}

  <section class="card surface settings" aria-labelledby="subtitle-settings">
    <h2 class="section-title" id="subtitle-settings">Settings</h2>
    <div class="budget">
      <label for="subtitle-budget">Most to spend on an episode</label>
      <NumberField id="subtitle-budget" label="Most to spend on an episode, in dollars" bind:value={budget} min={0} max={100} step={0.01} unit="$" disabled={locked} />
      <p class:wrong={!validBudget}>{!validBudget ? "From 0 to 100 dollars." : sourcePath && view?.spentUsd ? `Spent on this one: ${usd.format(view.spentUsd)}` : "It stops there and keeps the lines it has."}</p>
    </div>
    <label class="option">
      <span><strong>Use Russian when English is missing</strong><small>For folders. Tracks with the full dialogue come first.</small></span>
      <input type="checkbox" class="switch" bind:checked={russianFallback} disabled={locked} />
    </label>
    <label class="option">
      <span><strong>Wait for the cheaper hours</strong><small>Lines translated before are used at any time.</small></span>
      <input type="checkbox" class="switch" bind:checked={offPeakOnly} disabled={locked} />
    </label>
    <label class="option">
      <span><strong>Open the review when it finishes</strong><small>For one video, with the lines that may be wrong.</small></span>
      <input type="checkbox" class="switch" bind:checked={offerReview} disabled={locked} />
    </label>
    <label class="option">
      <span><strong>Use the graphics card</strong><small>To burn subtitles into a video, when it can.</small></span>
      <input type="checkbox" class="switch" bind:checked={useGpu} disabled={locked} />
    </label>
    {#if usageRows.length}
      <dl>
        {#each usageRows as usage (usage.recheck)}
          <div>
            <dt>{usage.recheck ? "Last review" : "Last translation"}</dt>
            <dd>{plural(usage.requests, "request")}, {plural(usage.cached, "line")} from before, about {usd.format(usage.costUsd)}</dd>
          </div>
        {/each}
      </dl>
    {/if}
  </section>

  {#if folder}
    <section class="card surface episodes" aria-labelledby="subtitle-episodes">
      <div class="head">
        <h2 class="section-title" id="subtitle-episodes">Episodes <small>{doneCount} of {folder.episodes.length} translated{watchedCount ? `, ${watchedCount} watched` : ""}{enhancedCount ? `, ${enhancedCount} enhanced` : ""}</small></h2>
        <button type="button" class="btn small" aria-expanded={renamePreview} disabled={locked || (!renameCount && !renamePreview)} title={renameCount ? "See shorter names for the files" : "The names are short already"} onclick={() => renamePreview = !renamePreview}>{renamePreview ? "Keep the names" : "Shorter names"}</button>
        {#if renamePreview && renameCount}<button type="button" class="btn small primary" disabled={locked} onclick={renameFolder}>Rename {plural(renameCount, "episode")}</button>{/if}
      </div>
      <label class="opt all">
        <input type="checkbox" class="check" checked={included.size === folder.episodes.length} indeterminate={included.size > 0 && included.size < folder.episodes.length}
          disabled={locked} aria-label="Check every episode" onchange={(event) => included = new Set(event.currentTarget.checked ? folder.episodes.map((_, index) => index) : [])} />
        {included.size} of {folder.episodes.length} checked
      </label>
      <ol>
        {#each folder.episodes as episode, index (index)}
          {@const watch = watches[index]}
          {@const stage = stageOf(episode)}
          <li class:current={folder.selected === index}>
            <input type="checkbox" class="check" aria-label={"Include " + episode.name} checked={included.has(index)} disabled={locked} onchange={(event) => chooseEpisode(index, event.currentTarget.checked)} />
            <button type="button" class="episode" aria-pressed={folder.selected === index} disabled={locked} title={episode.name} onclick={() => command("pick_episode", { index })}>
              <span class="number" aria-hidden="true">{String(index + 1).padStart(2, "0")}</span>
              <span class="about">
                <span class="name">{episode.name}</span>
                {#if renamePreview && episode.shortName}<span class="new-name">{episode.shortName}</span>{/if}
                {#if watch?.watched || watch?.resume}
                  <small>{#if watch.watched}<Check size={12} strokeWidth={2.6} aria-hidden="true" /> Watched{/if}{watch.watched && watch.resume ? ", left at " : watch.resume ? "Left at " : ""}{watch.resume ? formatClock(watch.resume / 1000) + (watch.duration ? " of " + formatClock(watch.duration / 1000) : "") : ""}</small>
                {/if}
                {#if episode.detail}<small>{message(episode.detail)}</small>{/if}
                {#if episode.renameError}<small class="wrong">{episode.renameError}</small>{/if}
                {#if episode.enhancementStatus}<small>{episode.enhancementStatus}</small>{/if}
              </span>
              <Badge tone={stage.tone}>{stage.text}</Badge>
            </button>
            <button type="button" class="btn small" disabled={pending} aria-haspopup="dialog" aria-label={(episode.enhanced ? "Play the enhanced version of " : "Play ") + episode.name} onclick={() => showPlayer(undefined, index)}>
              {#if episode.enhanced}<Sparkles size={13} aria-hidden="true" /> Enhanced{:else}<Play size={13} aria-hidden="true" /> Play{/if}
            </button>
          </li>
        {/each}
      </ol>
    </section>
  {/if}
</div>

{#if aiSettingsOpen}
  <SettingsDialog section="ai" aiOnly onAiChange={updateKeyStatus} onclose={closeAiSettings} />
{/if}

{#if enhanceOpen && (source || enhancementSelection)}
  <EnhanceDialog name={enhancementQueue ? `${enhancementQueue.length} ${enhancementQueue.length === 1 ? "episode" : "episodes"}` : filename(source?.path ?? "")}
    selected={enhancementQueue} skipped={(enhancementSelection?.length ?? 0) - (enhancementQueue?.length ?? 0)} folder={view?.outputFolder ?? null}
    progress={active ?? null} {pending} error={problem} files={view?.enhancements ?? { preview: null, video: null }} ready={enhancedCount}
    notice={enhancementSelection ? view?.notice ?? null : null}
    onrun={startEnhancement} oncancel={() => command("cancel")}
    onopen={openEnhancement} onwatch={(preferEnhanced) => showPlayer(undefined, preferEnhanced ? "enhanced" : "continue")}
    onclose={() => enhanceOpen = false} />
{/if}

{#if burnedOpen && onlyPicture}
  <BurnedDialog name={filename(sourcePath ?? "")} folder={view?.outputFolder ?? null} progress={active ?? null} {pending} error={problem} notice={view?.notice ?? null}
    preview={!!view?.enhancements?.preview} onrun={readPicture} oncancel={() => command("cancel")} onopen={() => openEnhancement("preview")} onclose={() => burnedOpen = false} />
{/if}

{#if playerOpen}
  <PlayerDialog selection={playerSelection} enhancement={playerEnhancement} start={playerStart} file={playerFile} onclose={() => playerOpen = false} />
{/if}

<style>
  .light { width: 8px; height: 8px; border-radius: 50%; background: var(--idle); }

  .light.on { background: var(--ok); }

  .light.off { background: var(--warn); }

  .translator { display: grid; grid-template-areas: "source settings" "results settings" "episodes settings"; grid-template-columns: minmax(0, 1fr) minmax(270px, 340px); grid-template-rows: auto auto 1fr; align-items: start; gap: 12px; container-type: inline-size; }

  .card { display: grid; gap: 14px; min-width: 0; padding: 16px; }

  .source { grid-area: source; }

  .results { grid-area: results; }

  .episodes { grid-area: episodes; }

  /* Beside a long list of episodes it stays in sight. */
  .settings { position: sticky; top: 0; grid-area: settings; gap: 16px; }

  .section-title { margin: 0; }

  .head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .head .section-title { flex: 1; }

  .tile { display: grid; flex: none; place-items: center; width: 40px; height: 40px; margin-right: 5px; border-radius: var(--tile-radius); background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .file { display: grid; flex: 1 1 200px; min-width: 0; }

  .file > *,
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .file span,
  small,
  .card p { color: var(--text-3); font-size: var(--fs-sm); }

  .track { display: grid; grid-template-columns: minmax(130px, 0.7fr) minmax(0, 1fr); align-items: center; gap: 12px; font-size: var(--fs-md); }

  .status { display: grid; gap: 7px; min-width: 0; }

  .status p { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .status-line { display: flex; justify-content: space-between; gap: 12px; font-size: var(--fs-md); font-variant-numeric: tabular-nums; }

  .status.working { padding: 12px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); }

  .actions { display: flex; flex-wrap: wrap; gap: 8px; }

  .row { display: flex; align-items: center; gap: 11px; min-width: 0; min-height: 44px; padding: 7px 8px 7px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); font-size: var(--fs-md); }

  .row > :global(svg) { flex: none; color: var(--text-3); }

  .row .name { flex: 1; min-width: 0; }

  .row.quiet { min-height: 0; padding: 0 0 0 2px; background: none; box-shadow: none; color: var(--text-3); font-size: var(--fs-sm); }

  .opt { display: flex; align-items: center; gap: 10px; font-size: var(--fs-md); cursor: pointer; }

  /* Settings */
  .budget { display: grid; gap: 7px; }

  .budget label { font-size: var(--fs-md); font-weight: 700; }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 14px; cursor: pointer; }

  .option strong,
  .option small { display: block; }

  .option strong { font-size: var(--fs-md); }

  dl { display: grid; gap: 10px; margin: 0; padding-top: 14px; border-top: 1px solid var(--line); font-size: var(--fs-sm); }

  dt { font-weight: 700; }

  dd { margin: 0; color: var(--text-3); }

  .card .wrong { color: var(--danger); }

  /* Episodes */
  .all { padding-left: 12px; color: var(--text-3); font-size: var(--fs-sm); }

  ol { display: grid; gap: 1px; margin: 0; padding: 6px; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 6px; padding: 0 6px; border-radius: var(--radius-sm); }

  li:hover { background: var(--hover); }

  li.current { background: var(--selected); }

  .episode { display: flex; align-items: center; gap: 12px; min-width: 0; min-height: 44px; padding: 7px 8px; border-radius: var(--radius-sm); font-size: var(--fs-md); text-align: left; }

  .number { flex: none; min-width: 2ch; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .about { display: grid; flex: 1; min-width: 0; }

  .about small { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }

  .about small :global(svg) { color: var(--ok); }

  .new-name { color: var(--ok); font-size: var(--fs-sm); }

  /* The lines of a translation */
  .review { display: grid; gap: 12px; padding-top: 16px; border-top: 1px solid var(--line); }

  .cues { max-height: max(380px, 100vh - 420px); padding: 6px; overflow: auto; border-radius: var(--radius-md); background: var(--well); box-shadow: var(--sunk); }

  .cues p { padding: 14px; }

  .cue { display: flex; align-items: flex-start; gap: 12px; padding: 9px 10px; border-radius: var(--radius-sm); cursor: pointer; content-visibility: auto; contain-intrinsic-size: auto 78px; }

  .cue:hover { background: var(--hover); }

  .lines { display: grid; gap: 2px; min-width: 0; color: var(--text-1); font-size: var(--fs-md); overflow-wrap: anywhere; }

  .when { display: flex; flex-wrap: wrap; gap: 4px 12px; color: var(--text-3); font-size: var(--fs-sm); font-variant-numeric: tabular-nums; }

  .when em { color: var(--warn); font-style: normal; }

  .from { color: var(--text-2); }

  @media (max-width: 1080px) {
    .translator { grid-template-areas: "source" "results" "settings" "episodes"; grid-template-columns: minmax(0, 1fr); grid-template-rows: auto; }
    .settings { position: static; }
  }
</style>
