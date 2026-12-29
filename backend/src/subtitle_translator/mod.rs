pub(crate) mod audio;
pub(crate) mod burned;
mod document;
pub(crate) mod enhance;
mod episodes;
mod media;
pub(crate) mod player;
pub(crate) mod queue;
pub(crate) mod resume;
mod translate;
pub(crate) mod watched;
mod worker;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use crate::github_releases::{ai::ProviderId, secrets};
use document::Document;
use media::{Track, Video};
use translate::{Ledger, Translation};

const DEFAULT_BUDGET: u32 = 5;
/// How long a look for finished exports counts while the page polls.
const FINISHED_AGE: Duration = Duration::from_secs(3);
/// How long closing MYLE waits for a running task to stop and clean up.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum SourceLanguage {
    English,
    Russian,
}

impl SourceLanguage {
    fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Russian",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Russian => "russian",
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct SubtitleTranslator(Arc<Mutex<Session>>);

struct Session {
    video: Option<Video>,
    /// A video that has no subtitles the translator can use, only some in its picture.
    picture: Option<PathBuf>,
    output: Option<Output>,
    enhancements: enhance::Exports,
    active: Option<watch::Sender<bool>>,
    progress: Option<Progress>,
    error: Option<String>,
    notice: Option<String>,
    spent_usd: f64,
    budget_cents: u32,
    off_peak_only: bool,
    russian_fallback: bool,
    last_translation: Option<PassUsage>,
    last_recheck: Option<PassUsage>,
    folder: Option<queue::Folder>,
    finished_at: Option<Instant>,
    /// Whether the folder of the last time was looked for.
    reopened: bool,
    /// The enhancement that ended because MYLE did.
    interrupted: Option<resume::Enhancing>,
    /// MYLE is closing: what stops now was not stopped by the user.
    closing: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            video: None,
            picture: None,
            output: None,
            enhancements: enhance::Exports::default(),
            active: None,
            progress: None,
            error: None,
            notice: None,
            spent_usd: 0.0,
            budget_cents: DEFAULT_BUDGET,
            off_peak_only: false,
            russian_fallback: true,
            last_translation: None,
            last_recheck: None,
            folder: None,
            finished_at: None,
            reopened: false,
            interrupted: None,
            closing: false,
        }
    }
}

#[derive(Clone)]
struct Output {
    track: u32,
    source_language: SourceLanguage,
    document: Arc<Document>,
    original: Version,
    reviewed: Option<Version>,
    burned: Option<PathBuf>,
}

