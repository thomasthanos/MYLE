pub(crate) mod audio;
mod awake;
pub(crate) mod burned;
mod document;
pub(crate) mod enhance;
mod episodes;
mod heard;
pub(crate) mod make;
mod media;
pub(crate) mod player;
pub(crate) mod queue;
pub(crate) mod resume;
pub(crate) mod series;
mod style;
mod translate;
pub(crate) mod watched;
mod words;
mod worker;

use std::collections::{HashMap, HashSet, VecDeque};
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
use words::Words;

/// How long a look for finished exports counts while the page polls.
const FINISHED_AGE: Duration = Duration::from_secs(3);
/// How long closing MYLE waits for a running task to stop and clean up.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum SourceLanguage {
    English,
    Russian,
    Japanese,
}

impl SourceLanguage {
    fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Russian => "Russian",
            Self::Japanese => "Japanese",
        }
    }

    fn field(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Russian => "russian",
            Self::Japanese => "japanese",
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct SubtitleTranslator(Arc<Mutex<Session>>);

struct Session {
    video: Option<Video>,
    words: Words,
    /// Where the words of videos were that had to be looked at, by their fingerprints.
    looked: HashMap<String, Words>,
    output: Option<Output>,
    enhancements: enhance::Exports,
    active: Option<watch::Sender<bool>>,
    progress: Option<Progress>,
    error: Option<String>,
    notice: Option<String>,
    spent_usd: f64,
    /// Which of the page's steps runs.
    step: Option<u8>,
    /// The last lines that were translated, in both languages.
    recent: VecDeque<[String; 2]>,
    /// What is measured to tell how long the rest takes: the work's name, since when, and from where on.
    pace: Option<(String, Instant, f64)>,
    begun: Option<Instant>,
    awake: Option<awake::Awake>,
    last_translation: Option<PassUsage>,
    last_recheck: Option<PassUsage>,
    folder: Option<queue::Folder>,
    finished_at: Option<Instant>,
    /// Whether the folder of the last time was looked for.
    reopened: bool,
    /// The enhancement that ended because MYLE did.
    interrupted: Option<resume::Enhancing>,
    /// What was being made when it was stopped, by the user or by the end of MYLE.
    unfinished: Option<resume::Making>,
    /// MYLE is closing: what stops now was not stopped by the user.
    closing: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            video: None,
            words: Words::default(),
            looked: HashMap::new(),
            output: None,
            enhancements: enhance::Exports::default(),
            active: None,
            progress: None,
            error: None,
            notice: None,
            spent_usd: 0.0,
            step: None,
            recent: VecDeque::new(),
            pace: None,
            begun: None,
            awake: None,
            last_translation: None,
            last_recheck: None,
            folder: None,
            finished_at: None,
            reopened: false,
            interrupted: None,
            unfinished: None,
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
    /// With what was checked again, or written by hand.
    reviewed: Option<Version>,
    /// The makers' own look, which can stay.
    own_look: bool,
    /// The lines as they are shown.
    styled: Option<PathBuf>,
    /// The video with a Greek track.
    carried: Option<PathBuf>,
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
    Carried,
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
            own_look: track.has_own_look(),
            styled: None,
            carried: None,
            burned: None,
        })
    }

    /// The finished translation of an episode nobody has opened in this session.
    async fn reopen(video: &Video) -> Option<Self> {
        let track = video.preferred_track(true)?;
        let format = track.format?;
        let source = media::extract(video, track, &root().ok()?).await.ok()?;
        let document = Arc::new(Document::parse(format, source).ok()?);
        let mut output = Self::published(video, track, &document)?;
        output.put_edits(video, &root().ok()?);
        // The look it had, and what was made with it.
        let styled = media::styled_path(&video.path).ok()?;
        if styled.is_file() {
            output.styled = Some(styled);
            output.find_made(video);
        }
        Some(output)
    }

    fn find_made(&mut self, video: &Video) {
        let made = |suffix| media::made_with(&video.path, suffix, self.styled.as_deref()?);
        (self.carried, self.burned) = (made(".greek"), made(".el.burned"));
    }

    fn newest(&self) -> ResultKind {
        if self.reviewed.is_some() { ResultKind::Reviewed } else { ResultKind::Original }
    }

    /// The file a version is played with: the newest one has a look.
    fn shown(&self, kind: ResultKind) -> &Path {
        let version = match kind {
            ResultKind::Original => &self.original,
            _ => self.latest(),
        };
        let newest = matches!((kind, self.newest()), (ResultKind::Original, ResultKind::Original) | (ResultKind::Reviewed, ResultKind::Reviewed));
        self.styled.as_deref().filter(|path| newest && path.is_file()).unwrap_or(&version.path)
    }

    fn latest(&self) -> &Version {
        self.reviewed.as_ref().unwrap_or(&self.original)
    }

    /// Puts in what the user wrote by hand before.
    fn put_edits(&mut self, video: &Video, root: &Path) {
        let edits = series::Edits::load(root, &video.fingerprint);
        if let Some(translation) = edits.applied(&self.document, &self.latest().translation)
            && let Ok(rendered) = self.document.render(&translation.texts)
            && let Ok(path) = media::save_subtitles(&video.path, self.document.format, true, &rendered)
        {
            self.reviewed = Some(Version { translation, path });
        }
    }

    /// Writes the lines with the look that was chosen, for the player and for videos.
    fn dress(&mut self, video: &Video, choices: &make::Choices) -> Result<PathBuf, String> {
        let text = self.document.render(&self.latest().translation.texts)?;
        let styled = style::styled(self.document.format, &text, self.own_look, &choices.look, video.size, choices.card.as_ref())?;
        let path = media::save_styled(&video.path, &styled)?;
        self.styled = Some(path.clone());
        // A video with other lines, or with another look, is not the one that is meant.
        self.find_made(video);
        Ok(path)
    }

    fn version(&self, kind: ResultKind) -> Result<&Version, String> {
        match kind {
            ResultKind::Original => Ok(&self.original),
            ResultKind::Reviewed => self
                .reviewed
                .as_ref()
                .ok_or_else(|| "No reviewed subtitles are available.".into()),
            ResultKind::Burned | ResultKind::Carried => Err("Select a subtitle version.".into()),
        }
    }

    fn path(&self, kind: ResultKind) -> Result<&Path, String> {
        match kind {
            ResultKind::Burned => self.burned.as_deref().ok_or_else(|| "This video was not made yet.".into()),
            ResultKind::Carried => self.carried.as_deref().ok_or_else(|| "This video was not made yet.".into()),
            _ => self.version(kind).map(|version| version.path.as_path()),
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
    /// About how many seconds are left of this step.
    left: Option<u64>,
    /// The connection is gone, and it is tried again.
    offline: bool,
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
            left: None,
            offline: false,
        }
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct PassUsage {
    recheck: bool,
    cached: usize,
    requests: usize,
    /// Lines that Groq did for nothing.
    free: usize,
    cost_usd: f64,
    #[serde(skip)]
    start_usd: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    video: Option<VideoView>,
    /// Where the words of the open video are.
    words: Words,
    output: Option<OutputView>,
    progress: Option<Progress>,
    error: Option<String>,
    notice: Option<String>,
    spent_usd: f64,
    step: Option<u8>,
    recent: Vec<[String; 2]>,
    last_translation: Option<PassUsage>,
    last_recheck: Option<PassUsage>,
    has_key: bool,
    /// There is a key for Groq too, or only for it.
    has_groq: bool,
    folder: Option<queue::FolderView>,
    output_folder: Option<PathBuf>,
    enhancements: enhance::Exports,
    /// How many episodes an interrupted enhancement still has to do.
    interrupted: Option<usize>,
    /// The name of what was stopped before it was done.
    unfinished: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoView {
    path: PathBuf,
    duration: f64,
    height: Option<u32>,
    tracks: Vec<Track>,
    selected: Option<u32>,
    /// There is something to listen to.
    sound: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutputView {
    track: u32,
    source_language: SourceLanguage,
    original: PathBuf,
    reviewed: Option<PathBuf>,
    carried: Option<PathBuf>,
    burned: Option<PathBuf>,
    cues: usize,
    /// It has a look of its makers, which stays unless another is wanted.
    own_look: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CueView {
    id: usize,
    time: String,
    source: String,
    greek: String,
    flag: Option<&'static str>,
    /// Written by hand.
    edited: bool,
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
                duration: video.duration,
                height: video.size.map(|size| size.height),
                tracks: video.tracks.clone(),
                sound: video.sound.is_some(),
                selected: video.preferred_track(true).map(|track| track.index),
            }),
            words: session.words,
            output: session.output.as_ref().map(|output| OutputView {
                track: output.track,
                source_language: output.source_language,
                original: output.original.path.clone(),
                reviewed: output.reviewed.as_ref().map(|version| version.path.clone()),
                carried: output.carried.clone().filter(|path| path.is_file()),
                burned: output.burned.clone().filter(|path| path.is_file()),
                cues: output.document.cues.len(),
                own_look: output.own_look,
            }),
            progress: session.active.as_ref().and(session.progress.clone()),
            error: session.error.clone(),
            notice: session.notice.clone(),
            spent_usd: session.spent_usd,
            step: session.step.filter(|_| session.active.is_some()),
            recent: if session.active.is_some() { session.recent.iter().cloned().collect() } else { Vec::new() },
            last_translation: session.last_translation,
            last_recheck: session.last_recheck,
            has_key: secrets::ai_key(ProviderId::DeepSeek).is_some(),
            has_groq: secrets::ai_key(ProviderId::Groq).is_some(),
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
            unfinished: session.unfinished.as_ref().filter(|_| session.active.is_none()).map(resume::Making::name),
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
        progress.left = session.left(&progress);
        session.progress = Some(progress);
        if let Some(spent) = spent {
            session.spent_usd = spent;
        }
    }

    /// Ends a task. What the user stopped has not gone wrong: that is only told.
    fn finish(&self, error: Option<String>) {
        let mut session = self.lock();
        session.remember_episode();
        let stopped = session.active.take().is_some_and(|sender| *sender.borrow());
        session.progress = None;
        session.step = None;
        session.pace = None;
        session.recent.clear();
        session.awake = None;
        let took = session.begun.take().map_or(Duration::ZERO, |begun| begun.elapsed());
        if stopped && error.is_some() {
            (session.notice, session.error) = (error, None);
            return;
        }
        if !session.closing {
            let name = session.folder.as_ref().map(queue::Folder::path).or_else(|| session.path()).and_then(Path::file_stem).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            awake::tell(took, &name, error.clone().map_or_else(|| Ok(session.notice.clone().unwrap_or_default()), Err));
        }
        session.error = error;
    }

    /// Keeps the last few lines that were translated, for the page to show.
    fn heard_line(&self, source: String, greek: String) {
        let mut session = self.lock();
        if session.recent.len() == 4 {
            session.recent.pop_front();
        }
        session.recent.push_back([source, greek]);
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
        self.video.as_ref().map(|video| &*video.path)
    }
}

impl Session {
    fn begin(&mut self, label: &str) -> Result<watch::Receiver<bool>, String> {
        if self.active.is_some() {
            return Err("Something is running already. Wait for it, or stop it first.".into());
        }
        let (sender, receiver) = watch::channel(false);
        self.active = Some(sender);
        self.awake = awake::Awake::new();
        self.begun = Some(Instant::now());
        self.pace = None;
        self.step = None;
        self.recent.clear();
        self.error = None;
        self.notice = None;
        self.progress = Some(Progress::new(label));
        Ok(receiver)
    }

    /// How many seconds are left of a work, by how it went so far.
    fn left(&mut self, progress: &Progress) -> Option<u64> {
        let done = progress.done / progress.total.filter(|total| *total > 0.0)?;
        match &self.pace {
            Some((label, since, from)) if *label == progress.label && done >= *from => {
                let (took, moved) = (since.elapsed().as_secs_f64(), done - from);
                (took >= 6.0 && moved > 0.004 && progress.waiting_until.is_none()).then(|| (took * (1.0 - done).max(0.0) / moved).round() as u64)
            }
            _ => {
                self.pace = Some((progress.label.clone(), Instant::now(), done));
                None
            }
        }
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

/// Whether a file is a video by its name, of a kind that can be opened.
fn known_kind(path: &Path) -> bool {
    path.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| std::iter::once("mkv").chain(burned::video::OTHER_KINDS).any(|known| kind.eq_ignore_ascii_case(known)))
}

/// A path that is a video on this PC, of a kind that can be opened.
fn local_video(path: PathBuf) -> Result<PathBuf, String> {
    if known_kind(&path) && path.is_absolute() && path.is_file() { Ok(path) } else { Err("Choose a video on this PC.".into()) }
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
    let mut stop = state.lock().begin("Looking at the video…")?;
    let leftovers = [Some(root.clone()), path.parent().map(media::output_folder)];
    let _ = tauri::async_runtime::spawn_blocking(move || {
        leftovers
            .iter()
            .flatten()
            .for_each(|folder| {
                media::sweep_scratch(folder);
                burned::pieces::sweep(folder);
            });
    })
    .await;
    let result = tokio::select! {
        biased;
        _ = stop.wait_for(|cancel| *cancel) => Err("Stopped. The video was not opened.".into()),
        result = media::probe(path) => result,
    };
    let error = match result {
        Ok(video) => {
            let spent = Ledger::load(&root, &video.fingerprint, 0).map(|ledger| ledger.usd());
            {
                let mut session = state.lock();
                session.folder = None;
                session.interrupted = None;
                session.spent_usd = spent.as_ref().copied().unwrap_or(0.0);
                session.open(video.clone());
            }
            let words = state.look_for_words(&video, stop).await;
            // What was translated before is there at once.
            let output = if media::is_translated(&video.path) { Output::reopen(&video).await } else { None };
            let mut session = state.lock();
            session.words = words;
            session.output = output;
            spent.err()
        }
        Err(message) => Some(message),
    };
    state.finish(error);
    state.find_finished(true).await;
    state.save_open_folder(&root);
    Ok(state.view())
}

struct JobOptions<'a> {
    root: &'a Path,
    choices: &'a make::Choices,
    /// Take a translation that is there already.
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
        let source = media::extract(video, track, options.root).await?;
        let document = Arc::new(Document::parse(format, source)?);
        let choices = options.choices;
        let mut ledger = Ledger::load(options.root, &video.fingerprint, choices.budget_cents)?;
        if options.resume
            && let Some(mut output) = Output::published(video, track, &document)
        {
            output.put_edits(video, options.root);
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
                    free: 0,
                    offline: false,
                },
            );
            return Ok(output);
        }
        let names = series::terms(options.root, &video.path);
        let tell = |source: String, greek: String| self.heard_line(source, greek);
        let mut translation = translate::run(
            translate::Request {
                document: &document,
                language: source_language,
                previous: None,
                selected: &[],
                root: options.root,
                ledger: &mut ledger,
                off_peak_only: choices.off_peak_only,
                groq_first: choices.groq_first,
                read: track.was_read(),
                names: &names,
                tell: Some(&tell),
            },
            |progress| self.update_translation(false, progress),
        )
        .await?;
        series::learn(options.root, &video.path, &translation.glossary);
        if choices.double_check {
            let all: Vec<usize> = (0..document.cues.len()).filter(|id| !translation.unfinished.contains(id)).collect();
            translation = translate::run(
                translate::Request {
                    document: &document,
                    language: source_language,
                    previous: Some(&translation),
                    selected: &all,
                    root: options.root,
                    ledger: &mut ledger,
                    off_peak_only: choices.off_peak_only,
                    groq_first: choices.groq_first,
                    read: track.was_read(),
                    names: &[],
                    tell: Some(&tell),
                },
                |progress| self.update_translation(true, progress),
            )
            .await?;
        }
        let rendered = document.render(&translation.texts)?;
        if let Some(previous) = previous
            && std::fs::read(&previous.original.path)
                .is_ok_and(|contents| contents == rendered.as_bytes())
        {
            return Ok(previous);
        }
        let path = media::save_subtitles(&video.path, format, false, &rendered)?;
        let mut output = Output {
            track: track.index,
            source_language,
            document,
            original: Version { translation, path },
            reviewed: None,
            own_look: track.has_own_look(),
            styled: None,
            carried: None,
            burned: None,
        };
        output.put_edits(video, options.root);
        Ok(output)
    }

    fn update_translation(&self, recheck: bool, progress: translate::Progress) {
        let label = if recheck {
            "Looking over the lines…"
        } else {
            "Translating to Greek…"
        };
        let state = Progress {
            done: progress.done as f64,
            total: Some(progress.total as f64),
            waiting_until: progress.waiting_until,
            offline: progress.offline,
            api: Some(PassUsage {
                recheck,
                cached: progress.cached,
                requests: progress.requests,
                free: progress.free,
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
    let latest = output.latest();
    let edits = state.lock().video.as_ref().and_then(|video| Some(series::Edits::load(&root().ok()?, &video.fingerprint))).unwrap_or_default();
    Ok(document
        .cues
        .iter()
        .enumerate()
        .map(|(id, cue)| {
            let translation = &latest.translation;
            let source = translation.sources.get(&id).cloned().unwrap_or_else(|| cue.original(document.format));
            let greek = cue.plain(document.format, &translation.texts[id]);
            let edited = edits.has(cue);
            let flag = if translation.unfinished.contains(&id) {
                Some("Not translated yet")
            } else if edited {
                None
            } else {
                translation.flag(output.source_language, &source, &greek, cue.seconds)
            };
            CueView {
                id,
                time: cue.time.clone(),
                source,
                greek,
                flag,
                edited,
            }
        })
        .collect())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_recheck(
    state: State<'_, SubtitleTranslator>,
    track: u32,
    mut selected: Vec<usize>,
    choices: make::Choices,
) -> Result<View, String> {
    let budget_cents = choices.budget_cents;
    check_budget(budget_cents)?;
    let root = root()?;
    selected.sort_unstable();
    selected.dedup();
    let (video, output, mut stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Choose a video first.")?;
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
            return Err("Check at least one line first.".into());
        }
        let stop = session.begin("Looking over the lines…")?;
        (video, output, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let run = async {
            video.verify().await?;
            let mut ledger = Ledger::load(&root, &video.fingerprint, budget_cents)?;
            let read = video.tracks.iter().any(|track| track.index == output.track && track.was_read());
            translate::run(
                translate::Request {
                    document: &output.document,
                    language: output.source_language,
                    previous: Some(&output.original.translation),
                    selected: &selected,
                    root: &root,
                    ledger: &mut ledger,
                    off_peak_only: choices.off_peak_only,
                    groq_first: choices.groq_first,
                    read,
                    names: &[],
                    tell: None,
                },
                |progress| job.update_translation(true, progress),
            )
            .await
        };
        let reviewed = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => Err("Stopped. The lines that were checked are kept.".into()),
            result = run => result,
        };
        let error = reviewed
            .and_then(|mut translation| {
                let latest = output.latest();
                let edits = series::Edits::load(&root, &video.fingerprint);
                for (id, text) in latest.translation.texts.iter().enumerate() {
                    // What the user wrote stays, whatever a service thinks of it.
                    if translation.texts[id] == output.original.translation.texts[id] || edits.has(&output.document.cues[id]) {
                        translation.texts[id].clone_from(text);
                    }
                }
                if translation.texts == latest.translation.texts && latest.path.is_file() {
                    job.lock().notice = Some("Looked over. Nothing had to be changed.".into());
                    return Ok(());
                }
                let rendered = output.document.render(&translation.texts)?;
                let path =
                    media::save_subtitles(&video.path, output.document.format, true, &rendered)?;
                if let Some(output) = job.lock().output.as_mut() {
                    output.reviewed = Some(Version { translation, path });
                    output.dress(&video, &choices)?;
                }
                Ok(())
            })
            .err();
        job.finish_translation(&root, &video, budget_cents, error);
    });
    Ok(state.view())
}

/// Makes a video with the Greek subtitles that are there: as a track, or in the picture.
#[tauri::command(async)]
pub(crate) fn subtitle_translator_export(state: State<'_, SubtitleTranslator>, made: make::Made, choices: make::Choices) -> Result<View, String> {
    let root = root()?;
    let (video, mut output, stop) = {
        let mut session = state.lock();
        let video = session.video.clone().ok_or("Choose a video first.")?;
        let output = session.output.clone().ok_or("Translate it first.")?;
        let stop = session.begin("Getting ready…")?;
        session.step = Some(make::VIDEO);
        (video, output, stop)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let result = job.export(&video, &mut output, &choices, made, &root, stop).await;
        job.finish(result.err());
    });
    Ok(state.view())
}

/// Gives the subtitles that are there another look: those of the open video, or of `all` the episodes.
#[tauri::command(async)]
pub(crate) fn subtitle_translator_dress(state: State<'_, SubtitleTranslator>, choices: make::Choices, all: bool) -> Result<View, String> {
    let (episodes, mut stop) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("Something is running already. Wait for it, or stop it first.".into());
        }
        let video = session.video.clone();
        if let Some((video, output)) = video.zip(session.output.as_mut()) {
            output.dress(&video, &choices)?;
        }
        session.remember_episode();
        let open = session.path().map(Path::to_owned);
        let episodes: Vec<PathBuf> = session.folder.as_ref().map(queue::Folder::translated).unwrap_or_default().into_iter().filter(|path| all && open.as_ref() != Some(path)).collect();
        if episodes.is_empty() {
            drop(session);
            return Ok(state.view());
        }
        (episodes, session.begin(DRESSING)?)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let total = episodes.len();
        let run = async {
            for (done, path) in episodes.into_iter().enumerate() {
                job.progress(Progress { done: done as f64, total: Some(total as f64), ..Progress::new(DRESSING) }, None);
                dress_file(&path, &choices).await?;
            }
            Ok(())
        };
        let result = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => Err("Stopped. Some episodes have the new look already.".into()),
            result = run => result,
        };
        job.finish(result.err());
    });
    Ok(state.view())
}

