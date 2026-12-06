//! What can only be deleted once something else has let go of it: the
//! uninstaller in the install folder and the folder itself (see `relocate`),
//! data the app's closing web view still held, and the temporary WebView2
//! profile of the setup's own window. Deleted here, in this process, trying
//! again for a while as those processes wind down.
//!
//! A file another process keeps open never frees up while that process runs,
//! so the last resort is Windows' own answer to it: `MoveFileExW` with
//! `MOVEFILE_DELAY_UNTIL_REBOOT` asks the session manager to delete the path
//! the next time the PC starts. It is recorded under `HKLM`, which needs
//! administrator rights; when the setup is not elevated the request simply
//! fails and the path is reported as left behind instead of vanishing from
//! the conversation.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::shell;

/// How long a busy file is tried again before it is left behind.
const PATIENCE: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_millis(250);

#[derive(Debug, Default)]
pub struct AfterExit {
    /// Deleted outright (files, or folders with everything in them).
    pub remove: Vec<PathBuf>,
    /// Deleted only if empty by then, in this order.
    pub remove_if_empty: Vec<PathBuf>,
    /// Setup's own temporary browser profile. Windows can still be closing it.
    pub temporary: Vec<PathBuf>,
}

/// What `AfterExit::finish` could not delete. Empty `paths` means everything
/// went.
#[derive(Debug, Default)]
pub struct LeftBehind {
    pub paths: Vec<PathBuf>,
    /// Whether Windows accepted to delete them at the next start. The request
    /// is recorded machine-wide, so it only works with administrator rights.
    pub queued: bool,
}

impl LeftBehind {
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

impl AfterExit {
    pub fn append(&mut self, other: AfterExit) {
        self.remove.extend(other.remove);
        self.remove_if_empty.extend(other.remove_if_empty);
        self.temporary.extend(other.temporary);
    }

    /// Deletes everything listed, trying again while a file is still busy.
    /// This program's own file is skipped: it cannot go while it runs.
    ///
    /// Anything still held when the patience runs out is handed to Windows to
    /// delete at the next start and returned, so the caller can say so rather
    /// than leave the user with a folder nobody explains.
    pub fn finish(self) -> LeftBehind {
        self.finish_with_patience(PATIENCE)
    }

    fn finish_with_patience(self, patience: Duration) -> LeftBehind {
        let own = std::env::current_exe().ok();
        let mut remove: Vec<PathBuf> = self
            .remove
            .into_iter()
            .filter(|path| {
                !own.as_deref()
                    .is_some_and(|own| shell::same_file(own, path))
            })
            .collect();
        let mut temporary = self.temporary;
        let deadline = Instant::now() + patience;
        loop {
            remove.retain(|path| !delete(path));
            temporary.retain(|path| !delete(path));
            for dir in &self.remove_if_empty {
                // Fails, as it should, while anything is left inside.
                let _ = std::fs::remove_dir(dir);
            }
            if (remove.is_empty() && temporary.is_empty()) || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(RETRY);
        }
        // A folder that is still there goes the same way as a file: a second
        // pass after the loop, because emptying it freed what held a child.
        remove.retain(|path| !delete(path));
        let mut queued = false;
        if !remove.is_empty() {
            queued = remove.iter().all(|path| schedule_delete_on_reboot(path));
        }
        LeftBehind {
            paths: remove,
            queued,
        }
    }
}

/// Whether `path` is gone.
fn delete(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        Ok(meta) if meta.is_dir() => {
            // A read-only attribute anywhere inside makes the whole folder
            // refuse to go; Windows' own tools clear them first.
            clear_read_only(path);
            std::fs::remove_dir_all(path).is_ok()
        }
        Ok(_) => {
            clear_read_only(path);
            std::fs::remove_file(path).is_ok()
        }
    }
}

/// Clears `FILE_ATTRIBUTE_READONLY` from `path` and everything below it, so a
/// profile copied from another PC (or a file the app marked) cannot block the
/// removal of a folder that is otherwise gone.
fn clear_read_only(path: &Path) {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, SetFileAttributesW};
    fn visit(path: &Path) {
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            return;
        };
        if metadata.file_attributes() & FILE_ATTRIBUTE_READONLY != 0 {
            let cleared = metadata.file_attributes() & !FILE_ATTRIBUTE_READONLY;
            let wide = shell::wide(path);
            // SAFETY: `wide` is a NUL-terminated path that outlives the call.
            unsafe { SetFileAttributesW(wide.as_ptr(), cleared) };
        }
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            for child in std::fs::read_dir(path).into_iter().flatten().flatten() {
                visit(&child.path());
            }
        }
    }
    visit(path);
}

