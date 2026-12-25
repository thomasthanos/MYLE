// ! Backend of the Install Apps page: winget packages, custom (direct-download) ! apps, job control and app-list import/export.
pub mod creative;
mod creative_after;
pub mod custom;
pub mod io;
mod jobs;
pub(crate) mod process;
pub(crate) mod resolver;
pub mod winget;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use serde::Serialize;
use tauri::{AppHandle, State};
pub(crate) use jobs::JobHandle;
pub use jobs::Jobs;
/// Files and folders to remove when the app closes: downloaded packages and
/// the folders they were unpacked into. They stay while the app runs, so an
/// installer that relaunches itself keeps working.
///
/// The list is kept on disk as well, because a file can still be locked while
/// the app closes (an installer that is finishing up, a virus scanner). What
/// could not be removed is deleted on the next start instead.
#[derive(Clone, Default)]
pub struct Cleanup(Arc<Mutex<CleanupState>>);
#[derive(Default)]
struct CleanupState {
    paths: Vec<PathBuf>,
    file: Option<PathBuf>,
}
impl Cleanup {
    /// Loads the pending list and removes whatever is now free.
    pub fn init(&self, file: PathBuf) {
        {
            let mut state = self.lock();
            let pending: Vec<PathBuf> = std::fs::read_to_string(&file)
                .ok()
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            state.file = Some(file);
            for path in pending {
                if !state.paths.contains(&path) {
                    state.paths.push(path);
                }
            }
        }
        self.run();
    }
    pub fn add(&self, path: PathBuf) {
        let mut state = self.lock();
        if !state.paths.contains(&path) {
            state.paths.push(path);
        }
        Self::save(&state);
    }
    /// Deletes what it can; anything still locked stays on the list for next time.
    /// MYLE's own download folders go as a whole too, so a file a job did not
    /// put on the list (or one left by a crash) does not stay behind.
    pub fn run(&self) {
        self.remove_all(RETRIES);
    }
    /// `run` as the app closes: each path is tried once. What is still
    /// locked stays on the list for the next start, rather than holding the
    /// exit up to a second for each locked file.
    pub fn run_once(&self) {
        self.remove_all(1);
    }
    fn remove_all(&self, attempts: u64) {
        let mut state = self.lock();
        state.paths.retain(|path| !remove(path, attempts));
        Self::save(&state);
        drop(state);
        for dir in work_dirs() {
            remove(&dir, attempts);
        }
    }
    fn save(state: &CleanupState) {
        let Some(file) = &state.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string(&state.paths) {
            Ok(json) => drop(std::fs::write(file, json)),
            Err(_) => drop(std::fs::remove_file(file)),
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, CleanupState> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}
/// The folders MYLE downloads and unpacks into, and nothing else: app
/// installers, and Spotify Hub's staging. Only folders named for MYLE, under
/// the temporary folder and Local AppData. The update folder is left to the
/// next start (the installer runs from it while the app closes).
pub fn work_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![std::env::temp_dir().join(crate::storage::FOLDER).join("apps")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join(crate::storage::FOLDER).join("spotify-hub"));
    }
    dirs
}
/// Tries for a locked file while the app runs: an installer just ended may still hold it.
const RETRIES: u64 = 3;
/// True when the path is gone (deleted now, or never there).
fn remove(path: &std::path::Path, attempts: u64) -> bool {
    for attempt in 0..attempts {
        if !path.exists() {
            return true;
        }
        let done = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        if done.is_ok() {
            return true;
        }
        if attempt + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_millis(200 * (attempt + 1)));
        }
    }
    !path.exists()
}
/// Progress events streamed to the page while an app installs or updates.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum JobEvent {
    Stage {
        stage: Stage,
    },
    /// Byte counts are included when the command reports a total.
    Progress {
        fraction: f64,
        downloaded: Option<u64>,
        total: Option<u64>,
    },
    /// What is being downloaded, so the page can name it.
    File {
        name: String,
        total: Option<u64>,
    },
    Note {
        text: String,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    Resolving,
    Downloading,
    Verifying,
    Extracting,
    Installing,
    /// The package's own steps after the installer (see `afterInstall`).
    Finishing,
}
/// How a finished job ended. Failures are returned as `Err(message)`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "result", rename_all = "camelCase")]
pub enum JobOutcome {
    Done {
        note: Option<String>,
    },
    UpToDate,
    /// The installer's hash does not match the winget manifest. The page asks
    /// the user before retrying with `apps_install_ignoring_hash`.
    HashMismatch,
    Cancelled,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledReport {
    winget: Vec<winget::InstalledPackage>,
    /// Every package `winget upgrade` offers an update for, including ones
    /// MYLE's own catalog does not list.
    updates: Vec<winget::UpgradePackage>,
    /// Set when winget itself could not be queried (e.g. not installed).
    winget_error: Option<String>,
    custom: Vec<custom::CustomStatus>,
}
/// What is installed, as one short text that changes when it does: read from
/// the registry in a few milliseconds, where asking winget takes seconds.
#[tauri::command(async)]
pub fn apps_installed_mark() -> String {
    use sha2::{Digest, Sha256};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    /// Store apps, by a name that carries the version.
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let mut hash = Sha256::new();
    for (root, path, view) in [
        (HKEY_LOCAL_MACHINE, UNINSTALL, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, UNINSTALL, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, UNINSTALL, 0),
        (HKEY_CURRENT_USER, PACKAGES, 0),
    ] {
        let Ok(key) = RegKey::predef(root).open_subkey_with_flags(path, KEY_READ | view) else { continue };
        for name in key.enum_keys().flatten() {
            hash.update(name.as_bytes());
            hash.update([0]);
            if path == UNINSTALL
                && let Ok(version) = key.open_subkey(&name).and_then(|key| key.get_value::<String, _>("DisplayVersion"))
            {
                hash.update(version.as_bytes());
            }
            hash.update([1]);
        }
        hash.update([2]);
    }
    crate::download::to_hex(&hash.finalize())
}
/// Installed state of every winget package plus the custom apps, and the
/// updates winget itself reports.
#[tauri::command]
pub async fn apps_installed(app: AppHandle) -> Result<InstalledReport, String> {
    // The two winget queries run one after the other on purpose: winget's
    // source cache is not safe to touch from two processes at once.
    let ((installed, upgrades), custom) = tokio::join!(
        async {
            let installed = winget::list_installed().await;
            let upgrades = winget::list_upgrades().await;
            (installed, upgrades)
        },
        custom::statuses(&app),
    );
    let mut winget_error = None;
    let winget = match installed {
        Ok(list) => list,
        Err(e) => {
            winget_error = Some(e);
            Vec::new()
        }
    };
    let updates = match upgrades {
        Ok(list) => list,
        Err(e) => {
            if winget_error.is_none() {
                winget_error = Some(e);
            }
            Vec::new()
        }
    };
    Ok(InstalledReport {
        winget,
        updates,
        winget_error,
        custom,
    })
}
/// Stops the running job for `id`: its process tree is killed and the job
/// reports `Cancelled`.
#[tauri::command(async)]
pub fn apps_cancel(jobs: State<'_, Jobs>, id: String) {
    jobs.cancel(&id);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_removes_files_and_folders_and_survives_a_restart() {
        let root = std::env::temp_dir().join(format!("myle-cleanup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("unpacked").join("release")).unwrap();
        std::fs::write(root.join("package.zip"), b"zip").unwrap();
        std::fs::write(
            root.join("unpacked").join("release").join("Setup.exe"),
            b"exe",
        )
        .unwrap();
        let list = root.join("pending-cleanup.json");
        let cleanup = Cleanup::default();
        cleanup.init(list.clone());
        cleanup.add(root.join("package.zip"));
        cleanup.add(root.join("unpacked"));
        // Registered paths are remembered on disk in case the app is killed.
        assert!(std::fs::read_to_string(&list).unwrap().contains("unpacked"));
        cleanup.run();
        assert!(!root.join("package.zip").exists());
        assert!(
            !root.join("unpacked").exists(),
            "the whole folder goes, not just the zip"
        );
        assert_eq!(std::fs::read_to_string(&list).unwrap(), "[]");
        // A fresh start sweeps leftovers from a previous run.
        std::fs::write(root.join("left-over.zip"), b"zip").unwrap();
        std::fs::write(
            &list,
            format!("[{:?}]", root.join("left-over.zip").display().to_string()),
        )
        .unwrap();
        Cleanup::default().init(list.clone());
        assert!(!root.join("left-over.zip").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
