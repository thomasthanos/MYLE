//! MYLE's own updates.
//!
//! - `feed`: which version is the newest, from the feed on Cloudflare R2
//!   (`latest.json`, published by `release.yml`), or from GitHub's releases
//!   while that cannot be reached.
//! - `stage`: its setup, downloaded into MYLE's data folder, checked (SHA-256
//!   and MYLE's own signature) and kept there until it is installed.
//! - `install`: the setup swaps the files while MYLE runs, the new version
//!   opens, and this one closes once the new window is up.
//! - `state`: one answer to "what is the updater doing" for every window, the
//!   checks every few hours, and what the user decides about them.
#[cfg(debug_assertions)]
mod demo;
mod feed;
mod install;
mod stage;
pub(crate) use stage::read_own;
pub(crate) mod state;

pub(crate) use install::{installed_copy, installed_exe, sweep_leftovers_later};
pub(crate) use state::{Updater, at_startup, holds_start, install_when_free, is_updating, start, update_install};

/// GitHub repository ("owner/name") whose Releases are checked.
/// It also holds the releases of the old Electron app (v4.x); this rewrite
/// starts at 7.0.0, so those always compare as older.
pub const GITHUB_REPO: &str = "thomasthanos/MYLE";
/// The setup's file name, in a release and on this PC. Its version is in the
/// release tag and the feed.
const ASSET_NAME: &str = "MYLE.exe";
const USER_AGENT: &str = "MYLE-Updater";
/// The argument the previous version starts us with after an update.
const JUST_UPDATED_ARG: &str = "--just-updated";
/// Started by the previous version right after it put this one in place.
pub(crate) fn just_updated() -> bool {
    std::env::args_os().any(|arg| arg == JUST_UPDATED_ARG)
}
/// A short record of each update in `update.log` (the app's local data
/// folder), so a gap or a fallback to the setup window can be explained
/// afterwards. No URLs with secrets or personal data go in: only versions,
/// outcomes and timings.
pub(crate) fn log(line: &str) {
    const MAX_BYTES: u64 = 64 * 1024;
    let Ok(path) = crate::storage::local_item("update.log") else {
        return;
    };
    // Keep it small: start over once it grows past the cap.
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let entry = format!("{seconds} v{} {line}\n", env!("CARGO_PKG_VERSION"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = file.write_all(entry.as_bytes());
    }
}
