use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::watch;

use super::{
    JobOptions, Ledger, Output, PassUsage, Progress, Session, SubtitleTranslator, Video, View,
    check_budget, episodes, media, root,
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Stage {
    Pending,
    Running,
    Done,
    Skipped,
    Failed,
}

struct Episode {
    path: PathBuf,
    stage: Stage,
    /// A finished translation is on the disk, also of an earlier session.
    translated: bool,
    detail: Option<String>,
    rename_error: Option<String>,
    video: Option<Video>,
    output: Option<Output>,
    enhancements: super::enhance::Exports,
    enhancement_status: Option<String>,
    spent: f64,
    translation: Option<PassUsage>,
    recheck: Option<PassUsage>,
}

impl Episode {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            stage: Stage::Pending,
            translated: false,
            detail: None,
            rename_error: None,
            video: None,
            output: None,
            enhancements: super::enhance::Exports::default(),
            enhancement_status: None,
            spent: 0.0,
            translation: None,
            recheck: None,
        }
    }

    /// Nothing is queued for an episode that was translated before.
    fn stage(&self) -> Stage {
        if self.stage == Stage::Pending && self.translated {
            Stage::Done
        } else {
            self.stage
        }
    }

    fn rename(&mut self, to: PathBuf, moves: &[(PathBuf, PathBuf)]) {
        self.path = to.clone();
        if let Some(video) = &mut self.video {
            video.path = to;
        }
        if let Some(output) = &mut self.output {
            let remap = |path: &mut PathBuf| {
                if let Some((_, new)) = moves.iter().find(|(old, _)| old == path) {
                    path.clone_from(new);
                }
            };
            remap(&mut output.original.path);
            if let Some(reviewed) = &mut output.reviewed {
                remap(&mut reviewed.path);
            }
            if let Some(burned) = &mut output.burned {
                remap(burned);
            }
        }
        self.enhancements.rename(moves);
    }
}

