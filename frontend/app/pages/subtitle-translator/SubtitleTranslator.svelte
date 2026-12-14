<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Film from "@lucide/svelte/icons/film";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Languages from "@lucide/svelte/icons/languages";
  import Play from "@lucide/svelte/icons/play";
  import ScanText from "@lucide/svelte/icons/scan-text";
  import X from "@lucide/svelte/icons/x";
  import ProgressBar from "../../../lib/components/ProgressBar.svelte";
  import Select, { type SelectOption } from "../../../lib/components/Select.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import SettingsDialog from "../github-releases/SettingsDialog.svelte";
  import type { AiView } from "../github-releases/api";
  import EnhanceDialog, { type EnhancementFiles, type EnhancementKind, type EnhancementOptions } from "./EnhanceDialog.svelte";
  import PlayerDialog, { type PlayerSelection, type PlayerStart } from "./PlayerDialog.svelte";
  import { dropFinished, enhanceQueue, unfinished } from "./episode-queue";
  import { spokenQuestion, type SpokenVideo } from "./spoken";
  import { bringEarlierProgress, clock, nextEpisode, WATCH_EVENT, watchApi, type Watch } from "./watched";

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
  let budget = $state<number | undefined>(0.05);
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
  let playerOpen = $state(false);
  let playerSelection = $state<PlayerSelection | null>(null);
  let playerEnhancement = $state<EnhancementKind | null>(null);
  let playerStart = $state<PlayerStart>(null);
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
    : toEnhance.length && toEnhance.every((index) => folder?.episodes[index]?.enhanced) ? "Enhance again" : "Enhance checked episodes");
  const enhancementQueue = $derived(enhancementSelection && !view?.progress
    ? enhanceQueue(folder?.episodes ?? [], enhancementSelection) : enhancementSelection);
  const doneCount = $derived(folder?.episodes.filter((episode) => episode.stage === "done").length ?? 0);
  const remainingIncluded = $derived(folder?.episodes.filter((episode, index) => included.has(index) && episode.stage !== "done").length ?? 0);
  const renameCount = $derived(folder?.episodes.filter((episode) => episode.shortName).length ?? 0);
  const runningEpisode = $derived(folder?.episodes.findIndex((episode) => episode.stage === "running") ?? -1);
  const supported = $derived(source?.tracks.some((item) => item.format) ?? false);
  const result = $derived(view?.output && view.output.track === track ? view.output : null);
  const path = $derived(version === "reviewed" ? result?.reviewed : result?.original);
  /** One text, so that looking again at the same episodes does not read their progress again. */
  const watchPaths = $derived((folder ? folder.episodes.map((episode) => folder.path.replace(/[\\/]+$/, "") + "\\" + episode.name) : source ? [source.path] : []).join("\n"));
  const watchedCount = $derived(watches.filter((watch) => watch.watched).length);
  const next = $derived(nextEpisode(watches));
  const sourcePath = $derived(folder?.path ?? source?.path);
  const selectedEpisode = $derived(folder?.selected == null ? null : folder.episodes[folder.selected]);
  const canRetry = $derived(folder?.episodes.some((episode) => episode.stage === "failed" || episode.stage === "skipped"));
  const cents = $derived(budget === undefined ? -1 : Math.round(budget * 100));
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
    if (active?.cancelling) return "Canceling…";
    if (active?.waitingUntil) return "Waiting for off-peak pricing";
    if (active) return active.label;
    if (checkingAudio) return "Checking the audio language…";
    if (importing) return importing === "folder" ? "Choosing a folder…" : "Choosing a video…";
    if (problem) return "Action needed";
    if (!view) return "Loading translator…";
    if (view.notice === "Enhanced video ready." || view.notice === "Enhancement preview ready.") return view.notice.replace(/\.$/, "");
    if (folder && doneCount === folder.episodes.length) return "All episodes translated";
    if (folder) return canRetry ? "Ready to retry" : "Ready to translate folder";
    if (result?.burned) return "Video export ready";
    if (result) return "Subtitles ready";
    if (source && !supported) return "No compatible subtitle track";
    return source ? "Ready to translate" : "";
  });
  const statusNote = $derived.by(() => {
    if (active?.waitingUntil) {
      return `Next request from ${localTime.format(active.waitingUntil * 1000)}. Keep MYLE open to resume.`;
    }
    if (active) return "";
    if (view?.notice && view.notice !== `${statusHeading}.`) return view.notice;
    if (source && !supported) return "Choose a video with embedded ASS or SRT subtitles.";
    if (source && track === null) return "Select an English or Russian subtitle track.";
    return "";
  });

  function message(text: string) {
    if (text.startsWith("Add a DeepSeek key")) return "Add a DeepSeek key under Manage API keys to translate new lines.";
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

  $effect(() => void readWatched(watchPaths));

  async function finishJob(next: View) {
    const showReview = reviewOnCompletion;
    reviewOnCompletion = false;
    if (next.error || next.output?.track !== track) return;
    if (showReview || reviewing) await loadCues(showReview);
  }

  onMount(() => {
    let alive = true;
    let polling = false;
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
        if (alive) error = String(failure);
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
    catch (failure) { error = String(failure); }
    finally { pending = false; }
  }

  function command(name: string, args?: Record<string, unknown>) {
    return action(async () => {
      if (name === "import" || name === "import_folder") importing = name === "import" ? "file" : "folder";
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
      error = String(failure);
    }
  }

  function showSubtitle(kind: Version) {
    return action(() => invoke<void>("subtitle_translator_show_file", {
      track, version: kind,
    }));
  }

  function showPlayer(kind?: Version, start: PlayerStart = null) {
    enhanceOpen = false;
    playerSelection = kind && track !== null ? { track, version: kind } : null;
    playerEnhancement = null;
    playerStart = start;
    playerOpen = true;
  }

  function openEnhancement(kind: EnhancementKind) {
    enhanceOpen = false;
    if (kind === "video" && folder?.selected != null) return showPlayer(undefined, folder.selected);
    playerStart = null;
    playerSelection = null;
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

  const episodeStages: Record<Episode["stage"], string> = {
    pending: "Queued",
    running: "Processing",
    done: "Translated",
    skipped: "Skipped",
    failed: "Failed",
  };
</script>

<div class="translator" lang="en">
  <header class="translator-heading">
    <span class="heading-icon" aria-hidden="true"><Languages size={24} strokeWidth={1.7} /></span>
    <div>
      <h1>AI Subtitle Translator</h1>
      <p class="language-pair">English or Russian <ArrowRight size={13} aria-hidden="true" /> Greek</p>
    </div>
  </header>

  <div class="workspace">
    <section class="panel source-panel" aria-labelledby="subtitle-source">
      <div class="section-head">
        <h2 id="subtitle-source">Source</h2>
        <div class="actions">
          <button type="button" class="btn pill" disabled={locked} onclick={() => command("import")}>
            <Film size={16} /> Choose video
          </button>
          <button type="button" class="btn pill" disabled={locked} onclick={() => command("import_folder")}>
            <Folder size={16} /> Choose folder
          </button>
        </div>
      </div>

      {#if sourcePath}
        <div class="source-selection">
          <span class="source-icon" aria-hidden="true">
            {#if folder}<Folder size={19} />{:else}<Film size={19} />{/if}
          </span>
          <div class="file-info">
            <strong class="one-line" title={sourcePath}>{filename(sourcePath) || sourcePath}</strong>
            <span class="meta one-line" title={sourcePath}>{folder ? folder.episodes.length + " episodes in order" : sourcePath}</span>
          </div>
        </div>
      {:else}
        <p class="empty-source">Choose an MKV with English or Russian subtitles, or a folder of episodes to translate in order.</p>
      {/if}

      {#if source}
        <div class="track-row">
          <div class="file-info">
            <label for="subtitle-track">Source subtitle track</label>
            {#if selectedEpisode}<span class="meta one-line" title={selectedEpisode.name}>{selectedEpisode.name}</span>{/if}
          </div>
          <span class="select-field">
            <Select
              value={track === null ? "" : String(track)}
              options={trackOptions}
              disabled={locked || !supported}
              fullWidth
              ariaLabel="Source subtitle track"
              onchange={(next) => selectTrack(next === "" ? null : Number(next))}
            />
          </span>
        </div>
      {/if}

      {#if view?.outputFolder}
        <div class="output-location">
          <FolderOpen size={18} aria-hidden="true" />
          <div class="file-info">
            <strong>Output folder</strong>
            <span class="meta one-line" title={view.outputFolder}>{view.outputFolder}</span>
          </div>
          <button type="button" class="btn pill" disabled={pending}
            onclick={() => action(() => invoke<void>("subtitle_translator_open_output"))}>Open folder</button>
        </div>
      {/if}

      {#if statusHeading}
        <div class="task-status" class:working={!!active}>
          <div class="section-head status-line">
            <strong role="status">{statusHeading}</strong>
            {#if progressValue !== null}
              <span class="meta metric">{Math.round(progressValue * 100)}%</span>
            {/if}
          </div>
          {#if folder && runningEpisode >= 0}
            <p class="meta one-line" title={folder.episodes[runningEpisode].name}>
              {runningEpisode + 1} of {folder.episodes.length} · {folder.episodes[runningEpisode].name}
            </p>
          {:else if active?.api && active.total}
            <p class="meta">{active.done} of {active.total} lines</p>
          {/if}
          {#if active}<ProgressBar value={progressValue} label={statusHeading} />{/if}
          {#if problem}
            <p class="problem" role="alert">{problem}</p>
          {:else if statusNote}
            <p class="meta">{statusNote}</p>
          {/if}
        </div>
      {/if}

      {#if view?.interrupted}
        <div class="interrupted" role="status">
          <p><strong>Enhancement stopped when MYLE closed.</strong> {view.interrupted} {view.interrupted === 1 ? "episode is" : "episodes are"} left.</p>
          <div class="actions">
            <button type="button" class="btn primary pill" disabled={locked} onclick={() => command("resume_enhancement")}><Play size={16} /> Continue</button>
            <button type="button" class="btn pill" disabled={locked} onclick={() => command("forget_enhancement")}>Dismiss</button>
          </div>
        </div>
      {/if}

      {#if sourcePath || active}
        <div class="actions primary-actions">
          {#if active}
            <button type="button" class="btn danger pill" disabled={pending || active.cancelling} onclick={() => command("cancel")}>
              <X size={17} /> {active.cancelling ? "Canceling…" : "Cancel"}
            </button>
            {#if sourcePath}
              <button type="button" class="btn pill" disabled={pending} aria-haspopup="dialog"
                onclick={() => showPlayer(undefined, enhancedCount ? "enhanced" : "continue")}>
                <Play size={16} /> {enhancedCount ? `Watch enhanced episodes (${enhancedCount})` : "Open player"}
              </button>
            {/if}
          {:else}
            {#if sourcePath && next !== null}
              <button type="button" class="btn pill" class:primary={!folder || doneCount === folder.episodes.length} disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer(undefined, "continue")}>
                <Play size={16} /> Continue{folder ? " " + filename(folder.episodes[next]?.name ?? "").replace(/\.[^.]+$/, "") : ""}{watches[next]?.resume ? " at " + clock(watches[next].resume) : ""}
              </button>
            {/if}
            {#if !folder || doneCount < folder.episodes.length}
              <button type="button" class="btn pill" class:primary={!!folder || !result} disabled={locked || !validBudget || (folder ? remainingIncluded === 0 : track === null)}
                onclick={() => folder ? runFolder() : translate()}>
                <Languages size={17} /> {folder ? included.size < folder.episodes.length ? "Translate checked episodes" : canRetry ? "Translate remaining" : "Translate folder" : result ? "Translate again" : problem ? "Retry translation" : "Translate episode"}
              </button>
            {/if}
            {#if folder && source && supported && !result}
              <button type="button" class="btn pill" disabled={locked || !validBudget || track === null} onclick={translate}>Translate selected episode</button>
            {/if}
            {#if folder}
              <button type="button" class="btn pill" disabled={locked || !included.size} aria-haspopup="dialog" onclick={() => openEnhance([...included])}>
                <Film size={16} /> {enhanceLabel}
              </button>
            {/if}
            {#if source}
              <button type="button" class="btn pill" disabled={locked} aria-haspopup="dialog" onclick={() => openEnhance(null)}>
                <Film size={16} /> Enhance video
              </button>
            {/if}
            {#if sourcePath && next === null}
              <button type="button" class="btn pill" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer()}>
                <Play size={16} /> Open player
              </button>
            {/if}
          {/if}
        </div>
      {/if}

      {#if view?.enhancements?.video}
        <div class="result-file video-result">
          <Film size={18} aria-hidden="true" />
          <span class="one-line" title={view.enhancements.video}>{filename(view.enhancements.video)}</span>
          <button type="button" class="btn pill" disabled={pending} onclick={() => openEnhancement("video")}><Play size={15} /> Play enhanced video</button>
        </div>
      {/if}
    </section>

    {#if result}
      <section class="panel results-panel" aria-labelledby="subtitle-results">
        <div class="section-head">
          <h2 id="subtitle-results">Greek subtitles</h2>
          <span class="meta">{result.cues} lines · From {result.sourceLanguage === "russian" ? "Russian" : "English"}</span>
        </div>
        <div class="result-file">
          <ScanText size={18} aria-hidden="true" />
          <span class="one-line" title={path ?? undefined}>{path ? filename(path) : ""}</span>
          {#if result.reviewed}
            <span class="select-field result-version">
              <Select bind:value={version} options={versionOptions} disabled={locked} ariaLabel="Subtitle version" size="sm" align="end" />
            </span>
          {/if}
        </div>
        <div class="actions">
          <button type="button" class="btn pill" class:primary={!result.burned} disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer(version)}><Play size={16} /> Play with Greek subtitles</button>
          <button type="button" class="btn pill" disabled={locked} onclick={() => showSubtitle(version)}>Show subtitle file</button>
          <button type="button" class="btn pill" disabled={locked} aria-expanded={reviewing}
            onclick={() => reviewing ? reviewing = false : void action(() => loadCues(true))}>
            <ScanText size={16} /> {reviewing ? "Close review" : "Review translation"}
          </button>
          <button type="button" class="btn pill" disabled={locked}
            onclick={() => command("burn", { track, version, encoding: useGpu ? "auto" : "cpu" })}>
            <Film size={16} /> Burn subtitles into video
          </button>
        </div>
        {#if result.burned}
          <div class="result-file video-result">
            <Film size={18} aria-hidden="true" />
            <span class="one-line" title={result.burned}>{filename(result.burned)}</span>
            <button type="button" class="btn primary pill" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer("burned")}>
              <Play size={15} /> Play export
            </button>
          </div>
        {/if}
      </section>
    {/if}

    <section class="panel settings-panel" aria-labelledby="subtitle-settings">
      <h2 id="subtitle-settings">Translation settings</h2>
      <div class="settings-group">
        <div class="provider-summary">
          <div class="file-info">
            <strong>DeepSeek Flash</strong>
            <span class="meta">Thinking disabled</span>
          </div>
        </div>
        <div class="key-row">
          <span class="key-state meta"><KeyRound size={15} aria-hidden="true" />
            {view ? view.hasKey ? "API key ready" : "API key needed" : "Checking key…"}
          </span>
          <button type="button" class="btn pill" disabled={locked} aria-haspopup="dialog" onclick={openAiSettings}>Manage API keys</button>
        </div>
      </div>
      <div class="settings-group budget-block">
        <label for="subtitle-budget">Budget per episode</label>
        <div class="budget" class:invalid={!validBudget}>
          <input id="subtitle-budget" type="number" min="0" max="100" step="0.01" bind:value={budget}
            disabled={locked} aria-invalid={!validBudget} aria-describedby="subtitle-usage" />
          <span class="meta">USD</span>
        </div>
        <p id="subtitle-usage" class="meta">{validBudget ? "Estimated spend " + usd.format(view?.spentUsd ?? 0) : "Enter an amount from $0 to $100."}</p>
      </div>
      <details class="settings-group advanced">
        <summary><span>More options</span><ChevronDown size={16} aria-hidden="true" /></summary>
        <div class="option-list">
          <label class="option">
            <input type="checkbox" class="check" bind:checked={russianFallback} disabled={locked} />
            <span><strong>Use Russian if English is missing</strong><small>For folder translation. Prefers full dialogue tracks.</small></span>
          </label>
          <label class="option">
            <input type="checkbox" class="check" bind:checked={offPeakOnly} disabled={locked} />
            <span><strong>Wait for off-peak rates</strong><small>Reuse cached lines at any time.</small></span>
          </label>
          <label class="option">
            <input type="checkbox" class="check" bind:checked={offerReview} disabled={locked} />
            <span><strong>Open review after translation</strong><small>Show flagged lines when one episode finishes.</small></span>
          </label>
          <label class="option">
            <input type="checkbox" class="check" bind:checked={useGpu} disabled={locked} />
            <span><strong>Use GPU for burn-in</strong><small>Use hardware encoding when available.</small></span>
          </label>
        </div>
      </details>
      {#if usageRows.length}
        <dl class="settings-group usage">
          {#each usageRows as usage (usage.recheck)}
            <div>
              <dt>{usage.recheck ? "Review usage" : "Translation usage"}</dt>
              <dd class="meta">{usage.cached} cached lines, {usage.requests} API {usage.requests === 1 ? "call" : "calls"}</dd>
              <dd class="meta">{usd.format(usage.costUsd)} estimated</dd>
            </div>
          {/each}
        </dl>
      {/if}
    </section>

    {#if folder}
      <section class="panel folder-panel" aria-labelledby="subtitle-folder-title">
        <div class="section-head">
          <div>
            <h2 id="subtitle-folder-title">Episodes</h2>
            <p class="meta">{doneCount} of {folder.episodes.length} translated{watchedCount ? `, ${watchedCount} watched` : ""}{enhancedCount ? `, ${enhancedCount} enhanced` : ""}</p>
          </div>
          <div class="actions">
            <button type="button" class="btn pill" aria-expanded={renamePreview} disabled={locked || (!renameCount && !renamePreview)}
              onclick={() => renamePreview = !renamePreview}>
              {renamePreview ? "Close preview" : "Preview short names"}
            </button>
            {#if renamePreview && renameCount}
              <button type="button" class="btn pill" disabled={locked} onclick={renameFolder}>
                Rename {renameCount} {renameCount === 1 ? "episode" : "episodes"}
              </button>
            {/if}
          </div>
        </div>
        <div class="episode-selection">
          <label class="episode-check">
            <input type="checkbox" class="batch-checkbox" checked={included.size === folder.episodes.length}
              indeterminate={included.size > 0 && included.size < folder.episodes.length}
              disabled={locked} onchange={(event) => included = new Set(event.currentTarget.checked ? folder.episodes.map((_, index) => index) : [])} />
            <span class="batch-mark" aria-hidden="true"></span>
            Select all
          </label>
          <span class="meta">{included.size} checked</span>
        </div>
        <ol class="episode-list">
          {#each folder.episodes as episode, index (index)}
            {@const watch = watches[index]}
            <li class:current={folder.selected === index}>
              <label class="episode-toggle">
                <input type="checkbox" class="batch-checkbox" aria-label={"Include " + episode.name} checked={included.has(index)}
                  disabled={locked} onchange={(event) => chooseEpisode(index, event.currentTarget.checked)} />
                <span class="batch-mark" aria-hidden="true"></span>
              </label>
              <button type="button" class="episode-row" aria-pressed={folder.selected === index}
                disabled={locked} onclick={() => command("pick_episode", { index })}>
                <span class="episode-index metric" aria-hidden="true">{String(index + 1).padStart(2, "0")}</span>
                <span class="episode-info">
                  <span class="one-line" title={episode.name}>{episode.name}</span>
                  {#if renamePreview && episode.shortName}<span class="proposed-name">{episode.shortName}</span>{/if}
                  {#if watch?.watched || watch?.resume}
                    <span class="meta watch-state">
                      {#if watch.watched}<Check size={13} strokeWidth={2.6} aria-hidden="true" /> Watched{/if}
                      {#if watch.resume}<span class="metric">{watch.watched ? "· " : ""}Left at {clock(watch.resume)}{watch.duration ? " of " + clock(watch.duration) : ""}</span>{/if}
                    </span>
                  {/if}
                  {#if episode.detail}<span class="meta">{message(episode.detail)}</span>{/if}
                  {#if episode.renameError}<span class="meta">{episode.renameError}</span>{/if}
                  {#if episode.enhancementStatus}<span class="meta">{episode.enhancementStatus}</span>{/if}
                </span>
                <span class="episode-stage" class:running={episode.stage === "running"}>{episodeStages[episode.stage]}</span>
              </button>
              <button type="button" class="btn small pill episode-play" disabled={pending} aria-haspopup="dialog"
                aria-label={(episode.enhanced ? "Play the enhanced version of " : "Play ") + episode.name} onclick={() => showPlayer(undefined, index)}>
                <Play size={13} aria-hidden="true" /> {episode.enhanced ? "Enhanced" : "Play"}
              </button>
            </li>
          {/each}
        </ol>
      </section>
    {/if}
  </div>

  {#if reviewing && result}
    <section class="panel review-panel" aria-labelledby="subtitle-review" bind:this={reviewPanel}>
      <div class="section-head">
        <div>
          <h2 id="subtitle-review">Review translation</h2>
          <p class="meta">{chosen.size} of {cues.length} selected, {flaggedCount} flagged</p>
        </div>
        <div class="actions">
          <label class="filter"><input type="checkbox" class="check" bind:checked={onlyFlagged} /> Flagged only</label>
          <button type="button" class="btn primary pill" disabled={locked || chosen.size === 0 || !validBudget}
            onclick={() => command("recheck", { track, selected: [...chosen], budgetCents: cents, offPeakOnly })}>
            <ScanText size={16} /> Recheck selected lines
          </button>
        </div>
      </div>
      <div class="cue-list">
        {#each visibleCues as cue (cue.id)}
          <label class="cue">
            <input type="checkbox" class="check" checked={chosen.has(cue.id)} disabled={locked} onchange={(event) => toggleCue(cue.id, event.currentTarget.checked)} />
            <span class="cue-text">
              <span class="cue-meta"><span class="metric">{cue.time}</span>{#if cue.flag}<span class="flag">{cue.flag}</span>{/if}</span>
              <span class="source-line" lang={result.sourceLanguage === "russian" ? "ru" : "en"}>{cue.source}</span>
              <span lang="el">{cue.greek}</span>
            </span>
          </label>
        {:else}
          <p class="meta empty-review">No flagged lines. Turn off the filter to review other lines.</p>
        {/each}
      </div>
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

{#if playerOpen}
  <PlayerDialog selection={playerSelection} enhancement={playerEnhancement} start={playerStart} onclose={() => playerOpen = false} />
{/if}

<style>
  .translator {
    container-type: inline-size;
    width: 100%;
    max-width: 1280px;
    min-width: 0;
    margin-inline: auto;
    padding-bottom: 24px;
    color: var(--text-1);
  }
  .translator-heading { display: flex; align-items: center; gap: 14px; margin-bottom: 20px; }
  .heading-icon, .source-icon { display: grid; place-items: center; flex-shrink: 0; color: var(--accent-2); }
  .heading-icon { width: 48px; height: 48px; border-radius: var(--radius-md); background: var(--selected); }
  h1, h2, p { margin: 0; }
  h1 { font-family: var(--font-handwritten); font-size: clamp(24px, 3.2cqw, 34px); font-weight: 700; line-height: 1.14; }
  h2 { font-size: 17px; line-height: 1.25; }
  .language-pair { display: flex; align-items: center; gap: 7px; color: var(--text-2); font-size: 13px; margin-top: 3px; }
  .workspace {
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(270px, 31cqw, 340px);
    grid-template-areas: "source settings" "results settings" "queue settings";
    grid-template-rows: auto auto 1fr;
    align-items: start;
    column-gap: 16px;
  }
  .source-panel { grid-area: source; }
  .results-panel { grid-area: results; margin-top: 16px; }
  .folder-panel { grid-area: queue; margin-top: 16px; }
  .panel {
    display: grid;
    gap: 15px;
    min-width: 0;
    padding: clamp(14px, 2cqw, 21px);
    border: 1px solid var(--panel-rim);
    border-radius: var(--radius-lg);
    background: var(--bg-solid-panel);
    box-shadow: var(--panel-edge);
  }
  .section-head, .actions { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  .section-head { justify-content: space-between; gap: 10px 12px; }
  .section-head > div > .meta { margin-top: 4px; }
  .meta, small { color: var(--text-2); font-size: 13px; line-height: 1.35; }
  .metric { font-variant-numeric: tabular-nums; }
  .file-info { display: grid; gap: 3px; min-width: 0; }
  .file-info strong, label, .settings-group dt { font-size: 14px; }
  .one-line { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; min-width: 0; }
  .empty-source, .source-selection {
    min-height: 70px;
    padding: 14px;
    border-radius: var(--radius-md);
    background: var(--input-fill);
  }
  .empty-source { display: grid; align-content: center; border: 1px dashed var(--glass-border); color: var(--text-2); font-size: 14px; }
  .source-selection { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; gap: 11px; }
  .source-icon { width: 34px; height: 34px; border-radius: var(--radius-md); background: var(--surface-fill); }
  .track-row { display: grid; grid-template-columns: minmax(130px, 0.75fr) minmax(0, 1fr); align-items: center; gap: 10px; }
  .track-row label, .budget-block label { font-weight: 700; }
  .select-field { display: grid; position: relative; min-width: 0; }
  .select-field :global(.select) { min-width: 0; width: 100%; }
  .select-field :global(.select-btn) { min-height: 38px; font-size: 14px; }
  .budget {
    min-width: 0;
    min-height: 38px;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-md);
    background: var(--input-fill);
    color: var(--text-1);
    font-size: 14px;
  }
  .result-version :global(.select-btn) { min-height: 32px; font-size: 13px; }

  .output-location {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px 11px;
    padding-block: 10px 2px;
    border-top: 1px solid var(--glass-border);
  }
  .output-location > :global(svg), .result-file > :global(svg) { color: var(--text-2); }
  .task-status { display: grid; gap: 6px; min-width: 0; overflow-wrap: anywhere; }
  .task-status.working { background: var(--input-fill); border-radius: var(--radius-md); padding: 10px 12px; }
  .status-line strong { font-size: 14px; }
  .problem { color: var(--text-1); font-size: 14px; padding-left: 9px; border-left: 2px solid var(--accent-2); }
  .interrupted { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 16px; padding: 12px 14px; border: 1px solid rgb(var(--accent-rgb) / 0.35); border-radius: var(--radius-md); background: var(--input-fill); }
  .interrupted p { margin: 0; font-size: 14px; }
  .primary-actions:not(:empty) .btn { min-height: 42px; }
  .btn.pill { width: auto; min-height: 35px; height: auto; padding: 6px 12px; border-radius: 999px; line-height: 1.25; white-space: normal; }
  .btn.pill :global(svg) { flex-shrink: 0; }

  .settings-panel { grid-area: settings; gap: 13px; }
  .settings-group { min-width: 0; border-top: 1px solid var(--glass-border); padding-top: 12px; }
  .provider-summary, .key-row, .key-state { display: flex; align-items: center; gap: 7px; }
  .key-row { justify-content: space-between; flex-wrap: wrap; margin-top: 8px; gap: 7px 10px; }
  .key-state :global(svg) { flex-shrink: 0; }
  .budget-block { display: grid; gap: 6px; }
  .budget { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 5px 9px; }
  .budget input { width: 100%; min-width: 0; min-height: 26px; padding: 0; border: 0; background: transparent; box-shadow: none; color: var(--text-1); font: inherit; }
  .budget.invalid { border-color: var(--accent-2); }
  .advanced summary { display: flex; align-items: center; justify-content: space-between; gap: 9px; list-style: none; font-size: 14px; font-weight: 700; cursor: pointer; }
  .advanced summary::-webkit-details-marker { display: none; }
  .advanced[open] summary :global(svg) { transform: rotate(180deg); }
  .option-list { display: grid; gap: 12px; margin-top: 12px; }
  .option { display: flex; align-items: start; gap: 9px; cursor: pointer; }
  .option strong, .option small { display: block; }
  .check { flex: 0 0 auto; width: 17px; height: 17px; margin: 1px 0 0; accent-color: var(--btn-primary); cursor: inherit; }
  .usage { display: grid; gap: 9px; margin: 0; }
  .usage dt { font-weight: 700; }
  .usage dd { margin: 2px 0 0; }

  .result-file {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 8px 10px;
    min-height: 44px;
    padding: 7px 10px;
    border-radius: var(--radius-md);
    background: var(--input-fill);
    font-size: 14px;
  }
  .episode-list, .cue-list {
    max-height: 345px;
    overflow: auto;
    border: 1px solid var(--glass-border);
    border-radius: var(--radius-md);
    background: var(--input-fill);
  }
  .episode-list { margin: 0; padding: 0; list-style: none; scrollbar-gutter: stable; overscroll-behavior: contain; }
  .episode-list::-webkit-scrollbar { width: 10px; }
  .episode-list::-webkit-scrollbar-thumb { border-width: 2px; background-color: var(--scroll-thumb-hover); }
  .episode-selection { display: flex; justify-content: space-between; align-items: center; gap: 12px; padding: 0 12px 0 15px; }
  .episode-check { position: relative; display: flex; align-items: center; gap: 9px; min-height: 28px; color: var(--text-2); cursor: pointer; }
  .episode-list li { display: grid; grid-template-columns: 44px minmax(0, 1fr) auto; align-items: start; }
  .btn.pill.episode-play { align-self: center; min-height: 28px; margin-right: 10px; padding: 3px 10px; font-size: 12px; }
  .episode-toggle { position: relative; display: grid; place-items: center; height: 42px; cursor: pointer; }
  .batch-checkbox { position: absolute; clip-path: inset(50%); opacity: 0; pointer-events: none; }
  .batch-mark {
    display: grid;
    place-items: center;
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
    border: 1px solid var(--text-3);
    border-radius: 4px;
    background: var(--input-fill);
    color: var(--text-1);
    cursor: inherit;
  }
  .batch-checkbox:is(:checked, :indeterminate) + .batch-mark { background: var(--selected); border-color: rgb(var(--accent-soft-rgb) / 0.7); }
  .batch-checkbox:checked + .batch-mark::before { content: ""; box-sizing: border-box; width: 8px; height: 5px; border-left: 1.5px solid currentColor; border-bottom: 1.5px solid currentColor; transform: translateY(-1px) rotate(-45deg); }
  .batch-checkbox:indeterminate + .batch-mark::before { content: ""; width: 7px; height: 1.5px; background: currentColor; }
  .batch-checkbox:disabled + .batch-mark { opacity: 0.55; cursor: default; }
  .batch-checkbox:focus-visible + .batch-mark { outline: 2px solid var(--accent-2); outline-offset: 3px; }
  @media (forced-colors: active) {
    .batch-mark { border-color: ButtonText; color: ButtonText; }
  }
  .episode-list li + li, .cue + .cue { border-top: 1px solid var(--glass-border); }
  .episode-row {
    display: grid;
    grid-template-columns: 2ch minmax(0, 1fr) auto;
    gap: 7px 11px;
    width: 100%;
    min-height: 42px;
    padding: 10px 12px 10px 0;
    line-height: 22px;
    align-items: baseline;
    text-align: left;
  }
  .episode-list li.current { background: var(--selected); }
  .episode-list li:not(.current):hover, .cue:hover { background: var(--hover); }
  .episode-index, .episode-stage { font-size: 12px; color: var(--text-2); }
  .episode-info { display: grid; gap: 4px; min-width: 0; overflow-wrap: anywhere; }
  .watch-state { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
  .watch-state :global(svg) { color: rgb(var(--accent-soft-rgb)); }
  .proposed-name, .running, .flag { color: var(--accent-2); font-size: 13px; }
  .review-panel { margin-top: 16px; }
  .filter { display: flex; align-items: center; gap: 7px; cursor: pointer; padding: 5px; }
  .cue-list { max-height: 440px; }
  .cue { display: flex; align-items: flex-start; gap: 10px; padding: 11px 12px; cursor: pointer; }
  .cue-text { display: grid; gap: 4px; min-width: 0; overflow-wrap: anywhere; }
  .cue-meta { display: flex; gap: 6px 12px; flex-wrap: wrap; color: var(--text-2); font-size: 12px; }
  .source-line { color: var(--text-2); }
  .empty-review { padding: 12px; }

  .btn:focus-visible, .episode-row:focus-visible, .check:focus-visible,
  summary:focus-visible, .budget input:focus-visible {
    outline: 2px solid var(--accent-2);
    outline-offset: 3px;
  }
  .episode-row:focus-visible { outline-offset: -3px; }

  @container (max-width: 720px) {
    .workspace { grid-template-columns: minmax(0, 1fr); grid-template-areas: "source" "results" "settings" "queue"; grid-template-rows: auto; }
    .settings-panel { grid-template-columns: repeat(2, minmax(0, 1fr)); margin-top: 16px; }
    .settings-panel h2, .advanced, .usage { grid-column: 1 / -1; }
  }
  @container (max-width: 480px) {
    .settings-panel { grid-template-columns: minmax(0, 1fr); }
    .track-row { grid-template-columns: minmax(0, 1fr); gap: 5px; }
    .result-file { grid-template-columns: auto minmax(0, 1fr); }
    .result-file .result-version, .result-file > .btn { grid-column: 2; justify-self: start; }
  }
  @media (prefers-reduced-motion: reduce) {
    .task-status :global(.fill), .task-status :global(.sheen) { animation: none; transition: none; }
  }
</style>

