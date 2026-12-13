//! What MYLE, its setup and its development checks left in `%TEMP%`. Each of
//! them removes its own folder when it ends, but one that was stopped or
//! crashed does not, and a folder holding a browser profile is close to half a
//! gigabyte: 157 of them once took 60 GB. Everything of theirs is named
//! `myle-…`, so that is all this looks at.

use std::path::Path;
use std::time::Duration;

const PREFIX: &str = "myle-";
/// Anything touched more recently may belong to something still running.
const KEEP: Duration = Duration::from_secs(3 * 3600);
/// The start comes first: there can be a lot to delete.
const START_AFTER: Duration = Duration::from_secs(30);

pub fn sweep_later() {
    std::thread::spawn(|| {
        std::thread::sleep(START_AFTER);
        sweep(&std::env::temp_dir(), KEEP);
    });
}

/// Deletes the `myle-…` entries of `temp` untouched for `keep`.
fn sweep(temp: &Path, keep: Duration) {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_string_lossy()
            .to_lowercase()
            .starts_with(PREFIX);
        let old = || {
            entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age >= keep)
        };
        if !ours || !old() {
            continue;
        }
        // Never through a link: what it points to is not ours.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => remove_unused(temp, &entry.path()),
            Ok(kind) if kind.is_file() => {
                let _ = std::fs::remove_file(entry.path());
            }
            _ => {}
        }
    }
}

/// Windows refuses to rename a folder while a program has something in it open,
/// so one that is in use stays whole instead of losing the files that are not.
/// The new name is ours as well: what cannot be deleted now goes another time.
fn remove_unused(temp: &Path, folder: &Path) {
    let claimed = temp.join(format!(
        "{PREFIX}sweeping-{}",
        uuid::Uuid::new_v4().simple()
    ));
    if std::fs::rename(folder, &claimed).is_ok() {
        let _ = std::fs::remove_dir_all(&claimed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_old_folders_of_myle_that_nothing_uses_are_deleted() {
        use std::os::windows::fs::OpenOptionsExt;

        let temp = crate::test_dirs::temp_dir("temp-leftovers");
        for folder in [
            "myle-frame-test-Ab12Cd",
            "MYLE-setup-0123",
            "myle-in-use",
            "mylene-photos",
            "another-app",
        ] {
            let profile = temp.join(folder).join("Default").join("Cache");
            std::fs::create_dir_all(&profile).unwrap();
            std::fs::write(profile.join("data"), "x").unwrap();
        }
        std::fs::write(temp.join("myle-video2x.log"), "x").unwrap();
        // A browser marks some of its files read-only.
        let read_only = temp.join("MYLE-setup-0123/Default/Cache/data");
        let mut permissions = read_only.metadata().unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&read_only, permissions).unwrap();
        let everything = names(&temp);

        sweep(&temp, Duration::from_secs(3600));
        assert_eq!(names(&temp), everything, "all of it is too recent");

        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1) // others may only read it
            .open(temp.join("myle-in-use/Default/Cache/data"))
            .unwrap();
        std::fs::write(temp.join("myle-in-use/free"), "x").unwrap();
        sweep(&temp, Duration::ZERO);
        assert_eq!(names(&temp), ["another-app", "myle-in-use", "mylene-photos"]);
        assert_eq!(names(&temp.join("myle-in-use")), ["Default", "free"]);

        drop(held);
        sweep(&temp, Duration::ZERO);
        assert_eq!(names(&temp), ["another-app", "mylene-photos"]);
    }

    #[test]
    fn a_link_named_like_ours_is_not_followed() {
        let temp = crate::test_dirs::temp_dir("temp-leftovers-link");
        let target = temp.join("photos");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("keep.jpg"), "x").unwrap();
        let linked = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(temp.join("myle-link"))
            .arg(&target)
            .output()
            .unwrap();
        assert!(linked.status.success());
        sweep(&temp, Duration::ZERO);
        assert_eq!(names(&target), ["keep.jpg"]);
    }
}
