//! Every set of profiles that the user has made, for whoever wants one back:
//! the last ten, each in a file of its own. The one that counts now is among
//! them, so that it is still there when the settings cannot be read.
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use super::model::Profile;

/// Beside the one that counts now.
const MOST: usize = 10;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Earlier {
    /// When they were made, in milliseconds since 1970. It tells one from another.
    pub(super) at: u64,
    pub(super) profiles: Vec<Profile>,
}
pub(super) fn folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?.join("internal").join("touch-dashboard").join("earlier"))
}
/// Every file there, the newest first.
fn files(folder: &Path) -> Vec<(u64, PathBuf)> {
    let number = |path: &Path| path.file_name()?.to_str()?.strip_suffix(".json")?.parse().ok();
    let mut files: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| Some((number(&entry.path())?, entry.path()))).collect();
    files.sort_unstable_by(|one, other| other.cmp(one));
    files
}
/// `None`: it makes no sense any more.
fn read(path: &Path) -> Option<Earlier> {
    let mut one: Earlier = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    one.profiles = one.profiles.into_iter().map(Profile::within_bounds).collect();
    Some(one)
}
fn write(folder: &Path, at: u64, profiles: &[Profile]) -> Result<(), String> {
    let text = serde_json::to_vec(&Earlier { at, profiles: profiles.to_vec() }).map_err(|error| error.to_string())?;
    crate::game_saves::atomic::write(&folder.join(format!("{at}.json")), &text)
}
/// Those to go back to from the ones of now, the newest first.
pub(super) fn before(folder: &Path, now: &[Profile]) -> Vec<Earlier> {
    files(folder).iter().filter_map(|(_, path)| read(path)).filter(|one| one.profiles != now).take(MOST).collect()
}
/// `next` is about to take the place of `last`.
pub(super) fn keep(folder: &Path, last: &[Profile], next: &[Profile]) -> Result<(), String> {
    let there = files(folder);
    let holding = |profiles: &[Profile]| there.iter().filter(|(_, path)| read(path).is_some_and(|one| one.profiles == profiles)).collect::<Vec<_>>();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
    // After the newest, also where the clock was put back.
    let at = there.first().map_or(now, |(newest, _)| now.max(newest + 1));
    // Nobody has made the very first ones.
    if holding(last).is_empty() {
        write(folder, at, last)?;
    }
    write(folder, at + 1, next)?;
    // Whoever goes back and forth has each of them once.
    for (_, path) in holding(next) {
        let _ = std::fs::remove_file(path);
    }
    for (_, path) in files(folder).iter().skip(MOST + 1) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::model::tests::profile;

    fn set(id: u32) -> [Profile; 1] {
        [profile(id, "Mine").within_bounds()]
    }

    #[test]
    fn the_last_ten_are_there_and_the_one_of_now() {
        let folder = crate::test_dirs::temp_dir("touch-earlier").join("earlier");
        let ids = |now| before(&folder, &set(now)).into_iter().map(|one| one.profiles[0].id).collect::<Vec<_>>();
        assert!(ids(0).is_empty());
        for id in 1..=13 {
            keep(&folder, &set(id - 1), &set(id)).unwrap();
        }
        assert_eq!(ids(13), (3..=12).rev().collect::<Vec<_>>());
        assert_eq!(ids(99), (4..=13).rev().collect::<Vec<_>>(), "the settings are lost, and the last one is still there");
        assert_eq!(files(&folder).len(), MOST + 1);

        keep(&folder, &set(13), &set(11)).unwrap();
        assert_eq!(ids(11), [13, 12, 10, 9, 8, 7, 6, 5, 4, 3], "the eleventh came again, and is there once");
    }
    #[test]
    fn a_broken_one_is_passed_over() {
        let folder = crate::test_dirs::temp_dir("touch-earlier-broken").join("earlier");
        for id in 1..=4 {
            keep(&folder, &set(id - 1), &set(id)).unwrap();
        }
        std::fs::write(files(&folder)[2].1.as_path(), "{ half").unwrap();
        std::fs::write(folder.join("notes.txt"), "not one of them").unwrap();
        let ids: Vec<_> = before(&folder, &[]).into_iter().map(|one| one.profiles[0].id).collect();
        assert_eq!(ids, [4, 3, 1, 0]);
    }
}
