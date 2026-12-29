<script lang="ts">
  /* Makes a video, or the episodes of a folder, Greek with one button. What each step does is chosen beside it, and seldom-used things are under More settings. */
  import { invoke, isTauri } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { onMount, tick } from "svelte";
  import { fade } from "svelte/transition";
  import Captions from "@lucide/svelte/icons/captions";
  import Ear from "@lucide/svelte/icons/ear";
  import Film from "@lucide/svelte/icons/film";
  import Folder from "@lucide/svelte/icons/folder";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Languages from "@lucide/svelte/icons/languages";
  import Play from "@lucide/svelte/icons/play";
  import ScanText from "@lucide/svelte/icons/scan-text";
  import SlidersHorizontal from "@lucide/svelte/icons/sliders-horizontal";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import X from "@lucide/svelte/icons/x";
  import Banner from "../../../lib/components/Banner.svelte";
  import PageHeader from "../../../lib/components/PageHeader.svelte";
  import Tabs from "../../../lib/components/Tabs.svelte";
  import { confirm } from "../../../lib/confirm.svelte";
  import { errorMessage } from "../../../lib/errors";
  import { formatClock, formatDuration } from "../../../lib/format";
  import { nav } from "../../../lib/nav.svelte";
  import { readJson, writeJson } from "../../../lib/storage";
  import SettingsDialog from "../github-releases/SettingsDialog.svelte";
  import type { AiView } from "../github-releases/api";
  import BurnedDialog, { type BurnedOptions } from "./BurnedDialog.svelte";
  import EnhanceDialog, { type EnhancementKind, type EnhancementOptions } from "./EnhanceDialog.svelte";
  import Episodes from "./Episodes.svelte";
  import LookDialog from "./LookDialog.svelte";
  import LookPicker from "./LookPicker.svelte";
  import MoreSettings from "./MoreSettings.svelte";
  import NamesDialog from "./NamesDialog.svelte";
  import PlayerDialog, { type PlayerSelection, type PlayerStart } from "./PlayerDialog.svelte";
  import Review from "./Review.svelte";
  import Steps from "./Steps.svelte";
  import StillPicture from "./StillPicture.svelte";
  import { dropFinished, enhanceQueue, unfinished } from "./episode-queue";
  import { asked, canRemove, costNote, dollars, filename, found, higherLimit, KEPT_KEY, nameOf, plural, problemOf, restored, steps, trackOf, withoutKind, type Choices, type Cost, type Cue, type Look, type Made, type PassUsage, type Version, type View } from "./model";
  import { spokenQuestion, type SpokenVideo } from "./spoken";
  import { bringEarlierProgress, nextEpisode, WATCH_EVENT, watchApi, type Watch } from "./watched";

  /** The line on the picture. */
  const SAMPLE = "Έτσι θα φαίνονται οι υπότιτλοι!";
  const localTime = new Intl.DateTimeFormat("en-GB", { timeStyle: "short" });
  const VIDEOS = /\.(mkv|mp4|m4v|mov|webm|avi|ts|m2ts|mpg|mpeg|wmv|flv|ogv)$/i;

  let view = $state<View>();
  let kept = $state(restored(readJson<unknown>(KEPT_KEY, null)));
  /** The track the user chose instead of the one that fits best. */
  let picked = $state<number | null>(null);
  let pending = $state(false);
  let importing = $state(false);
  let error = $state("");
  /** What was put away with its cross. */
  let dismissed = $state("");
  let cues = $state<Cue[]>([]);
  let reviewing = $state(false);
  let results = $state<HTMLElement>();
  let included = $state(new Set<number>());
  let watches = $state<Watch[]>([]);
  let watchReads = 0;
  let still = $state<string | null>(null);
  let drawing = $state(false);
  let cost = $state<Cost | null>(null);
  let dropping = $state(false);
  let open = $state<"look" | "names" | "keys" | "enhance" | "burned" | null>(null);
  let player = $state<{ selection: PlayerSelection | null; enhancement: EnhancementKind | null; start: PlayerStart; file: string | null } | null>(null);
  let enhancementSelection = $state<number[] | null>(null);
  /** What the last button started, to try it again. */
  let last = $state.raw<(() => void) | null>(null);

  const choices = $derived<Choices>(asked($state.snapshot(kept)));
  const active = $derived(view?.progress ?? null);
  const locked = $derived(!view || pending || !!active);
  const source = $derived(view?.video ?? null);
  const folder = $derived(view?.folder ?? null);
  const track = $derived(trackOf(view, picked));
  const result = $derived(view?.output && (!track || view.output.track === track.index) ? view.output : null);
  const sourcePath = $derived(folder?.path ?? source?.path);
  const title = $derived(source ? nameOf(source.path) : folder ? filename(folder.path) : "");
  const facts = $derived(source
    ? [source.duration ? formatDuration(source.duration) : "", source.height ? `${source.height}p` : "", folder ? filename(folder.path) : ""].filter(Boolean).join(" · ")
    : folder ? plural(folder.episodes.length, "episode") : "");
  const doneCount = $derived(folder?.episodes.filter((episode) => episode.stage === "done").length ?? 0);
  const left = $derived(folder ? [...included].filter((index) => folder.episodes[index]?.stage !== "done").sort((a, b) => a - b) : []);
  const running = $derived(folder?.episodes.findIndex((episode) => episode.stage === "running") ?? -1);
  /** Episodes without words in the file or in the picture, and those that went wrong. */
  const silent = $derived(folder?.episodes.flatMap((episode, index) => (episode.stage === "skipped" && episode.detail?.startsWith("No subtitles in the file") ? [index] : [])) ?? []);
  const failed = $derived(folder?.episodes.flatMap((episode, index) => (episode.stage === "failed" ? [index] : [])) ?? []);
  const sentence = $derived(source ? found(view, track) : folder ? (doneCount === folder.episodes.length ? "All of them have Greek subtitles." : `${doneCount || "None"} of them ${doneCount === 1 ? "has" : "have"} Greek subtitles so far.`) : "");
  const noKey = $derived(!!view && !view.hasKey && !view.hasGroq);
  const costs = $derived(result ? "" : folder && !source ? `At most ${dollars(kept.budgetCents / 100)} each` : costNote(cost, kept, { hasKey: !!view?.hasKey, hasGroq: !!view?.hasGroq }));
  const stepList = $derived(view ? steps(view, choices, track, costs) : []);
  const unheard = $derived(!folder && !track && view?.words === "nowhere");
  /** What the chosen result still needs, now that the lines are there. */
  const toMake = $derived(result && kept.result !== "file" && !(kept.result === "track" ? result.carried : result.burned) ? kept.result : null);
  const tooLow = $derived(!!cost && !result && !folder && !!view?.hasKey && kept.budgetCents > 0 && cost.limit * 100 > kept.budgetCents);
  const saying = $derived(error || view?.error || "");
  const problem = $derived(saying && saying !== dismissed ? problemOf(saying) : null);
  const flagged = $derived(cues.filter((cue) => cue.flag).length);
  const usage = $derived([active?.api?.recheck === false ? active.api : view?.lastTranslation, active?.api?.recheck === true ? active.api : view?.lastRecheck].filter((pass): pass is PassUsage => !!pass));
  const enhancedCount = $derived(folder?.episodes.filter((episode) => episode.enhanced).length ?? 0);
  /** The checked episodes an enhancement would take, and those it leaves out as enhanced already. */
  const toEnhance = $derived(enhanceQueue(folder?.episodes ?? [], included));
  const enhanceLabel = $derived(toEnhance.length < included.size ? `Enhance remaining (${toEnhance.length})`
    : toEnhance.length && toEnhance.every((index) => folder?.episodes[index]?.enhanced) ? "Enhance again" : "Enhance checked");
  const enhancementQueue = $derived(enhancementSelection && !active ? enhanceQueue(folder?.episodes ?? [], enhancementSelection) : enhancementSelection);
  /** One text, so that looking again at the same episodes does not read their progress again. */
  const watchPaths = $derived((folder ? folder.episodes.map((episode) => folder.path.replace(/[\\/]+$/, "") + "\\" + episode.name) : source ? [source.path] : []).join("\n"));
  const next = $derived(nextEpisode(watches));
  const goOn = $derived(next === null ? "" : `Continue${folder ? " " + withoutKind(folder.episodes[next]?.shortName ?? folder.episodes[next]?.name ?? "") : ""}${watches[next]?.resume ? " at " + formatClock(watches[next].resume / 1000) : ""}`);
  const status = $derived(!view ? (error ? "Not checked" : "Checking the keys…") : view.hasGroq && view.hasKey ? "Groq and DeepSeek are ready" : view.hasKey ? "DeepSeek is ready" : view.hasGroq ? "Groq is ready" : "It needs a key");
  const RESULTS: { id: Made; label: string; title: string }[] = [
    { id: "track", label: "Greek track", title: "A video whose Greek subtitles can be turned off. The picture is not touched." },
    { id: "burned", label: "Burned in", title: "A video that always shows them, for televisions and phones. Its picture is made again." },
    { id: "file", label: "File only", title: "Only the subtitle file. The player in MYLE uses it with your video." },
  ];

  function apply(now: View) {
    if (now.folder?.path !== view?.folder?.path || now.folder?.episodes.length !== view?.folder?.episodes.length) included = unfinished(now.folder?.episodes ?? []);
    else included = dropFinished(included, view?.folder?.episodes ?? [], now.folder?.episodes ?? []);
    if (now.video?.path !== view?.video?.path) {
      picked = null;
      reviewing = false;
      cues = [];
      if (open === "burned") open = null;
    }
    if (!now.output) reviewing = false;
    view = now;
  }

  /** What is chosen is kept for the next time. */
  let first = true;
  $effect(() => {
    const value = $state.snapshot(kept);
    if (first) first = false;
    else writeJson(KEPT_KEY, value);
  });

  $effect(() => void readWatched(watchPaths));
  async function readWatched(paths: string) {
    const read = ++watchReads;
    try {
      const list = paths ? (await watchApi.list(paths.split("\n"))).episodes : [];
      if (read === watchReads) watches = list;
    } catch { if (read === watchReads) watches = []; }
  }

  // A picture of the video with the look as it is chosen now.
  /** Over English that stays in the picture. */
  const shownLook = $derived<Look>({ ...kept.look, height: Math.max(kept.look.height, !kept.remove && canRemove(view, track) && view?.words !== "nowhere" && (track || view?.words === "picture") ? 18 : 0) });
  const pictured = $derived(sourcePath ? JSON.stringify([source?.path ?? sourcePath, shownLook]) : "");
  let drawn = 0;
  $effect(() => {
    if (!pictured) {
      still = null;
      return;
    }
    const mine = ++drawn, look = $state.snapshot(shownLook);
    const timer = setTimeout(async () => {
      drawing = true;
      try {
        const picture = await invoke<string | null>("subtitle_translator_still", { look, line: SAMPLE });
        if (mine === drawn) still = picture;
      } catch { if (mine === drawn) still = null; }
      if (mine === drawn) drawing = false;
    }, still ? 220 : 0);
    return () => clearTimeout(timer);
  });

  // What the translation of the open video costs, told before it is started.
  const priced = $derived(source && !active && !result && !importing ? `${source.path}|${track?.index ?? ""}` : "");
  let pricing = 0;
  $effect(() => {
    if (!priced) return;
    const mine = ++pricing;
    cost = null;
    void invoke<Cost | null>("subtitle_translator_cost", { track: track?.index ?? null }).then((answer) => { if (mine === pricing) cost = answer; }, () => {});
  });

  /** Asks for the page's state again, after the first answer did not come. */
  let askAgain: (() => void) | null = null;
  onMount(() => {
    let alive = true, polling = false;
    askAgain = () => { error = ""; void refresh(true); };
    async function refresh(initial = false) {
      if (polling || (!initial && (pending || !view?.progress))) return;
      polling = true;
      try {
        const now = await invoke<View>("subtitle_translator_status");
        if (!alive || (!initial && pending)) return;
        const finished = !!view?.progress && !now.progress;
        apply(now);
        if (finished) await ended(now);
      } catch (failure) {
        if (alive) error = errorMessage(failure);
      } finally { polling = false; }
    }
    void refresh(true);
    const timer = setInterval(() => void refresh(), 450);
    const changes = listen(WATCH_EVENT, () => { if (alive) void readWatched(watchPaths); });
    const drops = isTauri() ? getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (!alive || player) return;
      if (payload.type === "enter") dropping = !locked && payload.paths.length > 0;
      else if (payload.type === "leave") dropping = false;
      else if (payload.type === "drop") {
        if (dropping) void openPath(payload.paths[0]);
        dropping = false;
      }
    }) : null;
    const otherPcs = () => void watchApi.refresh().catch(() => {});
    void bringEarlierProgress().then(otherPcs);
    window.addEventListener("focus", otherPcs);
    return () => {
      alive = false;
      clearInterval(timer);
      clearTimeout(dressing);
      window.removeEventListener("focus", otherPcs);
      for (const stop of [changes, drops]) void stop?.then((stop) => stop()).catch(() => {});
    };
  });

  /** A run is over: the lines are there to look over. */
  async function ended(now: View) {
    if (!now.output || now.error) return;
    await loadCues();
  }

  async function action(run: () => Promise<void>) {
    pending = true;
    error = dismissed = "";
    try { await run(); }
    catch (failure) { error = errorMessage(failure); }
    finally { pending = false; }
  }

  const command = (name: string, args?: Record<string, unknown>) => action(async () => apply(await invoke<View>(`subtitle_translator_${name}`, args)));

  /** Opens a video or a folder that was dropped or chosen. */
  function openPath(path: string) {
    return action(async () => {
      importing = VIDEOS.test(path);
      try { apply(await invoke<View>(importing ? "subtitle_translator_import" : "subtitle_translator_import_folder", { path })); }
      finally { importing = false; }
    });
  }

  function chooseVideo() {
    return action(async () => {
      const path = await invoke<string | null>("subtitle_translator_choose_video");
      if (path) queueMicrotask(() => void openPath(path));
    });
  }

  const chooseFolder = () => command("import_folder", { path: null });

  /** Asks for a video and plays it at once. The page opens it as well when nothing runs, without being waited for. */
  async function watchVideo() {
    let path: string | null = null;
    await action(async () => { path = await invoke<string | null>("subtitle_translator_choose_video"); });
    if (!path) return;
    showPlayer(undefined, null, path);
    if (!view?.progress) void openPath(path);
  }

  /**
   * Starts `run` for Japanese videos, and for English ones if the user agrees.
   * The backend checks each video again, and skips those in other languages.
   */
  async function ifSpokenFits(selected: number[] | null, run: (agreed: boolean) => Promise<void>) {
    let agreed: boolean | null = null;
    await action(async () => {
      const { refusal, question } = spokenQuestion(await invoke<SpokenVideo[]>("subtitle_translator_spoken", { selected }));
      if (refusal) throw refusal;
      if (!question) agreed = false;
      else if (await confirm(question)) agreed = true;
    });
    if (agreed !== null) await run(agreed);
  }

  /** Everything that is left to do, for the open video or for the episodes in `selected`. */
  function make(selected: number[] | null, extra: Partial<Choices> = {}) {
    last = () => void make(selected, extra);
    if (noKey) {
      open = "keys";
      return;
    }
    return ifSpokenFits(selected, (agreed) => {
      reviewing = false;
      return command("make", { choices: { ...choices, ...extra }, track: selected ? null : picked, selected, agreed });
    });
  }

  function exportAs(made: Made) {
    last = () => void exportAs(made);
    return command("export", { made, choices });
  }

  /** The limit goes up to what is needed, and it goes on from where it stopped. */
  function raise() {
    kept.budgetCents = higherLimit(kept.budgetCents, cost);
    void make(folder ? left : null);
  }

  let dressing: ReturnType<typeof setTimeout> | undefined;
  function setLook(look: Look) {
    kept.look = look;
    clearTimeout(dressing);
    if (!result) return;
    // The lines that are there wear it too, once it is settled.
    dressing = setTimeout(() => {
      if (!locked) void command("dress", { choices, all: false });
    }, 600);
  }

  async function loadCues() {
    const of = view?.output?.track;
    if (of === undefined) return;
    try {
      const lines = await invoke<Cue[]>("subtitle_translator_cues", { track: of });
      if (view?.output?.track === of) cues = lines;
    } catch (failure) { error = errorMessage(failure); }
  }

  async function toggleReview() {
    if (reviewing) {
      reviewing = false;
      return;
    }
    await loadCues();
    reviewing = cues.length > 0;
    await tick();
    results?.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  function again(ids: number[]) {
    last = () => void again(ids);
    return command("recheck", { track: result?.track, selected: ids, choices });
  }

  /** A line in the user's own words. */
  async function edit(id: number, text: string): Promise<boolean> {
    let taken = false;
    await action(async () => {
      await invoke("subtitle_translator_edit", { id, text, choices });
      taken = true;
      apply(await invoke<View>("subtitle_translator_status"));
    });
    if (taken) await loadCues();
    return taken;
  }

  function openEnhance(selected: number[] | null) {
    enhancementSelection = selected;
    open = "enhance";
  }

  function startEnhancement(options: EnhancementOptions) {
    const selected = enhancementQueue ? [...enhancementQueue] : null;
    return ifSpokenFits(selected, (agreed) => {
      enhancementSelection = selected;
      return command("enhance", { options: { ...options, agreed }, selected });
    });
  }

  function readPicture(options: BurnedOptions) {
    return command("burned", { options });
  }

  async function renameFolder() {
    if (await confirm({ title: "Rename episodes?", message: "Apply the names shown in the preview to the source videos and their matching subtitles and exports. Episodes with a name conflict will be skipped.", confirmLabel: "Rename episodes", cancelLabel: "Cancel" })) await command("rename_folder");
  }

  function keysChanged(settings: AiView) {
    const ready = (id: string) => settings.providers.some((provider) => provider.id === id && provider.ready);
    if (view) [view.hasKey, view.hasGroq] = [ready("deepseek"), ready("groq")];
  }

  async function closeKeys() {
    open = null;
    try {
      const now = await invoke<View>("subtitle_translator_status");
      if (view) [view.hasKey, view.hasGroq] = [now.hasKey, now.hasGroq];
    } catch (failure) { error = errorMessage(failure); }
  }

  function showPlayer(kind?: Version, start: PlayerStart = null, file: string | null = null) {
    open = null;
    player = { selection: kind && result ? { track: result.track, version: kind } : null, enhancement: null, start, file };
  }

  /** What was made, as it was wanted: the new video if there is one, or the user's own with the subtitle file. */
  function playResult() {
    if (!result) return;
    if (kept.result === "burned" && result.burned) return showPlayer("burned");
    if (result.carried) return showPlayer("carried");
    if (result.burned) return showPlayer("burned");
    showPlayer(result.reviewed ? "reviewed" : "original");
  }

  function openEnhancement(kind: EnhancementKind) {
    if (kind === "video" && folder?.selected != null) return showPlayer(undefined, folder.selected);
    open = null;
    player = { selection: null, enhancement: kind, start: null, file: null };
  }

  const showFile = (version: Version) => action(() => invoke<void>("subtitle_translator_show_file", { track: result?.track, version }));
  const FIXES = { key: "API keys", limit: "", again: "Try again", choose: "Choose another", apps: "Open Install & Update Apps" };
  function fix() {
    switch (problem?.fix) {
      case "key": open = "keys"; break;
      case "limit": raise(); break;
      case "choose": void chooseVideo(); break;
      case "apps": nav.go("install-apps"); break;
      default: if (view) last?.(); else askAgain?.();
    }
  }
  const main = $derived.by((): { label: string; run: () => void; icon: typeof Play } | null => {
    if (folder && left.length) return { label: left.length === folder.episodes.length ? "Make them all Greek" : left.length === 1 ? "Make 1 episode Greek" : `Make ${left.length} episodes Greek`, run: () => void make(left), icon: Languages };
    // The lines are there, and the picture is wanted another way than it is.
    if (result && !folder && stepList[1]?.state === "next") return { label: "Make it again like this", run: () => void make(null), icon: Languages };
    if (result) return toMake ? { label: toMake === "track" ? "Make the video with a Greek track" : "Burn them into the video", run: () => void exportAs(toMake), icon: Film } : { label: "Play it in Greek", run: playResult, icon: Play };
    if (folder && !source) return null;
    if (unheard) return source?.sound ? { label: "Listen to it", run: () => void make(folder?.selected != null ? [folder.selected] : null, { listen: true }), icon: Ear } : null;
    if (folder) return null;
    return { label: "Make it Greek", run: () => void make(null), icon: Languages };
  });
</script>

{#snippet pick()}
  <button type="button" class="btn small" disabled={locked} onclick={chooseVideo}><Film size={13} /> Another video</button>
  <button type="button" class="btn small" disabled={locked} onclick={chooseFolder}><Folder size={13} /> Another folder</button>
{/snippet}

<PageHeader title="AI Subtitle Translator" subtitle="Greek subtitles for a video or a whole folder, from its English, Russian or Japanese ones, from its picture, or from what is said.">
  <span class="page-status"><span class="light" class:on={view && !noKey} class:off={noKey}></span>{status}</span>
  <button type="button" class="btn" disabled={!view || pending} aria-haspopup="dialog" onclick={() => (open = "keys")}><KeyRound size={14} /> API keys</button>
</PageHeader>

<div class="translator" lang="en">
  {#if view?.unfinished}
    <Banner title={`“${nameOf(view.unfinished)}” is not finished`}>
      {view.notice ?? "What is done is kept, and it goes on from there."}
      {#snippet actions()}
        <button type="button" class="btn small" disabled={locked} onclick={() => command("forget")}>Forget it</button>
        <button type="button" class="btn small primary" disabled={locked} onclick={() => { last = () => void command("continue"); void command("continue"); }}><Play size={13} /> Continue</button>
      {/snippet}
    </Banner>
  {:else if view?.notice && !active}
    <Banner tone={/^(Finished|Preview ready|Enhance|Read )/.test(view.notice) ? "good" : "info"}>{view.notice}
      {#snippet actions()}{#if view?.enhancements.preview && view.notice?.startsWith("Preview ready")}<button type="button" class="btn small" onclick={() => openEnhancement("preview")}><Play size={13} /> Watch it</button>{/if}{/snippet}
    </Banner>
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
    <Banner tone={problem.fix === "limit" || problem.fix === null ? "warn" : "bad"} title={problem.title} ondismiss={() => (dismissed = saying)}>{problem.text}
      {#snippet actions()}{#if problem.fix && (problem.fix !== "again" || last || !view)}<button type="button" class="btn small" disabled={pending || !!active} onclick={fix}>{problem.fix === "limit" ? `Raise it to ${dollars(higherLimit(kept.budgetCents, cost) / 100)} and go on` : FIXES[problem.fix]}</button>{/if}{/snippet}
    </Banner>
  {/if}

  {#if !sourcePath && !importing}
    <section class="card surface welcome" class:dropping aria-label="Choose what to make Greek">
      <span class="big" aria-hidden="true"><Captions size={34} strokeWidth={1.6} /></span>
      <h2>{dropping ? "Let it go here" : "Drop a video or a folder here"}</h2>
      <p>MYLE finds its subtitles, as text or in the picture, and makes them Greek. Your own file is never changed.</p>
      <div class="actions">
        <button type="button" class="btn primary large" disabled={locked} onclick={chooseVideo}><Film size={16} /> Choose a video</button>
        <button type="button" class="btn large" disabled={locked} onclick={chooseFolder}><Folder size={16} /> Choose a folder</button>
        <button type="button" class="btn large" disabled={pending} aria-haspopup="dialog" onclick={watchVideo}><Play size={16} /> Just watch a video</button>
      </div>
    </section>
  {:else}
    <section class="card surface stage" aria-label="What is made Greek">
      <div class="top">
        <StillPicture picture={still} loading={drawing || importing}>
          {#if sourcePath}<button type="button" class="watch" disabled={pending} aria-label="Just watch it" aria-haspopup="dialog" onclick={() => showPlayer(undefined, enhancedCount ? "enhanced" : "continue")}><span><Play size={24} fill="currentColor" /></span></button>{/if}
        </StillPicture>
        <div class="about">
          <div class="name">
            <h2 title={source?.path ?? sourcePath}>{title || "Looking at the video…"}</h2>
            {#if facts}<p class="facts">{facts}</p>{/if}
          </div>
          {#if active}
            <div class="live" aria-live="polite">
              <p><strong>{active.cancelling ? "Stopping…" : active.label}</strong>{#if folder && running >= 0} <span>{running + 1} of {folder.episodes.length}: {withoutKind(folder.episodes[running].name)}</span>{/if}</p>
              {#if active.offline}<p>No connection. It tries again by itself for a few minutes.</p>{:else if active.waitingUntil}<p>It goes on at {localTime.format(active.waitingUntil * 1000)}. Keep MYLE open.</p>{/if}
              {#if view?.recent.length}
                <ul>
                  {#each view.recent.slice(-3) as [from, greek], at (from + at)}<li in:fade={{ duration: 160 }}><small>{from}</small><span lang="el">{greek}</span></li>{/each}
                </ul>
              {/if}
            </div>
          {:else if sentence}
            <p class="sentence">{sentence}</p>
          {/if}
          <div class="actions">
            {#if active}
              <button type="button" class="btn danger large" disabled={pending || active.cancelling} onclick={() => command("cancel")}><X size={16} /> {active.cancelling ? "Stopping…" : "Cancel"}</button>
            {:else if main}
              {@const Icon = main.icon}
              <button type="button" class="btn primary large" disabled={locked} onclick={main.run}><Icon size={17} /> {main.label}</button>
              {#if folder?.selected != null && source && !result && left.length > 1}<button type="button" class="btn large" disabled={locked} onclick={() => make([folder.selected!])}><Languages size={16} /> Only this one</button>{/if}
            {/if}
            <button type="button" class="btn large" disabled={pending || !sourcePath} aria-haspopup="dialog" onclick={() => showPlayer(undefined, "continue")}><Play size={16} /> {goOn || "Just watch"}</button>
          </div>
          {#if !active}
            <div class="switches">
              <label class="option">
                <span><strong>Take the old subtitles out</strong><small>{!canRemove(view, track) ? "This one has none in its picture." : "Paints what is behind them. About as long as the video itself."}</small></span>
                <input type="checkbox" class="switch" bind:checked={kept.remove} disabled={locked} />
              </label>
              <label class="option">
                <span><strong>Clean the picture</strong><small>Smooths blocks and sharpens lines. Off, the picture stays exactly as it is.</small></span>
                <input type="checkbox" class="switch" bind:checked={kept.clean} disabled={locked} />
              </label>
              {#if source && ((kept.remove && canRemove(view, track)) || kept.clean)}<button type="button" class="link" disabled={locked} aria-haspopup="dialog" onclick={() => (open = "burned")}>Try it on 15 seconds first</button>{/if}
            </div>
          {/if}
        </div>
      </div>

      <Steps steps={stepList} />
      {#if tooLow && !active}
        <Banner tone="warn">This one may need up to {dollars(cost!.limit)}, and your limit is {dollars(kept.budgetCents / 100)}.
          {#snippet actions()}<button type="button" class="btn small" onclick={() => (kept.budgetCents = higherLimit(kept.budgetCents, cost))}>Raise it to {dollars(higherLimit(kept.budgetCents, cost) / 100)}</button>{/snippet}
        </Banner>
      {/if}
      {#if silent.length && !active}
        <Banner title={`${plural(silent.length, "episode")} without subtitles`}>None in the file and none in the picture. MYLE can listen to what is said, on this PC, and translate that.
          {#snippet actions()}<button type="button" class="btn small" disabled={locked} onclick={() => make(silent, { listen: true })}><Ear size={13} /> Listen to {silent.length === 1 ? "it" : "them"}</button>{/snippet}
        </Banner>
      {/if}
      {#if failed.length && !active && !problem}
        <Banner tone="warn" title={`${plural(failed.length, "episode")} did not work`}>The list says why. What is done of {failed.length === 1 ? "it" : "them"} is kept.
          {#snippet actions()}<button type="button" class="btn small" disabled={locked} onclick={() => make(failed)}>Try again</button>{/snippet}
        </Banner>
      {/if}

      <div class="ways">
        <div class="way">
          <div class="label"><strong>Style</strong><button type="button" class="link" aria-haspopup="dialog" onclick={() => (open = "look")}><SlidersHorizontal size={12} /> Colour, size and place</button></div>
          <LookPicker look={kept.look} onpick={setLook} />
        </div>
        <div class="way">
          <div class="label"><strong>Result</strong></div>
          <Tabs label="Result" tabs={RESULTS} value={kept.result} disabled={locked} onchange={(made) => (kept.result = made)} />
          <small>{RESULTS.find((made) => made.id === kept.result)?.title}</small>
        </div>
      </div>

      <div class="foot">
        {#if view?.outputFolder}<button type="button" class="link" title={view.outputFolder} disabled={pending} onclick={() => action(() => invoke<void>("subtitle_translator_open_output"))}><Folder size={13} /> Open the folder of the results</button>{/if}
        <span class="space"></span>
        {#if source}<button type="button" class="btn small" disabled={locked} aria-haspopup="dialog" onclick={() => openEnhance(null)}><Sparkles size={13} /> Enhance the picture</button>{/if}
        {@render pick()}
      </div>
    </section>
  {/if}

  {#if result && !active}
    <section class="card surface" aria-labelledby="subtitle-results" bind:this={results}>
      <div class="ready">
        <h2 class="section-title" id="subtitle-results">Greek subtitles <small>{plural(result.cues, "line")}{flagged ? `, ${flagged} may be wrong` : ""}</small></h2>
        <button type="button" class="btn" disabled={locked} aria-haspopup="dialog" onclick={playResult}><Play size={15} /> Play</button>
        <button type="button" class="btn" disabled={locked} aria-expanded={reviewing} onclick={toggleReview}><ScanText size={15} /> {reviewing ? "Close the review" : "Review the lines"}</button>
        <button type="button" class="btn" disabled={locked} onclick={() => showFile(result.reviewed ? "reviewed" : "original")}><Folder size={15} /> Show the file</button>
      </div>
      {#each [["carried", result.carried, "with a Greek track"], ["burned", result.burned, "Greek in the picture"]] as const as [kind, path, about] (kind)}
        {#if path}
          <div class="row">
            <Film size={16} aria-hidden="true" />
            <span class="file" title={path}>{filename(path)} <small>{about}</small></span>
            <button type="button" class="btn small" disabled={locked} onclick={() => showFile(kind)}>Show the file</button>
            <button type="button" class="btn small" disabled={locked} aria-haspopup="dialog" onclick={() => showPlayer(kind)}><Play size={13} /> Play</button>
          </div>
        {/if}
      {/each}
      {#if reviewing}<Review {cues} language={result.sourceLanguage} {locked} onagain={again} onedit={edit} />{/if}
    </section>
  {/if}
  {#if view?.enhancements.video && !active}
    <section class="card surface">
      <div class="row">
        <Sparkles size={16} aria-hidden="true" />
        <span class="file" title={view.enhancements.video}>{filename(view.enhancements.video)} <small>enhanced</small></span>
        <button type="button" class="btn small" disabled={pending} onclick={() => openEnhancement("video")}><Play size={13} /> Play</button>
      </div>
    </section>
  {/if}

  {#if folder}
    <Episodes {folder} {watches} bind:included {locked} running={!!active} {pending} {enhanceLabel} onpick={(index) => command("pick_episode", { index })} onplay={(index) => showPlayer(undefined, index)} onenhance={() => openEnhance([...included])} onrename={renameFolder} />
  {/if}

  <section class="card surface more" aria-label="More settings">
    <MoreSettings bind:kept tracks={source?.tracks ?? []} track={track?.index ?? null} folder={!!folder} {locked} spent={view?.spentUsd ?? 0} {usage} hasGroq={!!view?.hasGroq} named={!!sourcePath} ontrack={(index) => (picked = index)} onnames={() => (open = "names")} />
  </section>

  {#if dropping && sourcePath}<div class="drop" transition:fade={{ duration: 120 }} aria-hidden="true"><Captions size={34} strokeWidth={1.6} /><strong>Let it go to open it</strong></div>{/if}
</div>

{#if open === "keys"}
  <SettingsDialog section="ai" aiOnly onAiChange={keysChanged} onclose={closeKeys} />
{:else if open === "look"}
  <LookDialog look={kept.look} picture={still} loading={drawing} finished={doneCount} {locked} onchange={setLook} onall={() => { open = null; void command("dress", { choices, all: true }); }} onclose={() => (open = null)} />
{:else if open === "names"}
  <NamesDialog onclose={() => (open = null)} />
{:else if open === "enhance" && (source || enhancementSelection)}
  <EnhanceDialog name={enhancementQueue ? plural(enhancementQueue.length, "episode") : filename(source?.path ?? "")}
    selected={enhancementQueue} skipped={(enhancementSelection?.length ?? 0) - (enhancementQueue?.length ?? 0)} folder={view?.outputFolder ?? null}
    progress={active} {pending} error={problem?.text ?? ""} files={view?.enhancements ?? { preview: null, video: null }} ready={enhancedCount}
    notice={enhancementSelection ? view?.notice ?? null : null}
    onrun={startEnhancement} oncancel={() => command("cancel")}
    onopen={openEnhancement} onwatch={(preferEnhanced) => showPlayer(undefined, preferEnhanced ? "enhanced" : "continue")}
    onclose={() => (open = null)} />
{:else if open === "burned" && source}
  <BurnedDialog name={filename(source.path)} folder={view?.outputFolder ?? null} progress={active} {pending} error={problem?.text ?? ""} notice={view?.notice ?? null} read={!track} remove={kept.remove && !track} clean={kept.clean}
    preview={!!view?.enhancements.preview} onrun={readPicture} oncancel={() => command("cancel")} onopen={() => openEnhancement("preview")} onclose={() => (open = null)} />
{/if}

{#if player}
  <PlayerDialog selection={player.selection} enhancement={player.enhancement} start={player.start} file={player.file} onclose={() => (player = null)} />
{/if}

<style>
  .light { width: 8px; height: 8px; border-radius: 50%; background: var(--idle); }

  .light.on { background: var(--ok); }

  .light.off { background: var(--warn); }

  .translator { position: relative; display: grid; gap: 12px; container-type: inline-size; }

  .card { display: grid; gap: 14px; min-width: 0; padding: 16px; }

  .card.more { padding: 8px 10px; }

  .btn.large { height: 42px; padding: 0 18px; font-size: var(--fs-lg); }

  .actions { display: flex; flex-wrap: wrap; gap: 8px; }

  .actions .btn { max-width: 100%; overflow: hidden; }

  /* Nothing is open yet */
  .welcome { justify-items: center; align-content: center; min-height: 380px; padding: 36px 24px; border-style: dashed; border-color: var(--frame-line); text-align: center; transition: border-color var(--dur-fast), background var(--dur-fast); }

  .welcome.dropping { border-color: var(--accent); }

  .big { display: grid; place-items: center; width: 76px; height: 76px; border-radius: 22px; background: var(--tile-fill); box-shadow: var(--tile-shadow); color: var(--text-2); }

  .welcome h2 { font-size: var(--fs-2xl); }

  .welcome p { max-width: 52ch; color: var(--text-3); font-size: var(--fs-md); text-wrap: balance; }

  .welcome .actions { justify-content: center; margin-top: 6px; }

  /* The video */
  .top { display: grid; grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr); align-items: center; gap: 22px; }

  .watch { display: grid; place-items: center; width: 100%; height: 100%; color: #fff; }

  .watch span { display: grid; place-items: center; width: 60px; height: 60px; padding-left: 3px; border-radius: 50%; background: rgb(0 0 0 / 0.5); opacity: 0; transition: opacity var(--dur-med), scale var(--dur-med) var(--ease-out); scale: 0.9; }

  .watch:is(:hover, :focus-visible) span { opacity: 1; scale: 1; }

  .about { display: grid; gap: 14px; min-width: 0; }

  .name { min-width: 0; }

  .name h2 { display: -webkit-box; overflow: hidden; font-size: var(--fs-2xl); line-height: 1.25; overflow-wrap: anywhere; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }

  .facts { margin-top: 3px; overflow: hidden; color: var(--text-3); font-size: var(--fs-sm); text-overflow: ellipsis; white-space: nowrap; }

  .sentence { color: var(--text-2); font-size: var(--fs-lg); text-wrap: pretty; }

  .live { display: grid; gap: 8px; min-width: 0; font-size: var(--fs-md); }

  .live p { color: var(--text-3); }

  .live strong { color: var(--text-1); }

  .live ul { display: grid; gap: 7px; margin: 0; padding: 11px 13px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); list-style: none; }

  .live li { display: grid; min-width: 0; }

  .live li > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .live li:last-child span { font-weight: 700; }

  small { color: var(--text-3); font-size: var(--fs-sm); }

  .switches { display: grid; gap: 11px; padding-top: 14px; border-top: 1px solid var(--line); }

  .option { display: flex; align-items: center; justify-content: space-between; gap: 16px; }

  .option strong,
  .option small { display: block; }

  .option strong { font-size: var(--fs-md); }

  .link { justify-self: start; font-size: var(--fs-sm); }

  /* Style and result */
  .ways { display: grid; grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr); gap: 14px 22px; }

  .way { display: grid; align-content: start; gap: 8px; min-width: 0; }

  .label { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; font-size: var(--fs-md); }

  .foot { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding-top: 12px; border-top: 1px solid var(--line); }

  .space { flex: 1; }

  /* What came of it */
  .ready { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .ready .section-title { flex: 1 1 220px; margin: 0; }

  .row { display: flex; align-items: center; gap: 11px; min-width: 0; min-height: 44px; padding: 7px 8px 7px 14px; border-radius: var(--radius-sm); background: var(--well); box-shadow: var(--sunk); font-size: var(--fs-md); }

  .row > :global(svg) { flex: none; color: var(--text-3); }

  .file { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

  .file small { margin-left: 8px; }

  .drop { position: absolute; inset: 0; z-index: 5; display: grid; place-content: center; justify-items: center; gap: 10px; border: 2px dashed var(--accent); border-radius: var(--radius-md); background: color-mix(in srgb, var(--bg-0) 82%, transparent); font-size: var(--fs-xl); }

  /* On a wide window the picture stops growing. */
  @container (min-width: 1240px) {
    .top,
    .ways { grid-template-columns: 640px minmax(0, 1fr); gap: 26px; }
  }

  @container (max-width: 760px) {
    .top,
    .ways { grid-template-columns: minmax(0, 1fr); }
  }
</style>
