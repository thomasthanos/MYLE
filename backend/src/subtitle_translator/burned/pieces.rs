//! A new picture for a whole video takes hours. It is written in pieces of a few
//! minutes, which stay when the work is stopped or MYLE closes: the next time it
//! goes on from there. At the end they are joined without being encoded again.
//! What was finished is remembered too, so that asking for it again finds it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use myle_burned::Cover;

use super::video::{Part, Source};
use super::{FADE, Options};
use crate::game_saves::atomic;

const FOLDER: &str = ".unfinished";
/// About how long a piece is, and which part of that its end may move to where no subtitle is shown.
pub(super) const SECONDS: f64 = 240.0;
const AROUND: f64 = 0.25;
/// Raised when the same options give another picture.
const VERSION: u32 = 2;

pub(in super::super) struct Work {
    folder: PathBuf,
}

/// Tells this video with these options from any other.
pub(super) fn key(fingerprint: &str, options: Options) -> String {
    let all = format!("{VERSION}|{fingerprint}|{}|{}|{}", options.read, options.remove, options.clean);
    crate::download::to_hex(&Sha256::digest(all.as_bytes()))[..24].to_owned()
}

impl Work {
    pub(super) fn open(output: &Path, key: &str) -> Result<Self, String> {
        let folder = output.join(FOLDER).join(key);
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        hide(&output.join(FOLDER));
        Ok(Self { folder })
    }

    /// Where a piece is once it is whole, and while it is written.
    pub(super) fn piece(&self, at: usize) -> (PathBuf, PathBuf) {
        (self.folder.join(format!("piece-{at:03}.mkv")), self.folder.join(format!("piece-{at:03}.part.mkv")))
    }

    /// The pieces in their order, each exactly as long as it is in the video.
    pub(super) fn list(&self, source: &Source, parts: &[Part]) -> Result<PathBuf, String> {
        let mut text = String::from("ffconcat version 1.0\n");
        for (at, part) in parts.iter().enumerate() {
            text.push_str(&format!("file 'piece-{at:03}.mkv'\n"));
            if let Some(next) = parts.get(at + 1) {
                text.push_str(&format!("duration {:.3}\n", (source.times[next.from] - source.times[part.from]) as f64 / 1000.0));
            }
        }
        let path = self.folder.join("pieces.ffconcat");
        std::fs::write(&path, text).map_err(|error| error.to_string())?;
        Ok(path)
    }

    pub(super) fn delete(self) {
        let _ = std::fs::remove_dir_all(&self.folder);
        // Only when nothing else is waiting in there.
        if let Some(all) = self.folder.parent() {
            let _ = std::fs::remove_dir(all);
        }
    }
}

/// Deletes what is left of works that will not be gone on with.
pub(in super::super) fn forget(output: &Path) {
    let folder = output.join(FOLDER);
    let Ok(works) = std::fs::read_dir(&folder) else { return };
    for work in works.flatten().filter(|work| work.file_name().to_string_lossy().bytes().all(|c| c.is_ascii_hexdigit())) {
        let _ = std::fs::remove_dir_all(work.path());
    }
    let _ = std::fs::remove_dir(folder);
}

/// Deletes works nobody went on with for two weeks: they can be as large as films.
pub(in super::super) fn sweep(output: &Path) {
    const OLD: std::time::Duration = std::time::Duration::from_secs(14 * 24 * 60 * 60);
    let Ok(works) = std::fs::read_dir(output.join(FOLDER)) else { return };
    for work in works.flatten() {
        let old = work.metadata().and_then(|work| work.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > OLD));
        if old && work.file_name().to_string_lossy().bytes().all(|c| c.is_ascii_hexdigit()) {
            let _ = std::fs::remove_dir_all(work.path());
        }
    }
    let _ = std::fs::remove_dir(output.join(FOLDER));
}

fn hide(folder: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, SetFileAttributesW};
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the path ends with a zero.
    unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN) };
}