/// Asks Windows to delete `path` the next time the PC starts, and says whether
/// it accepted. A folder has no single name to delete at start, so its files
/// and then its folders go, deepest first. Without administrator rights this
/// does nothing, which is why the caller still reports the path.
fn schedule_delete_on_reboot(path: &Path) -> bool {
    let mut folders: Vec<PathBuf> = Vec::new();
    match std::fs::symlink_metadata(path) {
        Err(_) => true,
        Ok(meta) if meta.is_dir() => {
            let mut accepted = true;
            collect_for_reboot(path, &mut folders, &mut accepted);
            // Deepest first: a folder can only go once it is empty.
            folders.sort_by_key(|folder| std::cmp::Reverse(folder.components().count()));
            for folder in folders {
                accepted &= delete_at_reboot(&folder);
            }
            accepted
        }
        Ok(_) => delete_at_reboot(path),
    }
}

fn collect_for_reboot(dir: &Path, folders: &mut Vec<PathBuf>, accepted: &mut bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_for_reboot(&path, folders, accepted);
        } else {
            *accepted &= delete_at_reboot(&path);
        }
    }
    folders.push(dir.to_path_buf());
}

fn delete_at_reboot(path: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let wide = shell::wide(path);
    // SAFETY: `wide` is NUL-terminated; a null destination means "delete".
    unsafe {
        MoveFileExW(
            wide.as_ptr(),
            std::ptr::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        ) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_files_go_and_a_folder_goes_only_once_empty() {
        let root = std::env::temp_dir().join(format!("myle-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("app");
        let kept = root.join("kept");
        let profile = root.join("profile");
        for dir in [&app, &kept, &profile.join("Default")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(app.join("uninstall.exe"), b"").unwrap();
        std::fs::write(kept.join("uninstall.exe"), b"").unwrap();
        std::fs::write(kept.join("mine.txt"), b"").unwrap();
        std::fs::write(profile.join("Default").join("Cookies"), b"").unwrap();

        let left = AfterExit {
            remove: vec![
                app.join("uninstall.exe"),
                kept.join("uninstall.exe"),
                profile.clone(),
                root.join("already-gone"),
            ],
            remove_if_empty: vec![app.clone(), kept.clone()],
            ..AfterExit::default()
        }
        .finish();

        assert!(!app.exists(), "emptied, so removed");
        assert!(!profile.exists());
        assert!(kept.join("mine.txt").exists(), "never touched");
        assert!(!kept.join("uninstall.exe").exists());
        assert!(left.is_empty(), "nothing was left behind: {left:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_read_only_file_does_not_keep_a_folder_alive() {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY;
        let root = std::env::temp_dir().join(format!("myle-cleanup-ro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("data")).unwrap();
        let locked = root.join("data").join("cache.bin");
        std::fs::write(&locked, b"x").unwrap();
        let meta = std::fs::metadata(&locked).unwrap();
        let wide = shell::wide(&locked);
        // SAFETY: `wide` outlives the call.
        unsafe {
            windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(
                wide.as_ptr(),
                meta.file_attributes() | FILE_ATTRIBUTE_READONLY,
            )
        };

        let left = AfterExit {
            remove: vec![root.clone()],
            ..AfterExit::default()
        }
        .finish();

        assert!(!root.exists(), "the read-only attribute was cleared");
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn the_programs_own_file_is_never_listed_for_deletion() {
        let own = std::env::current_exe().unwrap();
        let left = AfterExit {
            remove: vec![own.clone()],
            ..AfterExit::default()
        }
        .finish();
        assert!(left.is_empty(), "a running program cannot delete itself");
    }

    #[test]
    fn an_open_setup_profile_does_not_count_as_an_uninstall_leftover() {
        use std::os::windows::fs::OpenOptionsExt;
        let profile = std::env::temp_dir().join(format!("myle-test-profile-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&profile).unwrap();
        let file = std::fs::OpenOptions::new().write(true).create_new(true).share_mode(0)
            .open(profile.join("held.bin")).unwrap();
        let left = AfterExit {
            temporary: vec![profile.clone()],
            ..AfterExit::default()
        }.finish_with_patience(Duration::ZERO);
        assert!(profile.exists());
        assert!(left.is_empty());
        assert!(!left.queued);
        drop(file);
        std::fs::remove_dir_all(&profile).unwrap();
    }
}