#[derive(Clone)]
struct Version {
    translation: Translation,
    path: PathBuf,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ResultKind {
    Original,
    Reviewed,
    Burned,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Encoding {
    Auto,
    Cpu,
}

impl Output {
    /// The translation MYLE saved for this track before, read back from its file.
    fn published(video: &Video, track: &Track, document: &Arc<Document>) -> Option<Self> {
        let (path, translation) = media::published_subtitle_paths(&video.path, document.format)
            .find_map(|path| {
                let translation = translate::restore_published(document, &path)?;
                Some((path, translation))
            })?;
        Some(Self {
            track: track.index,
            source_language: track.source_language().unwrap_or(SourceLanguage::English),
            document: document.clone(),
            original: Version { translation, path },
            reviewed: None,
            burned: None,
        })
    }

    /// The finished translation of an episode nobody has opened in this session.
    async fn reopen(video: &Video) -> Option<Self> {
        let track = video.preferred_track(true)?;
        let format = track.format?;
        let source = media::extract(video, track.index, format).await.ok()?;
        let document = Arc::new(Document::parse(format, source).ok()?);
        Self::published(video, track, &document)
    }

    fn version(&self, kind: ResultKind) -> Result<&Version, String> {
        match kind {
            ResultKind::Original => Ok(&self.original),
            ResultKind::Reviewed => self
                .reviewed
                .as_ref()
                .ok_or_else(|| "No reviewed subtitles are available.".into()),
            ResultKind::Burned => Err("Select a subtitle version.".into()),
        }
    }

    fn path(&self, kind: ResultKind) -> Result<&Path, String> {
        if matches!(kind, ResultKind::Burned) {
            self.burned
                .as_deref()
                .ok_or_else(|| "No burned video is available.".into())
        } else {
            self.version(kind).map(|version| version.path.as_path())
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    label: String,
    done: f64,
    total: Option<f64>,
    cancelling: bool,
    waiting_until: Option<u64>,
    api: Option<PassUsage>,
}

impl Progress {
    fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            done: 0.0,
            total: None,
            cancelling: false,
            waiting_until: None,
            api: None,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct PassUsage {
    recheck: bool,
    cached: usize,
    requests: usize,
    cost_usd: f64,
    #[serde(skip)]
    start_usd: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    video: Option<VideoView>,
    /// Chosen, and not a video the translator can use before its picture was read.
    picture: Option<PathBuf>,
    output: Option<OutputView>,
    progress: Option<Progress>,
    error: Option<String>,
    notice: Option<String>,
    budget_cents: u32,
    spent_usd: f64,
    off_peak_only: bool,
    russian_fallback: bool,
    last_translation: Option<PassUsage>,
    last_recheck: Option<PassUsage>,
    has_key: bool,
    folder: Option<queue::FolderView>,
    output_folder: Option<PathBuf>,
    enhancements: enhance::Exports,
    /// How many episodes an interrupted enhancement still has to do.
    interrupted: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoView {
    path: PathBuf,
    tracks: Vec<Track>,
    selected: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputView {
    track: u32,
    source_language: SourceLanguage,
    original: PathBuf,
    reviewed: Option<PathBuf>,
    burned: Option<PathBuf>,
    cues: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CueView {
    id: usize,
    time: String,
    source: String,
    greek: String,
    flag: Option<&'static str>,
}

impl SubtitleTranslator {
    fn lock(&self) -> std::sync::MutexGuard<'_, Session> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn view(&self) -> View {
        let session = self.lock();
        View {
            video: session.video.as_ref().map(|video| VideoView {
                path: video.path.clone(),
                tracks: video.tracks.clone(),
                selected: video.preferred_track(true).map(|track| track.index),
            }),
            picture: session.picture.clone(),
            output: session.output.as_ref().map(|output| OutputView {
                track: output.track,
                source_language: output.source_language,
                original: output.original.path.clone(),
                reviewed: output.reviewed.as_ref().map(|version| version.path.clone()),
                burned: output.burned.clone(),
                cues: output.document.cues.len(),
            }),
            progress: session.active.as_ref().and(session.progress.clone()),
            error: session.error.clone(),
            notice: session.notice.clone(),
            budget_cents: session.budget_cents,
            spent_usd: session.spent_usd,
            off_peak_only: session.off_peak_only,
            russian_fallback: session.russian_fallback,
            last_translation: session.last_translation,
            last_recheck: session.last_recheck,
            has_key: secrets::ai_key(ProviderId::DeepSeek).is_some(),
            folder: session.folder.as_ref().map(queue::Folder::view),
            output_folder: session.output_folder(),
            enhancements: session.enhancements.clone(),
            interrupted: session
                .interrupted
                .as_ref()
                .filter(|_| session.active.is_none())
                .zip(session.folder.as_ref())
                .map(|(run, folder)| folder.not_enhanced(&run.episodes).len())
                .filter(|&left| left > 0),
        }
    }

    /// Looks on the disk for finished enhancements and translations of what is
    /// open, at most every few seconds unless `now`. The disk is read without
    /// the lock.
    async fn find_finished(&self, now: bool) {
        let (folder, videos) = {
            let mut session = self.lock();
            if !now && session.finished_at.is_some_and(|at| at.elapsed() < FINISHED_AGE) {
                return;
            }
            session.finished_at = Some(Instant::now());
            let videos = session
                .folder
                .as_ref()
                .map(|folder| folder.playback().0)
                .unwrap_or_default();
            (session.open_folder(), videos)
        };
        let Some(folder) = folder else {
            return;
        };
        let read = folder.clone();
        let found = tauri::async_runtime::spawn_blocking(move || {
            let translated: HashSet<PathBuf> = videos
                .into_iter()
                .filter(|video| media::is_translated(video))
                .collect();
            (episodes::Enhanced::find(&read), translated)
        })
        .await;
        let mut session = self.lock();
        if let Ok((enhanced, translated)) = found
            && session.open_folder().as_ref() == Some(&folder)
        {
            session.set_finished(&enhanced, &translated);
        }
    }

    /// Stops a running task as MYLE closes; `wait` gives it a moment to end its
    /// FFmpeg or Video2X process and delete its working files.
    pub(crate) fn shutdown(&self, wait: bool) {
        {
            let mut session = self.lock();
            session.closing = true;
            let Some(active) = &session.active else {
                return;
            };
            let _ = active.send(true);
        }
        if !wait {
            return;
        }
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        while self.lock().active.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What runs and must not be cut short, for the question before MYLE closes.
    pub(crate) fn work(&self) -> Option<String> {
        self.lock().active.as_ref().map(|_| "AI Subtitle Translator".into())
    }

    fn progress(&self, mut progress: Progress, spent: Option<f64>) {
        let mut session = self.lock();
        progress.cancelling = session
            .active
            .as_ref()
            .is_some_and(|sender| *sender.borrow());
        session.progress = Some(progress);
        if let Some(spent) = spent {
            session.spent_usd = spent;
        }
    }

    fn finish(&self, error: Option<String>) {
        let mut session = self.lock();
        session.remember_episode();
        session.active = None;
        session.progress = None;
        session.error = error;
    }
}

impl Session {
    fn output_folder(&self) -> Option<PathBuf> {
        self.folder
            .as_ref()
            .map(queue::Folder::path)
            .or_else(|| self.path().and_then(Path::parent))
            .map(media::output_folder)
    }

    /// The one video that is open.
    fn path(&self) -> Option<&Path> {
        self.video.as_ref().map(|video| &*video.path).or(self.picture.as_deref())
    }
}

impl Session {
    fn begin(&mut self, label: &str) -> Result<watch::Receiver<bool>, String> {
        if self.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        let (sender, receiver) = watch::channel(false);
        self.active = Some(sender);
        self.error = None;
        self.notice = None;
        self.progress = Some(Progress::new(label));
        Ok(receiver)
    }
}

fn root() -> Result<PathBuf, String> {
    crate::storage::local_item("subtitle-translator")
}

fn check_budget(cents: u32) -> Result<(), String> {
    if cents > 10000 {
        return Err("Enter a budget from $0 through $100.".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_status(
    state: State<'_, SubtitleTranslator>,
) -> Result<View, String> {
    state.reopen(&root()?).await;
    // The page asks once more when a task ends: that answer must be current.
    let idle = state.lock().active.is_none();
    state.find_finished(idle).await;
    Ok(state.view())
}

/// A path that is a video on this PC, of a kind that can be opened.
fn local_video(path: PathBuf) -> Result<PathBuf, String> {
    let known = path.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| {
        std::iter::once("mkv").chain(burned::video::OTHER_KINDS).any(|known| kind.eq_ignore_ascii_case(known))
    });
    if known && path.is_absolute() && path.is_file() { Ok(path) } else { Err("Choose a video on this PC.".into()) }
}

/// Asks for a video and only says which: the page opens it in the player, in the translator or in both.
#[tauri::command]
pub(crate) async fn subtitle_translator_choose_video(app: AppHandle) -> Result<Option<PathBuf>, String> {
    let path = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a video")
            .add_filter("Video", &[&["mkv"][..], &burned::video::OTHER_KINDS].concat())
            .blocking_pick_file()
    })
    .await
    .map_err(|error| error.to_string())?;
    path.map(|path| path.into_path().map_err(|error| error.to_string())).transpose()
}

#[tauri::command]
pub(crate) async fn subtitle_translator_import(
    state: State<'_, SubtitleTranslator>,
    path: PathBuf,
) -> Result<View, String> {
    let path = local_video(path)?;
    let root = root()?;
    let (mut stop, budget) = {
        let mut session = state.lock();
        (session.begin("Inspecting the video…")?, session.budget_cents)
    };
    let leftovers = [Some(root.clone()), path.parent().map(media::output_folder)];
    let _ = tauri::async_runtime::spawn_blocking(move || {
        leftovers
            .iter()
            .flatten()
            .for_each(|folder| media::sweep_scratch(folder));
    })
    .await;
    let mkv = path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mkv"));
    let result = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => Err("Import cancelled.".into()),
        // Only an MKV can hold subtitles for the translator; others are taken for what is in their picture.
        result = async { if mkv { media::probe(path).await.map(Ok) } else { media::has_picture(&path).await.map(|()| Err(path)) } } => result,
    };
    let error = match result {
        Ok(Err(path)) => {
            let mut session = state.lock();
            session.folder = None;
            session.interrupted = None;
            session.video = None;
            session.picture = Some(path);
            session.output = None;
            session.enhancements = enhance::Exports::default();
            session.last_translation = None;
            session.last_recheck = None;
            None
        }
        Ok(Ok(video)) => {
            let spent = Ledger::load(&root, &video.fingerprint, budget).map(|ledger| ledger.usd());
            let mut session = state.lock();
            session.folder = None;
            session.interrupted = None;
            session.picture = None;
            session.video = Some(video);
            session.output = None;
            session.enhancements = enhance::Exports::default();
            session.last_translation = None;
            session.last_recheck = None;
            session.spent_usd = spent.as_ref().copied().unwrap_or(0.0);
            spent.err()
        }
        Err(message) => Some(message),
    };
    state.finish(error);
    state.find_finished(true).await;
    state.save_open_folder(&root);
    Ok(state.view())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_translate(
    state: State<'_, SubtitleTranslator>,
    track: u32,
    budget_cents: u32,
    off_peak_only: Option<bool>,
    agreed: bool,
) -> Result<View, String> {
    check_budget(budget_cents)?;
    let off_peak_only = off_peak_only.unwrap_or(false);
    let root = root()?;
    let (video, track, previous, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Import a video first.")?;
        video.spoken.check(agreed)?;
        let track = video
            .tracks
            .iter()
            .find(|item| item.index == track && item.format.is_some())
            .cloned()
            .ok_or("Select an ASS or SubRip subtitle track.")?;
        let previous = session
            .output
            .as_ref()
            .filter(|output| output.track == track.index)
            .cloned();
        let stop = session.begin("Extracting subtitles…")?;
        session.budget_cents = budget_cents;
        session.off_peak_only = off_peak_only;
        (video, track, previous, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let options = JobOptions {
            root: &root,
            budget: budget_cents,
            off_peak_only,
            resume: false,
        };
        let run = job.translate_episode(&video, &track, previous, &options);
        let translated = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => Err("Translation cancelled. Completed batches are available in the cache.".into()),
            result = run => result,
        };
        let error = translated
            .map(|output| job.lock().output = Some(output))
            .err();
        job.finish_translation(&root, &video, budget_cents, error);
    });
    Ok(state.view())
}

struct JobOptions<'a> {
    root: &'a Path,
    budget: u32,
    off_peak_only: bool,
    resume: bool,
}

impl SubtitleTranslator {
    async fn translate_episode(
        &self,
        video: &Video,
        track: &Track,
        previous: Option<Output>,
        options: &JobOptions<'_>,
    ) -> Result<Output, String> {
        let format = track
            .format
            .ok_or("Select an ASS or SubRip subtitle track.")?;
        let source_language = track.source_language().unwrap_or(SourceLanguage::English);
        let source = media::extract(video, track.index, format).await?;
        let document = Arc::new(Document::parse(format, source)?);
        let mut ledger = Ledger::load(options.root, &video.fingerprint, options.budget)?;
        if options.resume
            && let Some(output) = Output::published(video, track, &document)
        {
            let total = document.cues.len();
            self.update_translation(
                false,
                translate::Progress {
                    done: total,
                    total,
                    cached: total,
                    requests: 0,
                    spent: ledger.usd(),
                    pass_start: ledger.usd(),
                    waiting_until: None,
                },
            );
            return Ok(output);
        }
        let translation = translate::run(
            translate::Request {
                document: &document,
                language: source_language,
                previous: None,
                selected: &[],
                root: options.root,
                ledger: &mut ledger,
                off_peak_only: options.off_peak_only,
            },
            |progress| self.update_translation(false, progress),
        )
        .await?;
        let rendered = document.render(&translation.texts)?;
        if let Some(previous) = previous
            && std::fs::read(&previous.original.path)
                .is_ok_and(|contents| contents == rendered.as_bytes())
        {
            return Ok(previous);
        }
        let path = media::save_subtitles(&video.path, format, false, &rendered)?;
        Ok(Output {
            track: track.index,
            source_language,
            document,
            original: Version { translation, path },
            reviewed: None,
            burned: None,
        })
    }

    fn update_translation(&self, recheck: bool, progress: translate::Progress) {
        let label = if recheck {
            "Rechecking subtitles"
        } else {
            "Translating to Greek"
        };
        let state = Progress {
            done: progress.done as f64,
            total: Some(progress.total as f64),
            waiting_until: progress.waiting_until,
            api: Some(PassUsage {
                recheck,
                cached: progress.cached,
                requests: progress.requests,
                cost_usd: (progress.spent - progress.pass_start).max(0.0),
                start_usd: progress.pass_start,
            }),
            ..Progress::new(label)
        };
        self.progress(state, Some(progress.spent));
    }

    fn record_usage(&self, root: &Path, video: &Video, budget: u32) {
        let mut session = self.lock();
        if let Ok(ledger) = Ledger::load(root, &video.fingerprint, budget) {
            session.spent_usd = ledger.usd();
        }
        if let Some(mut usage) = session.progress.as_ref().and_then(|progress| progress.api) {
            usage.cost_usd = (session.spent_usd - usage.start_usd).max(0.0);
            if usage.recheck {
                session.last_recheck = Some(usage);
            } else {
                session.last_translation = Some(usage);
            }
        }
    }

    fn finish_translation(&self, root: &Path, video: &Video, budget: u32, error: Option<String>) {
        self.record_usage(root, video, budget);
        self.finish(error);
    }
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_cues(
    state: State<'_, SubtitleTranslator>,
    track: u32,
) -> Result<Vec<CueView>, String> {
    let output = state
        .lock()
        .output
        .clone()
        .filter(|output| output.track == track)
        .ok_or("Translate the selected track first.")?;
    let document = &output.document;
    let latest = output.reviewed.as_ref().unwrap_or(&output.original);
    Ok(document
        .cues
        .iter()
        .enumerate()
        .map(|(id, cue)| {
            let source = cue.original(document.format);
            let greek = cue.plain(document.format, &latest.translation.texts[id]);
            let flag =
                latest
                    .translation
                    .flag(output.source_language, &source, &greek, cue.seconds);
            CueView {
                id,
                time: cue.time.clone(),
                source,
                greek,
                flag,
            }
        })
        .collect())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_recheck(
    state: State<'_, SubtitleTranslator>,
    track: u32,
    mut selected: Vec<usize>,
    budget_cents: u32,
    off_peak_only: Option<bool>,
) -> Result<View, String> {
    check_budget(budget_cents)?;
    let off_peak_only = off_peak_only.unwrap_or(false);
    let root = root()?;
    selected.sort_unstable();
    selected.dedup();
    let (video, output, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Import a video first.")?;
        let output = session
            .output
            .clone()
            .filter(|output| output.track == track)
            .ok_or("Translate the selected track first.")?;
        if selected.is_empty()
            || selected
                .last()
                .is_some_and(|id| *id >= output.document.cues.len())
        {
            return Err("Select at least one valid subtitle cue.".into());
        }
        let stop = session.begin("Checking selected subtitles…")?;
        session.budget_cents = budget_cents;
        session.off_peak_only = off_peak_only;
        (video, output, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let run = async {
            video.verify().await?;
            let mut ledger = Ledger::load(&root, &video.fingerprint, budget_cents)?;
            translate::run(
                translate::Request {
                    document: &output.document,
                    language: output.source_language,
                    previous: Some(&output.original.translation),
                    selected: &selected,
                    root: &root,
                    ledger: &mut ledger,
                    off_peak_only,
                },
                |progress| job.update_translation(true, progress),
            )
            .await
        };
        let reviewed = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => Err("Recheck cancelled. Completed batches are available in the cache.".into()),
            result = run => result,
        };
        let error = reviewed
            .and_then(|mut translation| {
                let latest = output.reviewed.as_ref().unwrap_or(&output.original);
                for (id, text) in latest.translation.texts.iter().enumerate() {
                    if translation.texts[id] == output.original.translation.texts[id] {
                        translation.texts[id].clone_from(text);
                    }
                }
                if translation.texts == latest.translation.texts && latest.path.is_file() {
                    job.lock().notice = Some("Recheck completed. No changes were needed.".into());
                    return Ok(());
                }
                let rendered = output.document.render(&translation.texts)?;
                let path =
                    media::save_subtitles(&video.path, output.document.format, true, &rendered)?;
                if let Some(output) = job.lock().output.as_mut() {
                    output.reviewed = Some(Version { translation, path });
                }
                Ok(())
            })
            .err();
        job.finish_translation(&root, &video, budget_cents, error);
    });
    Ok(state.view())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_burn(
    state: State<'_, SubtitleTranslator>,
    track: u32,
    version: ResultKind,
    encoding: Encoding,
) -> Result<View, String> {
    let root = root()?;
    let (video, path, format, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Import a video first.")?;
        let output = session
            .output
            .as_ref()
            .filter(|output| output.track == track)
            .ok_or("Translate the selected track first.")?;
        let format = output.document.format;
        let path = output.version(version)?.path.clone();
        let stop = session.begin("Preparing burn-in…")?;
        (video, path, format, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let result = media::burn(
            &video,
            &path,
            format,
            encoding,
            &root,
            &mut stop,
            |encoder, done| {
                job.progress(
                    Progress {
                        done,
                        total: (video.duration > 0.0).then_some(video.duration),
                        ..Progress::new(format!("Burning subtitles · {encoder}"))
                    },
                    None,
                );
            },
        )
        .await;
        let error = match result {
            Ok(path) => {
                if let Some(output) = job.lock().output.as_mut() {
                    output.burned = Some(path);
                }
                None
            }
            Err(message) => Some(message),
        };
        job.finish(error);
    });
    Ok(state.view())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_cancel(state: State<'_, SubtitleTranslator>) -> View {
    {
        let mut session = state.lock();
        if let Some(active) = &session.active {
            let _ = active.send(true);
            if let Some(progress) = &mut session.progress {
                progress.cancelling = true;
            }
        }
    }
    state.view()
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_show_file(
    state: State<'_, SubtitleTranslator>,
    track: u32,
    version: ResultKind,
) -> Result<(), String> {
    let path = state
        .lock()
        .output
        .as_ref()
        .filter(|output| output.track == track)
        .ok_or("Translate the selected track first.")?
        .path(version)?
        .to_path_buf();
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_open_output(
    state: State<'_, SubtitleTranslator>,
) -> Result<(), String> {
    let folder = state
        .lock()
        .output_folder()
        .ok_or("Import a video or folder first.")?;
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("Couldn't create the output folder. {error}"))?;
    tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|error| error.to_string())
}