const DRESSING: &str = "Giving the subtitles their look…";

/// The same for an episode that is not open, from its newest file.
async fn dress_file(path: &Path, choices: &make::Choices) -> Result<(), String> {
    let Some(plain) = player::subtitles::plain(path) else { return Ok(()) };
    let video = media::probe(path.to_owned()).await?;
    let format = if plain.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("srt")) { document::Format::Srt } else { document::Format::Ass };
    let own = video.preferred_track(true).is_none_or(Track::has_own_look);
    let styled = style::styled(format, &media::read_text(&plain)?, own, &choices.look, video.size, choices.card.as_ref())?;
    media::save_styled(path, &styled).map(|_| ())
}

/// Takes a line as the user wrote it. An empty one goes back to what was translated.
#[tauri::command(async)]
pub(crate) fn subtitle_translator_edit(state: State<'_, SubtitleTranslator>, id: usize, text: String, choices: make::Choices) -> Result<(), String> {
    let root = root()?;
    let mut session = state.lock();
    if session.active.is_some() {
        return Err("Something is running already. Wait for it, or stop it first.".into());
    }
    let video = session.video.clone().ok_or("Choose a video first.")?;
    let output = session.output.as_mut().ok_or("Translate it first.")?;
    let document = output.document.clone();
    let cue = document.cues.get(id).ok_or("This line is not there any more.")?;
    let mut translation = output.latest().translation.clone();
    let own = if text.trim().is_empty() {
        None
    } else {
        Some(cue.format_plain(document.format, text.trim()).filter(|text| cue.restore(document.format, text).is_ok()).ok_or("A line cannot have { } < > or \\ in it.")?)
    };
    let mut edits = series::Edits::load(&root, &video.fingerprint);
    edits.set(cue, own.clone());
    edits.save(&root, &video.fingerprint)?;
    translation.texts[id] = own.unwrap_or_else(|| output.original.translation.texts[id].clone());
    translation.unfinished.remove(&id);
    let rendered = document.render(&translation.texts)?;
    let path = match &output.reviewed {
        // It is this file that is being worked on.
        Some(reviewed) => {
            crate::game_saves::atomic::write(&reviewed.path, rendered.as_bytes())?;
            reviewed.path.clone()
        }
        None => media::save_subtitles(&video.path, document.format, true, &rendered)?,
    };
    output.reviewed = Some(Version { translation, path });
    output.dress(&video, &choices)?;
    session.remember_episode();
    Ok(())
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
        .ok_or("Choose a video or a folder first.")?;
    std::fs::create_dir_all(&folder)
        .map_err(|error| format!("Couldn't create the output folder. {error}"))?;
    tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|error| error.to_string())
}
