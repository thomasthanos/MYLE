use std::collections::HashMap;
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
                    stage: episode.stage,
                    detail: episode.detail.clone(),
                    rename_error: episode.rename_error.clone(),
                    enhancement_status: episode.enhancement_status.clone(),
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
    let scan_path = path.clone();
    let files = tauri::async_runtime::spawn_blocking(move || episodes::scan(&scan_path))
        .await
        .map_err(|error| error.to_string())??;
    if files.is_empty() {
        return Err("This folder contains no MKV videos.".into());
    }
    {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        session.folder = Some(Folder {
            path,
            selected: None,
            episodes: files.into_iter().map(Episode::new).collect(),
        });
        session.video = None;
        session.output = None;
        session.enhancements = super::enhance::Exports::default();
        session.last_translation = None;
        session.last_recheck = None;
        session.spent_usd = 0.0;
        session.error = None;
        session.notice = None;
    }
    Ok(state.view())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_pick_episode(
    state: State<'_, SubtitleTranslator>,
    index: usize,
) -> Result<View, String> {
    let root = root()?;
    let (path, mut stop, budget, loaded) = {
        let mut session = state.lock();
        if session.active.is_some() {
            return Err("A subtitle task is already running.".into());
        }
        session.remember_episode();
        let path = session.select_episode(index)?;
        let stop = session.begin("Inspecting MKV…")?;
        (path, stop, session.budget_cents, session.video.is_some())
    };
    let error = if loaded {
        None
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
                session.video = Some(video);
                session.spent_usd = spent.as_ref().copied().unwrap_or(0.0);
                spent.err()
            }
            Err(error) => Some(error),
        }
    };
    state.finish(error);
    Ok(state.view())
}

#[tauri::command]
pub(crate) fn subtitle_translator_run_folder(
    state: State<'_, SubtitleTranslator>,
    budget_cents: u32,
    off_peak_only: Option<bool>,
    russian_fallback: Option<bool>,
    selected: Option<Vec<usize>>,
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
            .filter(|&index| folder.episodes[index].stage != Stage::Done)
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
            .run_folder(indices, stop, &options, russian_fallback)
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
    async fn run_folder(
        &self,
        indices: Vec<usize>,
        mut stop: watch::Receiver<bool>,
        options: &JobOptions<'_>,
        russian_fallback: bool,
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
    use crate::subtitle_translator::{SourceLanguage, document::Document, translate};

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
        job.run_folder(vec![0, 1], stop, &options, true)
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
            let existing = media::primary_subtitle_path(&video.path, format).unwrap();
            if track.source_language() == Some(SourceLanguage::Russian) {
                assert!(video.preferred_track(false).is_none());
                assert_eq!(track.index, 4);
                assert!(document.cues.len() >= 270);
                if existing.is_file() {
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