/// Where a video is cut: every few minutes, where no subtitle is shown if there is such a place near.
pub(super) fn cuts(source: &Source, covers: &[(u32, u32, &Cover)], seconds: f64) -> Vec<Part> {
    let count = source.times.len();
    let shown = |frame: usize| covers.iter().any(|(first, last, _)| (first.saturating_sub(FADE) as usize..=(last + FADE) as usize).contains(&frame));
    let index = |at: f64| source.times.partition_point(|&time| ((time - source.times[0]) as f64) < at * 1000.0);
    let mut parts = Vec::new();
    let mut from = 0;
    while from < count {
        let begins = source.seconds(from);
        let (wanted, furthest) = (index(begins + seconds), index(begins + seconds * (1.0 + AROUND)));
        // A short rest belongs to the last piece.
        let next = if index(begins + seconds * 1.5) >= count {
            count
        } else {
            let calm = (wanted..furthest).step_by(3).find(|&frame| !shown(frame)).unwrap_or(wanted);
            source.reachable(calm).max(from + 1)
        };
        parts.push(Part { from, count: next - from });
        from = next;
    }
    parts
}

/// The covers of a piece, by the frames of the piece.
pub(super) fn within<'a>(covers: &[(u32, u32, &'a Cover)], part: Part) -> Vec<(u32, u32, &'a Cover)> {
    let (from, to) = (part.from as u32, (part.from + part.count) as u32);
    covers
        .iter()
        .filter(|(first, last, _)| last + FADE >= from && first.saturating_sub(FADE) < to)
        // One that began earlier covers from the first frame on, one that is only fading out may have ended.
        .map(|(first, last, cover)| (first.saturating_sub(from), last.saturating_sub(from), *cover))
        .collect()
}

type Finished = BTreeMap<String, (PathBuf, u64)>;

fn finished(root: &Path) -> Finished {
    std::fs::read(root.join("pictures.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The video that was made with the same options before, if it is still there as it was.
pub(super) fn recall(root: &Path, key: &str) -> Option<PathBuf> {
    finished(root).remove(key).filter(|(path, size)| std::fs::metadata(path).is_ok_and(|file| file.len() == *size)).map(|(path, _)| path)
}

pub(super) fn remember(root: &Path, key: &str, path: &Path) {
    let mut all = finished(root);
    all.retain(|_, (path, _)| path.is_file());
    if let Ok(file) = std::fs::metadata(path) {
        all.insert(key.into(), (path.to_owned(), file.len()));
    }
    if let Ok(bytes) = serde_json::to_vec(&all) {
        let _ = atomic::write(&root.join("pictures.json"), &bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myle_burned::Area;

    #[test]
    fn a_film_is_cut_where_nothing_is_shown_and_no_frame_is_lost() {
        let source = Source::steady(24, 1500);
        let cover = Cover { area: Area { left: 0, right: 2, top: 0, bottom: 2 }, pixels: vec![1; 4] };
        // Shown from 3:55 to 4:10, and from 8:00 for minutes.
        let covers = [(235 * 24, 250 * 24, &cover), (480 * 24, 640 * 24, &cover)];
        let parts = cuts(&source, &covers, SECONDS);
        assert_eq!(parts.iter().map(|part| part.count).sum::<usize>(), 1500 * 24);
        assert!(parts.windows(2).all(|pair| pair[0].from + pair[0].count == pair[1].from));
        let begins: Vec<f64> = parts.iter().map(|part| source.seconds(part.from).round()).collect();
        // At 250 seconds it has faded out. Later a subtitle stands everywhere near: it is cut all the same.
        assert_eq!(begins, [0.0, 250.0, 490.0, 730.0, 970.0, 1210.0]);
        let second = within(&covers, parts[2]);
        assert_eq!(second.iter().map(|(first, last, _)| (*first, *last)).collect::<Vec<_>>(), [(0, 640 * 24 - parts[2].from as u32)]);
        assert_eq!(within(&covers, parts[3]).len(), 0);
    }

    #[test]
    fn what_was_made_is_found_again_only_as_it_was() {
        let root = crate::test_dirs::temp_dir("burned-remembered");
        let made = root.join("Film.clean.mkv");
        std::fs::write(&made, "video").unwrap();
        let options = Options::of(true, false);
        let key = key("film", options);
        assert_ne!(key, super::key("film", Options::of(true, true)));
        remember(&root, &key, &made);
        assert_eq!(recall(&root, &key), Some(made.clone()));
        std::fs::write(&made, "another").unwrap();
        assert_eq!(recall(&root, &key), None);
    }
}
