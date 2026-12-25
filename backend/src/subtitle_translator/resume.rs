//! What was open, and the enhancement that was running. MYLE ends its exports
//! when it closes; this is how it picks up from there the next time, without
//! the folder being chosen again.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::State;

use super::{SubtitleTranslator, View, enhance, root};
use crate::game_saves::atomic;

const FILE: &str = "resume.json";

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Saved {
    pub folder: PathBuf,
    /// Set while a run is going, so it is still there after a run that was cut off.
    pub enhancing: Option<Enhancing>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Enhancing {
    pub options: enhance::Options,
    /// File names: the folder can have gained or lost episodes meanwhile.
    pub episodes: Vec<String>,
}

/// Nothing depends on it being written, so a full disk only costs the offer.
pub(super) fn save(root: &Path, saved: Option<&Saved>) {
    let file = root.join(FILE);
    match saved.map(serde_json::to_vec) {
        Some(Ok(bytes)) => {
            let _ = atomic::write(&file, &bytes);
        }
        _ => {
            let _ = std::fs::remove_file(file);
        }
    }
}

pub(super) fn load(root: &Path) -> Option<Saved> {
    serde_json::from_slice(&std::fs::read(root.join(FILE)).ok()?).ok()
}

/// Goes on with the enhancement that MYLE's closing cut off.
#[tauri::command]
pub(crate) async fn subtitle_translator_resume_enhancement(
    state: State<'_, SubtitleTranslator>,
) -> Result<View, String> {
    state.find_finished(true).await;
    let (options, episodes) = {
        let session = state.lock();
        let run = session
            .interrupted
            .clone()
            .ok_or("There is no interrupted enhancement.")?;
        let folder = session.folder.as_ref().ok_or("Import a folder first.")?;
        (run.options, folder.not_enhanced(&run.episodes))
    };
    if episodes.is_empty() {
        state.forget_interrupted()?;
        return Ok(state.view());
    }
    enhance::enhance_folder(&state, options, &episodes)
}

#[tauri::command(async)]
pub(crate) fn subtitle_translator_forget_enhancement(
    state: State<'_, SubtitleTranslator>,
) -> Result<View, String> {
    state.forget_interrupted()?;
    Ok(state.view())
}

impl SubtitleTranslator {
    fn forget_interrupted(&self) -> Result<(), String> {
        self.lock().interrupted = None;
        self.save_open_folder(&root()?);
        Ok(())
    }

    /// Keeps what is open now, and the interrupted run if there is one.
    pub(super) fn save_open_folder(&self, root: &Path) {
        let saved = {
            let session = self.lock();
            session.folder.as_ref().map(|folder| Saved {
                folder: folder.path().to_owned(),
                enhancing: session.interrupted.clone(),
            })
        };
        save(root, saved.as_ref());
    }

    /// Opens what was open when MYLE closed. Once: what is opened here later is
    /// the user's choice.
    pub(super) async fn reopen(&self, root: &Path) {
        {
            let mut session = self.lock();
            if std::mem::replace(&mut session.reopened, true)
                || session.folder.is_some()
                || session.video.is_some()
                || session.active.is_some()
            {
                return;
            }
        }
        let Some(saved) = load(root) else {
            return;
        };
        // The folder can be on a drive that is not connected now.
        if self.load_folder(saved.folder).await.is_ok() {
            self.lock().interrupted = saved.enhancing;
        }
    }
}
