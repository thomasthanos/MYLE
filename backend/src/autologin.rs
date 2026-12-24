//! Auto Login, on the System Maintenance page: downloads the owner's Auto Login
//! tool (a rebranded Sysinternals Autologon) from Google Drive, runs it on the
//! spot and deletes it once it is closed. MYLE never sees the password: it is
//! typed into the tool. The file has no valid signature, so its SHA-256 is fixed
//! here; a new version on Drive needs a new hash (and size) in MYLE.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use serde::Serialize;
use tauri::ipc::Channel;
use crate::apps::custom::lock_checked;
use crate::download::{self, err};
use crate::elevated_process::{self, ElevatedProcessOutcome};
const URL: &str = "https://drive.usercontent.google.com/download?id=14DAGhYL3paHmjOi9H6yINEz65rT3cUJ-&export=download&confirm=t";
const SHA256: &str = "8528e57a2fd3391a322392c18f89e9dab03caa69a17b398dfb7fa846e49d00ab";
const SIZE: u64 = 458_832;
const USER_AGENT: &str = "MakeYourLifeEasier-Apps";
static OPEN: AtomicBool = AtomicBool::new(false);
/// One Auto Login at a time, released however the run ends.
struct OpenGuard;
impl OpenGuard {
    fn claim() -> Result<Self, String> {
        if OPEN.swap(true, Ordering::AcqRel) {
            return Err("Auto Login is already open.".into());
        }
        Ok(Self)
    }
}
impl Drop for OpenGuard {
    fn drop(&mut self) {
        OPEN.store(false, Ordering::Release);
    }
}
/// The run's own folder, deleted with it. `temp_leftovers` takes what is still in use.
struct TempFolder(PathBuf);
impl TempFolder {
    fn create() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("myle-autologin-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&path).map_err(err)?;
        Ok(Self(path))
    }
}
impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLoginStage {
    /// The UAC prompt is on screen.
    Waiting,
    Running,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoLoginOutcome {
    Closed,
    Cancelled,
    NeedsAdmin,
}
/// Returns once the tool is closed.
#[tauri::command]
pub async fn autologin_run(on_stage: Channel<AutoLoginStage>) -> Result<AutoLoginOutcome, String> {
    let _open = OpenGuard::claim()?;
    let folder = TempFolder::create()?;
    let file = folder.0.join("Autologin.exe");
    download::download_to(&download::http_client(USER_AGENT)?, URL, &file, Some(SIZE), |_, _| {}, || false).await?;
    // Held until the tool is closed: the checked file cannot be swapped before Windows starts it.
    let _locked = lock_checked(&file, SHA256).await?;
    let _ = on_stage.send(AutoLoginStage::Waiting);
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        elevated_process::run_with_prompt(&file, &[], true, None, |_| {
            let _ = on_stage.send(AutoLoginStage::Running);
        })
    })
    .await
    .map_err(err)??;
    Ok(match outcome {
        ElevatedProcessOutcome::Exited(_) => AutoLoginOutcome::Closed,
        ElevatedProcessOutcome::Cancelled => AutoLoginOutcome::Cancelled,
        ElevatedProcessOutcome::NeedsAdmin => AutoLoginOutcome::NeedsAdmin,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_auto_login_runs_at_a_time() {
        let open = OpenGuard::claim().unwrap();
        assert!(OpenGuard::claim().is_err());
        drop(open);
        assert!(OpenGuard::claim().is_ok());
    }
    #[test]
    fn the_run_folder_is_deleted_with_the_run() {
        let folder = TempFolder::create().unwrap();
        let path = folder.0.clone();
        std::fs::write(path.join("Autologin.exe"), b"x").unwrap();
        drop(folder);
        assert!(!path.exists());
    }
    #[test]
    fn a_different_file_is_refused() {
        let folder = TempFolder::create().unwrap();
        let file = folder.0.join("Autologin.exe");
        std::fs::write(&file, b"not the tool").unwrap();
        assert!(tauri::async_runtime::block_on(lock_checked(&file, SHA256)).is_err());
        let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        std::fs::write(&file, b"hello").unwrap();
        assert!(tauri::async_runtime::block_on(lock_checked(&file, hash)).is_ok());
    }
}
