// ! Project Backups: zips of project folders kept in Google Drive or Dropbox, ! in the same folders and with the same names as backup_projects, so the two ! apps add to one history: ! `<cloud>\Projects Backup\<AppName>\<YYYY-MM Month>\<AppName>_D<day>_V<n>.zip`. ! ! Each backup is built and checked locally, compared once more with the ! project folder, then copied, re-read until it matches and only then given ! its name (`archive`). Backups can be compared with each other or with the ! project folder (`compare`).
mod archive;
pub(crate) mod changes;
pub mod commands;
pub(crate) mod compare;
mod detect;
mod engine;
mod gitindex;
pub(crate) mod incremental;
pub(crate) mod naming;
mod rules;
mod state;
mod store;
mod walk;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use serde::Serialize;
use tauri::Manager;
use tokio::sync::watch;
use crate::cloud::{CloudProvider, launch};
pub use state::ProjectBackupsState;
pub(crate) const CANCELLED: &str = "Cancelled.";
/// How long to wait for Google Drive's drive to appear after starting it.
const DRIVE_WAIT: Duration = Duration::from_secs(120);

pub(crate) struct CloudStartup(watch::Receiver<bool>);
impl CloudStartup {
    fn pending(&self) -> bool {
        !*self.0.borrow() && self.0.has_changed().is_ok()
    }
    async fn wait(&self) {
        let mut status = self.0.clone();
        let _ = status.wait_for(|finished| *finished).await;
    }
}

/// Starts the saved Google Drive destination in the background when MYLE opens.
pub(crate) fn start_cloud_on_launch(app: &tauri::App) {
    let (finished, status) = watch::channel(false);
    app.manage(CloudStartup(status));
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = start_saved_drive() {
            eprintln!("Project Backups could not prepare Google Drive at startup: {error}");
        }
        finished.send_replace(true);
    });
}

fn start_saved_drive() -> Result<(), String> {
    let settings = {
        let _edit = store::edit_lock();
        store::load()?
    };
    if settings.provider != Some(CloudProvider::GoogleDrive)
        || launch::start_google_drive()? == launch::Started::NotInstalled
    {
        return Ok(());
    }
    let start = Instant::now();
    while start.elapsed() < DRIVE_WAIT && changes::checked_backup_root(&settings).is_err() {
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

/// The steps of a backup, as shown on the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Preparing,
    StartingCloud,
    ClosingApp,
    Scanning,
    Zipping,
    Verifying,
    CheckingCompleteness,
    Copying,
    VerifyingCopy,
    Finishing,
}
/// Where a running backup reports to, and asks whether to stop.
pub(crate) trait Sink {
    fn stage(&self, stage: Stage);
    fn progress(&self, done_bytes: u64, total_bytes: u64, done_files: u64, total_files: u64);
    fn cancelled(&self) -> bool;
}
#[derive(Debug)]
pub(crate) enum Failure {
    Cancelled,
    /// A file of the project is an online-only file of a cloud app that is
    /// not running (os error 362).
    CloudOffline(PathBuf),
    /// The project folder is not there (moved, renamed, another drive).
    SourceMissing,
    Message(String),
    /// A problem the page offers an action for (`NO_FILES`, `NAME_TAKEN`,
    /// `CLOUD_NOT_INSTALLED`, …), with its message.
    Coded(&'static str, String),
}
impl Failure {
    pub(crate) fn context(self, prefix: &str) -> Failure {
        match self {
            Failure::Message(text) => Failure::Message(format!("{prefix}: {text}")),
            other => other,
        }
    }
    pub(crate) fn text(&self) -> String {
        match self {
            Failure::Cancelled => CANCELLED.into(),
            Failure::CloudOffline(path) => format!(
                "\"{}\" is an online-only file and the cloud app that keeps it is not running.",
                path.display()
            ),
            Failure::SourceMissing => "The project folder was not found.".into(),
            Failure::Message(text) | Failure::Coded(_, text) => text.clone(),
        }
    }
}
impl From<String> for Failure {
    fn from(text: String) -> Self {
        if text == CANCELLED { Failure::Cancelled } else { Failure::Message(text) }
    }
}