pub(super) struct Folder {
    path: PathBuf,
    episodes: Vec<Episode>,
    selected: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FolderView {
    path: PathBuf,
    selected: Option<usize>,
    episodes: Vec<EpisodeView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EpisodeView {
    name: String,
    short_name: Option<String>,
    stage: Stage,
    detail: Option<String>,
    rename_error: Option<String>,
    enhancement_status: Option<String>,
    /// A finished enhancement of this episode is on the disk.
    enhanced: bool,
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl Folder {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub fn view(&self) -> FolderView {
        FolderView {
            path: self.path.clone(),
            selected: self.selected,
            episodes: self
                .episodes
                .iter()
                .map(|episode| EpisodeView {
                    name: display_name(&episode.path),
                    short_name: episodes::short_path(&episode.path)
                        .as_deref()
                        .map(display_name),
                    stage: episode.stage(),
                    detail: episode.detail.clone(),
                    rename_error: episode.rename_error.clone(),
                    enhancement_status: episode.enhancement_status.clone(),
                    enhanced: episode.enhancements.video.is_some(),
                })
                .collect(),
        }
    }

    fn focused(&mut self) -> Option<&mut Episode> {
        self.selected.and_then(|index| self.episodes.get_mut(index))
    }

    pub(super) fn playback(&self) -> (Vec<PathBuf>, usize) {
        (
            self.episodes
                .iter()
                .map(|episode| episode.path.clone())
                .collect(),
            self.selected.unwrap_or(0),
        )
    }

    /// Which of the episodes called `names` have no finished enhancement.
    pub(super) fn not_enhanced(&self, names: &[String]) -> Vec<usize> {
        self.episodes
            .iter()
            .enumerate()
            .filter(|(_, episode)| episode.enhancements.video.is_none())
            .filter(|(_, episode)| names.contains(&display_name(&episode.path)))
            .map(|(index, _)| index)
            .collect()
    }

    pub(super) fn names(&self, indices: &[usize]) -> Vec<String> {
        indices
            .iter()
            .filter_map(|&index| Some(display_name(&self.episodes.get(index)?.path)))
            .collect()
    }

    pub(super) fn choose_indices(&self, selected: Option<&[usize]>) -> Result<Vec<usize>, String> {
        let Some(selected) = selected else {
            return Ok((0..self.episodes.len()).collect());
        };
        let mut indices = selected.to_vec();
        indices.sort_unstable();
        indices.dedup();
        if indices
            .last()
            .is_none_or(|&index| index >= self.episodes.len())
        {
            return Err("Select at least one valid episode.".into());
        }
        Ok(indices)
    }
}

impl Session {
    /// The folder whose finished exports belong to what is open now.
    pub(super) fn open_folder(&self) -> Option<PathBuf> {
        self.folder
            .as_ref()
            .map(Folder::path)
            .or_else(|| self.video.as_ref()?.path.parent())
            .map(Path::to_owned)
    }

    /// Takes over what is on the disk: new exports appear, deleted ones go.
    pub(super) fn set_finished(
        &mut self,
        enhanced: &episodes::Enhanced,
        translated: &HashSet<PathBuf>,
    ) {
        if let Some(folder) = &mut self.folder {
            for episode in &mut folder.episodes {
                episode.enhancements.video = enhanced.of(&episode.path).cloned();
                episode.translated = translated.contains(&episode.path);
            }
        }
        if let Some(video) = &self.video {
            self.enhancements.video = enhanced.of(&video.path).cloned();
        }
    }

    pub(super) fn remember_episode(&mut self) {
        let Some(episode) = self.folder.as_mut().and_then(Folder::focused) else {
            return;
        };
        episode.video.clone_from(&self.video);
        episode.output.clone_from(&self.output);
        episode.enhancements.clone_from(&self.enhancements);
        episode.spent = self.spent_usd;
        episode.translation = self.last_translation;
        episode.recheck = self.last_recheck;
        if episode.output.is_some() && episode.stage != Stage::Running {
            episode.stage = Stage::Done;
            episode.detail = None;
        }
    }

    pub(super) fn select_episode(&mut self, index: usize) -> Result<PathBuf, String> {
        let folder = self.folder.as_mut().ok_or("Import a folder first.")?;
        let episode = folder
            .episodes
            .get(index)
            .ok_or("This episode is not in the folder list.")?;
        folder.selected = Some(index);
        self.video.clone_from(&episode.video);
        self.output.clone_from(&episode.output);
        self.enhancements.clone_from(&episode.enhancements);
        self.spent_usd = episode.spent;
        self.last_translation = episode.translation;
        self.last_recheck = episode.recheck;
        Ok(episode.path.clone())
    }

    pub(super) fn finish_enhancement(&mut self, result: &Result<PathBuf, String>) {
        if let Ok(path) = result {
            self.enhancements.video = Some(path.clone());
        }
        self.remember_episode();
        if let Some(episode) = self.folder.as_mut().and_then(Folder::focused) {
            episode.enhancement_status = Some(match result {
                Ok(_) => "Enhanced video ready".into(),
                Err(error) => error.clone(),
            });
        }
    }
}

#[tauri::command]
pub(crate) async fn subtitle_translator_import_folder(
    app: AppHandle,
    state: State<'_, SubtitleTranslator>,
) -> Result<View, String> {
    let path = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose an episode folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return Ok(state.view());
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    state.load_folder(path).await?;
    state.save_open_folder(&root()?);
    Ok(state.view())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_pick_episode(
    state: State<'_, SubtitleTranslator>,
    index: usize,
) -> Result<View, String> {
    let root = root()?;
    let (path, mut stop, budget, loaded, reopen) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        session.remember_episode();
        let path = session.select_episode(index)?;
        let reopen = session.output.is_none()
            && session
                .folder
                .as_mut()
                .and_then(Folder::focused)
                .is_some_and(|episode| episode.translated);
        let stop = session.begin("Inspecting MKV…")?;
        (path, stop, session.budget_cents, session.video.clone(), reopen)
    };
    let (video, error) = if loaded.is_some() {
        (loaded, None)
    } else {
        let result = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => Err("Import cancelled.".into()),
            result = media::probe(path) => result,
        };
        match result {
            Ok(video) => {
                let spent =
                    Ledger::load(&root, &video.fingerprint, budget).map(|ledger| ledger.usd());
                let mut session = state.lock();
                session.video = Some(video.clone());
                session.spent_usd = spent.as_ref().copied().unwrap_or(0.0);
                (Some(video), spent.err())
            }
            Err(error) => (None, Some(error)),
        }
    };
    // Its translation can be reviewed and burned in as if it was made just now.
    if let Some(video) = video.filter(|_| reopen) {
        state.progress(Progress::new("Opening the finished translation…"), None);
        let output = tokio::select! {
            biased;
            _ = stop.wait_for(|cancel| *cancel) => None,
            output = Output::reopen(&video) => output,
        };
        if output.is_some() {
            state.lock().output = output;
        }
    }
    state.finish(error);
    Ok(state.view())
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_run_folder(
    state: State<'_, SubtitleTranslator>,
    budget_cents: u32,
    off_peak_only: Option<bool>,
    russian_fallback: Option<bool>,
    selected: Option<Vec<usize>>,
    agreed: bool,
) -> Result<View, String> {
    check_budget(budget_cents)?;
    let root = root()?;
    let off_peak_only = off_peak_only.unwrap_or(false);
    let (indices, stop, russian_fallback) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        session.remember_episode();
        let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
        let indices: Vec<_> = folder
            .choose_indices(selected.as_deref())?
            .into_iter()
            .filter(|&index| folder.episodes[index].stage() != Stage::Done)
            .collect();
        if indices.is_empty() {
            return Err("The selected episodes already have a translation.".into());
        }
        let stop = session.begin("Inspecting MKV…")?;
        session.budget_cents = budget_cents;
        session.off_peak_only = off_peak_only;
        session.russian_fallback = russian_fallback.unwrap_or(session.russian_fallback);
        (indices, stop, session.russian_fallback)
    };
    let job = state.inner().clone();
    tauri::async_runtime::spawn(async move {
        let options = JobOptions {
            root: &root,
            budget: budget_cents,
            off_peak_only,
            resume: true,
        };
        let result = job
            .run_folder(indices, stop, &options, russian_fallback, agreed)
            .await;
        if result.is_ok() {
            job.lock().notice = Some(
                "Folder processing finished. Check the episode list for individual results.".into(),
            );
        }
        job.finish(result.err());
    });
    Ok(state.view())
}

impl SubtitleTranslator {
    /// Opens the folder at `path` in place of what is open.
    pub(super) async fn load_folder(&self, path: PathBuf) -> Result<(), String> {
        let scan_path = path.clone();
        let idle = self.lock().active.is_none();
        let files = tauri::async_runtime::spawn_blocking(move || {
            if idle {
                media::sweep_scratch(&media::output_folder(&scan_path));
            }
            episodes::scan(&scan_path)
        })
        .await
        .map_err(|error| error.to_string())??;
        if files.is_empty() {
            return Err("This folder contains no MKV videos.".into());
        }
        {
            let mut session = self.lock();
            if session.active.is_some() {
                return Err("A subtitle task is already running.".into());
            }
            // The same folder chosen again keeps the offer to go on with it.
            if session.folder.as_ref().is_none_or(|open| open.path != path) {
                session.interrupted = None;
            }
            session.folder = Some(Folder {
                path,
                selected: None,
                episodes: files.into_iter().map(Episode::new).collect(),
            });
            session.video = None;
            session.picture = None;
            session.output = None;
            session.enhancements = super::enhance::Exports::default();
            session.last_translation = None;
            session.last_recheck = None;
            session.spent_usd = 0.0;
            session.error = None;
            session.notice = None;
        }
        self.find_finished(true).await;
        Ok(())
    }

    async fn run_folder(
        &self,
        indices: Vec<usize>,
        mut stop: watch::Receiver<bool>,
        options: &JobOptions<'_>,
        russian_fallback: bool,
        agreed: bool,
    ) -> Result<(), String> {
        for index in indices {
            let path = {
                let mut session = self.lock();
                let path = session.select_episode(index)?;
                session.progress = Some(Progress::new("Inspecting MKV…"));
                if let Some(episode) = session.folder.as_mut().and_then(Folder::focused) {
                    episode.stage = Stage::Running;
                    episode.detail = None;
                }
                path
            };
            let scan = media::probe(path);
            let video = match tokio::select! {
                biased;
                _ = stop.wait_for(|cancel| *cancel) => return self.cancel_folder_episode(),
                result = scan => result,
            } {
                Ok(video) => video,
                Err(error) => {
                    self.finish_episode(Stage::Failed, Some(error));
                    continue;
                }
            };
            self.lock().video = Some(video.clone());
            if let Err(detail) = video.spoken.check(agreed) {
                self.finish_episode(Stage::Skipped, Some(detail));
                continue;
            }
            let Some(track) = video.preferred_track(russian_fallback) else {
                let languages = if russian_fallback {
                    "English or Russian"
                } else {
                    "English"
                };
                let detail = format!(
                    "No full {languages} ASS or SRT track was detected. Select this episode to check its tracks."
                );
                self.finish_episode(Stage::Skipped, Some(detail));
                continue;
            };
            let run = self.translate_episode(&video, track, None, options);
            let result = tokio::select! {
                biased;
                _ = stop.wait_for(|cancel| *cancel) => {
                    self.record_usage(options.root, &video, options.budget);
                    return self.cancel_folder_episode();
                }
                result = run => result,
            };
            self.record_usage(options.root, &video, options.budget);
            match result {
                Ok(output) => {
                    self.lock().output = Some(output);
                    self.finish_episode(Stage::Done, None);
                }
                Err(error) => {
                    self.finish_episode(Stage::Failed, Some(error.clone()));
                    if error.starts_with("Add a DeepSeek key")
                        || error.starts_with("DeepSeek rejected the saved key")
                        || error.contains("insufficient credit")
                        || error.starts_with("Couldn't reach DeepSeek")
                        || error.starts_with("DeepSeek is temporarily unavailable")
                        || error.starts_with("DeepSeek is rate-limiting")
                    {
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }

    fn finish_episode(&self, stage: Stage, detail: Option<String>) {
        let mut session = self.lock();
        session.remember_episode();
        if let Some(episode) = session.folder.as_mut().and_then(Folder::focused) {
            episode.stage = stage;
            episode.detail = detail;
        }
    }

    fn cancel_folder_episode(&self) -> Result<(), String> {
        self.finish_episode(Stage::Pending, None);
        Err("Folder processing was canceled. Completed episodes are available in the list.".into())
    }
}

#[tauri::command]
pub(crate) async fn subtitle_translator_rename_folder(
    state: State<'_, SubtitleTranslator>,
) -> Result<View, String> {
    let (paths, stop) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        session.remember_episode();
        let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
        let paths: Vec<_> = folder
            .episodes
            .iter()
            .enumerate()
            .filter_map(|(index, episode)| {
                Some((
                    index,
                    episode.path.clone(),
                    episodes::short_path(&episode.path)?,
                ))
            })
            .collect();
        if paths.is_empty() {
            return Err(
                "The episodes already have short names or their numbers could not be detected."
                    .into(),
            );
        }
        let stop = session.begin("Renaming episodes…")?;
        (paths, stop)
    };
    let job = state.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut names = HashMap::new();
        for (_, _, to) in &paths {
            *names
                .entry(to.to_string_lossy().to_lowercase())
                .or_insert(0) += 1;
        }
        let total = paths.len();
        let mut renamed = 0;
        let mut errors = 0;
        for (done, (index, from, to)) in paths.into_iter().enumerate() {
            if *stop.borrow() {
                break;
            }
            let result = if names[&to.to_string_lossy().to_lowercase()] > 1 {
                Err("More than one video has the same proposed name.".into())
            } else {
                episodes::rename_episode(&from, &to)
            };
            {
                let mut session = job.lock();
                if let Some(episode) = session
                    .folder
                    .as_mut()
                    .and_then(|folder| folder.episodes.get_mut(index))
                {
                    match result {
                        Ok(moves) => {
                            episode.rename(to, &moves);
                            episode.rename_error = None;
                            renamed += 1;
                        }
                        Err(error) => {
                            episode.rename_error = Some(error);
                            errors += 1;
                        }
                    }
                }
            }
            job.progress(
                Progress {
                    done: (done + 1) as f64,
                    total: Some(total as f64),
                    ..Progress::new("Renaming episodes…")
                },
                None,
            );
        }
        let mut session = job.lock();
        if let Some(index) = session.folder.as_ref().and_then(|folder| folder.selected) {
            let _ = session.select_episode(index);
        }
        session.notice = Some(format!(
            "Renamed {renamed} episodes. Rename errors: {errors}."
        ));
    })
    .await;
    let error = result.err().map(|error| error.to_string());
    state.finish(error);
    Ok(state.view())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtitle_translator::{
        SourceLanguage,
        document::{Document, Format},
        resume, translate,
    };

    #[tokio::test]
    async fn a_run_cut_off_by_closing_is_offered_again_and_a_cancelled_one_is_not() {
        let data = crate::test_dirs::temp_dir("subtitle-resume-data");
        let root = crate::test_dirs::temp_dir("subtitle-resume-season");
        let output = media::output_folder(&root);
        std::fs::create_dir_all(&output).unwrap();
        for number in 1..=3 {
            std::fs::write(root.join(format!("Show - {number:02}.mkv")), b"video").unwrap();
        }
        let options = serde_json::from_value(serde_json::json!({
            "height": 960, "lowDenoise": true, "protectDetails": false,
            "previewStart": null, "model": "anime4k"
        }))
        .unwrap();
        let run = resume::Enhancing {
            options,
            episodes: vec!["Show - 01.mkv".into(), "Show - 03.mkv".into()],
        };

        // MYLE was killed while it enhanced 1 and 3, after 1 was done.
        resume::save(
            &data,
            Some(&resume::Saved {
                folder: root.clone(),
                enhancing: Some(run),
            }),
        );
        std::fs::write(output.join("Show - 01.enhanced.960p.mkv"), b"video").unwrap();
        let job = SubtitleTranslator::default();
        job.reopen(&data).await;
        let view = job.view();
        assert_eq!(view.interrupted, Some(1));
        assert_eq!(view.folder.unwrap().path, root);
        {
            let session = job.lock();
            let left = session.interrupted.as_ref().unwrap();
            let folder = session.folder.as_ref().unwrap();
            assert_eq!(folder.not_enhanced(&left.episodes), [2]);
            assert_eq!(folder.names(&[2]), ["Show - 03.mkv"]);
        }
        // It looks once: a folder the user leaves does not come back by itself.
        job.lock().folder = None;
        job.reopen(&data).await;
        assert!(job.lock().folder.is_none());

        // The run ended, or the user cancelled it: only the folder is kept.
        job.load_folder(root.clone()).await.unwrap();
        job.lock().interrupted = None;
        job.save_open_folder(&data);
        let saved = resume::load(&data).unwrap();
        assert!(saved.folder == root && saved.enhancing.is_none());
        // Closing leaves what the run wrote when it started.
        assert!(!job.lock().closing);
        job.shutdown(true);
        assert!(job.lock().closing);
    }

    #[test]
    fn selected_episodes_use_folder_order_and_reject_invalid_indices() {
        let folder = Folder {
            path: PathBuf::from("Season"),
            selected: None,
            episodes: ["01.mkv", "02.mkv", "03.mkv"]
                .into_iter()
                .map(|name| Episode::new(PathBuf::from(name)))
                .collect(),
        };
        assert_eq!(folder.choose_indices(Some(&[2, 0, 2])).unwrap(), [0, 2]);
        assert!(folder.choose_indices(Some(&[])).is_err());
        assert!(folder.choose_indices(Some(&[3])).is_err());
        assert_eq!(folder.choose_indices(None).unwrap(), [0, 1, 2]);
    }

    #[tokio::test]
    async fn enhancements_of_an_earlier_session_are_found_and_deleted_ones_go() {
        let root = crate::test_dirs::temp_dir("subtitle-found-enhancements");
        let output = media::output_folder(&root);
        std::fs::create_dir_all(&output).unwrap();
        let job = SubtitleTranslator::default();
        job.lock().folder = Some(Folder {
            path: root.clone(),
            selected: Some(1),
            episodes: ["Show - 01.mkv", "Show - 02.mkv"]
                .into_iter()
                .map(|name| Episode::new(root.join(name)))
                .collect(),
        });
        let ready = || {
            let view = job.lock().folder.as_ref().unwrap().view();
            view.episodes.iter().map(|episode| episode.enhanced).collect::<Vec<_>>()
        };
        job.find_finished(true).await;
        assert_eq!(ready(), [false, false]);
        let export = output.join("Show - 01.enhanced.1080p.mkv");
        std::fs::write(&export, b"video").unwrap();
        // Asked again at once, the last answer still counts; a fresh look sees it.
        job.find_finished(false).await;
        assert_eq!(ready(), [false, false]);
        job.find_finished(true).await;
        assert_eq!(ready(), [true, false]);
        std::fs::remove_file(export).unwrap();
        job.find_finished(true).await;
        assert_eq!(ready(), [false, false]);
    }

    #[tokio::test]
    async fn opens_an_export_folder_and_reuses_it_for_new_subtitles() {
        let root = crate::test_dirs::temp_dir("subtitle-open-exports");
        let folder = root.join("myle output");
        let legacy = folder.join("MYLE Output/Subtitles");
        std::fs::create_dir_all(&legacy).unwrap();
        let video = folder.join("Wangan Midnight - 26.enhanced.960p.mkv");
        std::fs::write(&video, b"video").unwrap();
        let old_subtitles = legacy.join("Wangan Midnight - 26.enhanced.960p.el.ass");
        std::fs::write(&old_subtitles, "Παλιοί υπότιτλοι").unwrap();

        let job = SubtitleTranslator::default();
        job.load_folder(folder.clone()).await.unwrap();
        {
            let session = job.lock();
            assert_eq!(session.output_folder().as_deref(), Some(folder.as_path()));
            let episodes = &session.folder.as_ref().unwrap().episodes;
            assert_eq!(episodes.len(), 1);
            assert_eq!(episodes[0].path, video);
            assert!(episodes[0].stage() == Stage::Done);
        }

        let new_subtitles =
            media::save_subtitles(&video, Format::Ass, false, "Νέοι υπότιτλοι").unwrap();
        assert_eq!(
            new_subtitles.parent(),
            Some(folder.join("Subtitles").as_path())
        );
        assert_eq!(
            media::published_subtitle_paths(&video, Format::Ass)
                .filter(|path| path.is_file())
                .collect::<Vec<_>>(),
            [new_subtitles, old_subtitles]
        );
    }

    #[tokio::test]
    async fn translations_of_an_earlier_session_are_not_queued_again() {
        let root = crate::test_dirs::temp_dir("subtitle-found-translations");
        let subtitles = media::subtitles_folder(&root);
        std::fs::create_dir_all(&subtitles).unwrap();
        for (name, text) in [
            ("Show - 01.el.ass", "subtitles"),
            ("Show - 02.el.srt", "subtitles"),
            ("Show - 03.el.ass", ""),
            ("Show - 04.ass", "another language"),
        ] {
            std::fs::write(subtitles.join(name), text).unwrap();
        }
        let job = SubtitleTranslator::default();
        job.lock().folder = Some(Folder {
            path: root.clone(),
            selected: None,
            episodes: (1..=4)
                .map(|number| Episode::new(root.join(format!("Show - {number:02}.mkv"))))
                .collect(),
        });
        let done = || {
            let session = job.lock();
            let episodes = &session.folder.as_ref().unwrap().episodes;
            episodes
                .iter()
                .map(|episode| episode.stage() == Stage::Done)
                .collect::<Vec<_>>()
        };
        assert_eq!(done(), [false; 4]);
        job.find_finished(true).await;
        assert_eq!(done(), [true, true, false, false]);
        // Deleting the file is how an episode is translated anew.
        std::fs::remove_file(subtitles.join("Show - 01.el.ass")).unwrap();
        job.find_finished(true).await;
        assert_eq!(done(), [false, true, false, false]);
        // What happens in this session counts before what is on the disk.
        job.lock().folder.as_mut().unwrap().episodes[1].stage = Stage::Failed;
        assert_eq!(done(), [false; 4]);
    }

    #[tokio::test]
    #[ignore = "uses a local MKV and the installed FFmpeg tools"]
    async fn runs_numbered_episodes_in_order_and_keeps_each_result() {
        let sample = PathBuf::from(
            std::env::var_os("MYLE_TEST_SUBTITLE_VIDEO").expect("path to the sample episode"),
        );
        let work = crate::test_dirs::temp_dir("subtitle-folder-queue");
        let folder = work.join("episodes");
        std::fs::create_dir(&folder).unwrap();
        for name in [
            "Wangan Midnight - 10 - Dogfight.mkv",
            "Wangan Midnight - 02 - Blackbird.mkv",
        ] {
            let path = folder.join(name);
            std::fs::hard_link(&sample, &path)
                .or_else(|_| std::fs::copy(&sample, &path).map(|_| ()))
                .unwrap();
        }
        let video = media::probe(sample).await.unwrap();
        let track = video.preferred_track(false).unwrap();
        let format = track.format.unwrap();
        let source = media::extract(&video, track.index, format).await.unwrap();
        let document = Document::parse(format, source).unwrap();
        translate::seed_test_cues(&work, &document, SourceLanguage::English);

        let job = SubtitleTranslator::default();
        let stop = {
            let mut session = job.lock();
            session.folder = Some(Folder {
                path: folder.clone(),
                selected: None,
                episodes: episodes::scan(&folder)
                    .unwrap()
                    .into_iter()
                    .map(Episode::new)
                    .collect(),
            });
            session.begin("Inspecting MKV…").unwrap()
        };
        let options = JobOptions {
            root: &work,
            budget: 0,
            off_peak_only: true,
            resume: true,
        };
        job.run_folder(vec![0, 1], stop, &options, true, true)
            .await
            .unwrap();
        let mut session = job.lock();
        assert_eq!(session.output_folder(), Some(folder.join("MYLE Output")));
        let queue = session.folder.as_ref().unwrap();
        assert_eq!(queue.selected, Some(1));
        assert!(
            queue.episodes[0]
                .path
                .ends_with("Wangan Midnight - 02 - Blackbird.mkv")
        );
        for episode in &queue.episodes {
            assert!(episode.stage == Stage::Done);
            let subtitle = &episode.output.as_ref().unwrap().original.path;
            assert!(subtitle.is_file());
            assert_eq!(
                subtitle.parent(),
                Some(folder.join("MYLE Output/Subtitles").as_path())
            );
            assert_eq!(episode.translation.unwrap().requests, 0);
        }
        session.select_episode(0).unwrap();
        assert!(
            session
                .output
                .as_ref()
                .unwrap()
                .original
                .path
                .ends_with("Wangan Midnight - 02 - Blackbird.el.ass")
        );
    }

    #[tokio::test]
    #[ignore = "reads a local folder with the four Russian tracks and existing Greek exports"]
    async fn uses_full_russian_dialogue_and_recovers_existing_greek_exports() {
        let folder = PathBuf::from(
            std::env::var_os("MYLE_TEST_RUSSIAN_DIR").expect("path to the sample season"),
        );
        let mut russian_episodes = Vec::new();
        let mut restored = 0;
        for path in episodes::scan(&folder).unwrap() {
            let video = media::probe(path).await.unwrap();
            let track = video.preferred_track(true).unwrap();
            let format = track.format.unwrap();
            let source = media::extract(&video, track.index, format).await.unwrap();
            let document = Document::parse(format, source).unwrap();
            let existing =
                media::published_subtitle_paths(&video.path, format).find(|path| path.is_file());
            if track.source_language() == Some(SourceLanguage::Russian) {
                assert!(video.preferred_track(false).is_none());
                assert_eq!(track.index, 4);
                assert!(document.cues.len() >= 270);
                if let Some(existing) = existing {
                    assert!(
                        translate::restore_published(&document, &existing).is_some(),
                        "Could not reuse {}",
                        existing.display()
                    );
                }
                russian_episodes.push(
                    video
                        .path
                        .file_stem()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
            } else {
                let existing = existing.expect("existing Greek subtitles");
                assert!(
                    translate::restore_published(&document, &existing).is_some(),
                    "Could not reuse {}",
                    existing.display()
                );
                restored += 1;
            }
        }
        assert_eq!(restored, 22);
        assert_eq!(
            russian_episodes,
            [
                "Wangan Midnight - 07",
                "Wangan Midnight - 08",
                "Wangan Midnight - 11",
                "Wangan Midnight - 12",
            ]
        );
    }
}
