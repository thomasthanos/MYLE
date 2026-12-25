//! The vault's file on disk. A power cut or a full disk never leaves half of
//! it, and earlier copies stay beside it to go back to: the version before
//! the last change, and the last one of each recent day. A copy is as sealed
//! as the vault it was.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Days whose last version is kept.
const DAYS: usize = 5;
const DAY: u64 = 24 * 60 * 60;

/// Writes the whole file or none of it, and keeps what it held until now.
pub fn write(path: &Path, bytes: &[u8], now: u64) -> Result<(), String> {
    keep_copies(path, now);
    replace(path, bytes)
}

/// Writes the whole file or none of it.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension("tmp");
    let written = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        // On the disk itself before it takes the old one's name: a rename can outlive a power cut that its contents did not.
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    written.map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        error.to_string()
    })
}

/// The file as it is becomes the previous version, and today's copy if there is none yet. Without room for one the
/// change is still saved: it matters more.
fn keep_copies(path: &Path, now: u64) {
    if !path.is_file() {
        return;
    }
    let _ = copy(path, &previous(path));
    keep_today(path, now);
}

/// The file as it is, as today's copy, unless there is one.
pub fn keep_today(path: &Path, now: u64) {
    let today = daily(path, now / DAY);
    if !today.exists() {
        let _ = copy(path, &today);
        for old in dailies(path).into_iter().skip(DAYS) {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Another name for the same file where the disk can do that (nothing to write), a copy of it elsewhere.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_file(to);
    if std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::File::options().write(true).open(to)?.sync_all()
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn beside(path: &Path, name: &str) -> PathBuf {
    path.with_file_name(format!("{}-{name}.vault", stem(path)))
}

fn previous(path: &Path) -> PathBuf {
    beside(path, "previous")
}

/// `day`: since 1970.
fn daily(path: &Path, day: u64) -> PathBuf {
    beside(path, &format!("day-{day}"))
}

/// Where a file that could not be read is put, so it is never written over.
fn damaged(path: &Path) -> PathBuf {
    beside(path, "damaged")
}

/// The days' copies, newest first.
fn dailies(path: &Path) -> Vec<PathBuf> {
    let start = format!("{}-day-", stem(path));
    let Some(entries) = path.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return Vec::new();
    };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let day = name.strip_prefix(&start)?.strip_suffix(".vault")?.parse().ok()?;
            Some((day, entry.path()))
        })
        .collect();
    found.sort_by_key(|(day, _)| std::cmp::Reverse(*day));
    found.into_iter().map(|(_, path)| path).collect()
}

/// Puts the newest copy that `read` accepts in place of a file that is damaged or gone. Answers what it held and when
/// it was saved (seconds since 1970).
pub fn restore<T>(path: &Path, read: impl Fn(&[u8]) -> Option<T>) -> Option<(T, u64)> {
    let copies = std::iter::once(previous(path)).chain(dailies(path));
    for copy in copies {
        let Ok(bytes) = std::fs::read(&copy) else { continue };
        let Some(held) = read(&bytes) else { continue };
        let saved = std::fs::metadata(&copy)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |at| at.as_secs());
        set_aside(path);
        return replace(path, &bytes).is_ok().then_some((held, saved));
    }
    None
}

/// Moves a file that cannot be read out of the way, keeping it.
pub fn set_aside(path: &Path) {
    if path.exists() {
        let _ = std::fs::rename(path, damaged(path));
    }
}

/// The copies kept beside the vault: they open with the master password and the recovery code of their time.
pub fn copies(path: &Path) -> Vec<PathBuf> {
    let mut all = vec![previous(path), damaged(path)];
    all.extend(dailies(path));
    all
}

pub fn forget_copies(path: &Path) {
    for copy in copies(path) {
        let _ = std::fs::remove_file(copy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scene(PathBuf);
    impl Scene {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("myle-store-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.join("passwords.vault")
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> =
                std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }
    impl Drop for Scene {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn whole(bytes: &[u8]) -> Option<String> {
        String::from_utf8(bytes.to_vec()).ok().filter(|text| text.starts_with('v'))
    }

    #[test]
    fn a_change_keeps_the_version_before_it_and_one_a_day() {
        let scene = Scene::new();
        let path = scene.path();
        write(&path, b"v1", 10 * DAY).unwrap();
        assert_eq!(scene.names(), ["passwords.vault"], "nothing before the first version");
        write(&path, b"v2", 10 * DAY).unwrap();
        write(&path, b"v3", 10 * DAY).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"v3");
        assert_eq!(std::fs::read(previous(&path)).unwrap(), b"v2");
        assert_eq!(std::fs::read(daily(&path, 10)).unwrap(), b"v1", "the day's first copy stays");
        for day in 11..20 {
            write(&path, format!("v{day}").as_bytes(), day * DAY).unwrap();
        }
        assert_eq!(dailies(&path).len(), DAYS);
        assert_eq!(dailies(&path)[0], daily(&path, 19), "newest first");
        assert_eq!(std::fs::read(daily(&path, 19)).unwrap(), b"v18", "as it was when the day began");
        assert!(!scene.names().iter().any(|name| name.ends_with(".tmp")));
    }

    #[test]
    fn a_damaged_or_missing_file_comes_back_from_the_newest_good_copy() {
        let scene = Scene::new();
        let path = scene.path();
        write(&path, b"v1", 10 * DAY).unwrap();
        write(&path, b"v2", 11 * DAY).unwrap();
        write(&path, b"v3", 11 * DAY).unwrap();
        std::fs::write(&path, b"\0\0\0").unwrap();
        let (held, saved) = restore(&path, whole).unwrap();
        assert_eq!(held, "v2");
        assert!(saved > 0);
        assert_eq!(std::fs::read(&path).unwrap(), b"v2");
        assert_eq!(std::fs::read(damaged(&path)).unwrap(), b"\0\0\0", "kept, not written over");
        // The previous one is damaged too: the day's.
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(previous(&path)).unwrap();
        std::fs::write(previous(&path), b"half").unwrap();
        assert_eq!(restore(&path, whole).unwrap().0, "v1");
        forget_copies(&path);
        assert_eq!(scene.names(), ["passwords.vault"]);
        std::fs::write(&path, b"").unwrap();
        assert!(restore(&path, whole).is_none());
        assert!(path.exists(), "with nothing to go back to, the file stays as it was");
    }

    #[test]
    fn writing_the_file_never_changes_its_copies() {
        // A copy may be another name of the same file: a write must make a new one, not write into it.
        let scene = Scene::new();
        let path = scene.path();
        write(&path, b"v1", DAY).unwrap();
        write(&path, b"v2", DAY).unwrap();
        replace(&path, b"v3").unwrap();
        assert_eq!(std::fs::read(previous(&path)).unwrap(), b"v1");
    }
}
