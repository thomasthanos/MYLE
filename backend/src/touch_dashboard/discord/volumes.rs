//! How loud everybody is to be, for ever. Discord itself forgets what another
//! program set as soon as that program goes, so MYLE keeps it, by the number
//! of the account and without a name.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use serde::{Deserialize, Serialize};
use super::voice::Sound;

const SCHEMA: u32 = 1;
/// A finger on a slider changes it many times a second.
const SAVE_AFTER: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// `None`: never chosen here, as with one who is only a favourite.
    volume: Option<u16>,
    silenced: bool,
    favourite: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    schema: u32,
    people: BTreeMap<String, Kept>,
}
pub(super) struct Volumes {
    path: Option<PathBuf>,
    people: Mutex<BTreeMap<String, Kept>>,
    waits: AtomicBool,
}
impl Volumes {
    pub(super) fn at(path: Option<PathBuf>) -> Arc<Self> {
        // One that cannot be read is put aside, and the next one begins empty. One that a newer MYLE wrote is left alone.
        let file: File = path.as_deref().and_then(|path| crate::storage::read_json(path).ok().flatten()).unwrap_or_default();
        let known = file.schema <= SCHEMA;
        let people = if known { file.people } else { BTreeMap::new() };
        Arc::new(Self { path: path.filter(|_| known), people: Mutex::new(people), waits: AtomicBool::new(false) })
    }
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Kept>> {
        self.people.lock().unwrap_or_else(|p| p.into_inner())
    }
    /// What somebody is to sound like, if that was ever chosen.
    pub(super) fn of(&self, id: &str) -> Option<Sound> {
        self.lock().get(id).and_then(|kept| kept.volume.map(|volume| Sound { volume, silenced: kept.silenced }))
    }
    pub(super) fn is_favourite(&self, id: &str) -> bool {
        self.lock().get(id).is_some_and(|kept| kept.favourite)
    }
    /// Chosen on the dashboard.
    pub(super) fn choose(self: &Arc<Self>, id: &str, sound: Sound) {
        self.change(id, |kept| (kept.volume, kept.silenced) = (Some(sound.volume), sound.silenced));
    }
    /// Chosen in Discord itself. That one keeps it by itself, so it only matters for whom MYLE would set anew.
    pub(super) fn follow(self: &Arc<Self>, id: &str, sound: Sound) {
        if self.of(id).is_some() {
            self.choose(id, sound);
        }
    }
    pub(super) fn set_favourite(self: &Arc<Self>, id: &str, on: bool) {
        self.change(id, |kept| kept.favourite = on);
    }
    fn change(self: &Arc<Self>, id: &str, change: impl FnOnce(&mut Kept)) {
        let mut people = self.lock();
        let before = people.get(id).copied().unwrap_or_default();
        let mut after = before;
        change(&mut after);
        if after == before {
            return;
        }
        if after == Kept::default() {
            people.remove(id);
        } else {
            people.insert(id.to_owned(), after);
        }
        drop(people);
        if !self.waits.swap(true, Ordering::SeqCst) {
            let all = self.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SAVE_AFTER).await;
                all.save();
            });
        }
    }
    /// What waits to be written, now.
    pub(super) fn save(&self) {
        if !self.waits.swap(false, Ordering::SeqCst) {
            return;
        }
        let file = File { schema: SCHEMA, people: self.lock().clone() };
        if let (Some(path), Ok(bytes)) = (&self.path, serde_json::to_vec_pretty(&file))
            && let Err(error) = crate::game_saves::atomic::write(path, &bytes)
        {
            crate::crash_log::note("Touch Dashboard", &format!("The volumes were not kept: {error}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: Sound = Sound { volume: 130, silenced: false };

    #[test]
    fn what_was_chosen_is_there_after_a_restart() {
        let path = crate::test_dirs::temp_dir("touch-volumes").join("volumes.json");
        let volumes = Volumes::at(Some(path.clone()));
        volumes.choose("20", LOUD);
        volumes.set_favourite("30", true);
        volumes.save();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("130"), "{text}");
        let again = Volumes::at(Some(path));
        assert_eq!((again.of("20"), again.of("30")), (Some(LOUD), None), "a favourite was never given a volume");
        assert!(again.is_favourite("30") && !again.is_favourite("20"));
    }
    #[test]
    fn a_change_in_discord_counts_only_for_whom_myle_would_set_again() {
        let volumes = Volumes::at(None);
        volumes.follow("20", LOUD);
        assert_eq!(volumes.of("20"), None);
        volumes.choose("20", LOUD);
        volumes.follow("20", Sound { volume: 60, silenced: true });
        assert_eq!(volumes.of("20"), Some(Sound { volume: 60, silenced: true }));
        volumes.set_favourite("40", true);
        volumes.set_favourite("40", false);
        assert!(!volumes.lock().contains_key("40"), "nobody is kept for nothing");
    }
    #[test]
    fn a_file_of_a_newer_myle_is_left_as_it_is() {
        let path = crate::test_dirs::temp_dir("touch-volumes-newer").join("volumes.json");
        std::fs::write(&path, r#"{"schema":9,"people":{"20":{"volume":50}}}"#).unwrap();
        let volumes = Volumes::at(Some(path.clone()));
        assert_eq!(volumes.of("20"), None);
        volumes.choose("20", LOUD);
        volumes.save();
        assert_eq!(volumes.of("20"), Some(LOUD), "for now");
        assert!(std::fs::read_to_string(&path).unwrap().contains(r#""schema":9"#));
    }
}
