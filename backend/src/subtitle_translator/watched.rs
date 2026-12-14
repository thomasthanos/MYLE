//! What the user watched and where to go on, kept for the signed-in account:
//! in a file here, and in the account's private row for their other PCs.
//!
//! An episode's place and its watched mark are timed apart, and merging takes
//! the newer of each: an old place on one PC never undoes a mark from another.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use super::{episodes, root};
use crate::account;
use crate::game_saves::atomic;

/// This page's part of the account's row.
const SECTION: &str = "watch";
const FILE: &str = "watched.json";
/// Tells the page and the player that something here changed.
const EVENT: &str = "subtitle-watch-changed";
const KEPT: usize = 2000;
/// The engine reports the very start for a moment before it jumps to the place
/// it was asked for, which must not replace that place.
const START_MS: u64 = 3000;
const REFRESH_EVERY: Duration = Duration::from_secs(30);

/// Times are in milliseconds since 1970; 0 is never.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    position: u64,
    duration: u64,
    /// When the place was last changed.
    at: u64,
    watched: bool,
    /// When `watched` was last set or cleared.
    marked: u64,
}

impl Entry {
    /// Whether anything of it is news to the user.
    fn record(&mut self, position: u64, duration: u64, ended: bool, now: u64) -> bool {
        if !ended && (duration == 0 || position <= START_MS) {
            return false;
        }
        // Only on the way past: an episode unmarked near its end stays so.
        let finished = ended || (past(position, duration, 90) && !past(self.position, self.duration, 90));
        if finished {
            self.watched = true;
            self.marked = now;
        }
        if duration > 0 {
            self.duration = duration;
        }
        self.position = if ended { 0 } else { position };
        self.at = now;
        true
    }

    fn mark(&mut self, watched: bool, now: u64) {
        self.watched = watched;
        self.marked = now;
        if watched {
            self.position = 0;
            self.at = now;
        }
    }

    fn merge(&mut self, other: &Self) {
        if other.at > self.at {
            (self.position, self.duration, self.at) = (other.position, other.duration, other.at);
        }
        if other.marked > self.marked {
            (self.watched, self.marked) = (other.watched, other.marked);
        }
    }

    /// Where to go on; the closing credits are not worth going back to.
    fn resume(&self) -> u64 {
        if past(self.position, self.duration, 97) { 0 } else { self.position }
    }
}

fn past(position: u64, duration: u64, percent: u64) -> bool {
    duration > 0 && position.saturating_mul(100) >= duration.saturating_mul(percent)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preferences {
    speed: f64,
    auto_next: bool,
    #[serde(default)]
    at: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct List {
    episodes: BTreeMap<String, Entry>,
    preferences: Option<Preferences>,
}

impl List {
    /// What is damaged in the account's copy is left out, not the rest with it.
    fn read(section: Option<&Value>) -> Self {
        let part = |name| section.and_then(|section| section.get(name));
        Self {
            episodes: part("episodes")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| Some((key.clone(), Entry::deserialize(value).ok()?)))
                .collect(),
            preferences: part("preferences").and_then(|value| Preferences::deserialize(value).ok()),
        }
    }

    fn merge(&mut self, other: &Self) {
        for (key, entry) in &other.episodes {
            self.episodes.entry(key.clone()).or_default().merge(entry);
        }
        if let Some(theirs) = &other.preferences
            && self.preferences.as_ref().is_none_or(|ours| theirs.at > ours.at)
        {
            self.preferences = Some(theirs.clone());
        }
        if self.episodes.len() > KEPT {
            let mut times: Vec<_> = self
                .episodes
                .iter()
                .map(|(key, entry)| (entry.at.max(entry.marked), key.clone()))
                .collect();
            times.sort_unstable_by(|a, b| b.cmp(a));
            for (_, key) in &times[KEPT..] {
                self.episodes.remove(key);
            }
        }
    }
}

/// One list for each account used on this PC, by user id.
type Saved = HashMap<String, List>;

fn load(file: &Path) -> Saved {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Changes the account's list. Returns it, and whether it became another one.
fn update(file: &Path, user: &str, change: impl FnOnce(&mut List)) -> Result<(List, bool), String> {
    static FILE_LOCK: Mutex<()> = Mutex::new(());
    let _lock = FILE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut saved = load(file);
    let list = saved.entry(user.to_owned()).or_default();
    let before = list.clone();
    change(list);
    let after = list.clone();
    let changed = before != after;
    if changed {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        atomic::write(file, &serde_json::to_vec(&saved).map_err(|error| error.to_string())?)?;
    }
    Ok((after, changed))
}

fn file() -> Result<PathBuf, String> {
    Ok(root()?.join(FILE))
}

fn user(app: &AppHandle) -> Result<String, String> {
    account::user_id(app).ok_or_else(|| "Sign in to keep track of your episodes.".into())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// One exchange with the account at a time.
static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Puts this PC's list together with the account's, on both sides.
async fn send(app: &AppHandle, user: &str) -> Result<(), String> {
    let (ours, _) = update(&file()?, user, |_| {})?;
    let together = Mutex::new(None);
    account::change_section(app, SECTION, |section| {
        // Signed in as someone else meanwhile: their row stays as it is.
        if account::user_id(app).as_deref() != Some(user) {
            return section.unwrap_or(Value::Null);
        }
        let mut list = List::read(section.as_ref());
        list.merge(&ours);
        let value = json!(list);
        *together.lock().unwrap_or_else(PoisonError::into_inner) = Some(list);
        value
    })
    .await?;
    let together = together.into_inner().unwrap_or_else(PoisonError::into_inner);
    if let Some(list) = together {
        take(app, user, &list)?;
    }
    Ok(())
}

/// Takes what is newer in `theirs` into this PC's list.
fn take(app: &AppHandle, user: &str, theirs: &List) -> Result<List, String> {
    let (list, changed) = update(&file()?, user, |list| list.merge(theirs))?;
    if changed {
        let _ = app.emit(EVENT, ());
    }
    Ok(list)
}

async fn receive(app: &AppHandle, user: &str, section: Option<&Value>) -> Result<(), String> {
    let theirs = List::read(section);
    if take(app, user, &theirs)? != theirs {
        send(app, user).await?;
    }
    Ok(())
}

/// Sends soon, without anyone waiting. What cannot be sent now stays in the
/// file, and goes with the next send or the next start.
fn send_soon(app: &AppHandle) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _gate = GATE.lock().await;
        WAITING.store(false, Ordering::Release);
        if let Some(user) = account::user_id(&app) {
            let _ = send(&app, &user).await;
        }
    });
}

/// The account's row was read: after a sign-in, at the start, on "Sync now".
pub(crate) fn account_pulled(app: &AppHandle, row: Option<&Value>) {
    let Some(user) = account::user_id(app) else { return };
    let section = row.and_then(|row| row.get(SECTION)).cloned();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _gate = GATE.lock().await;
        let _ = receive(&app, &user, section.as_ref()).await;
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Watch {
    /// Where to go on, in milliseconds; 0 is from the start.
    resume: u64,
    duration: u64,
    watched: bool,
    at: u64,
    marked: u64,
}

#[derive(Serialize)]
pub(crate) struct WatchList {
    /// One for each path asked about, in their order.
    episodes: Vec<Watch>,
    preferences: Option<Preferences>,
}

#[tauri::command]
pub(crate) async fn subtitle_translator_watch_list(
    app: AppHandle,
    paths: Vec<PathBuf>,
) -> Result<WatchList, String> {
    let (list, _) = update(&file()?, &user(&app)?, |_| {})?;
    Ok(WatchList {
        episodes: paths
            .iter()
            .map(|path| {
                let entry = list.episodes.get(&episodes::watch_key(path)).cloned().unwrap_or_default();
                Watch {
                    resume: entry.resume(),
                    duration: entry.duration,
                    watched: entry.watched,
                    at: entry.at,
                    marked: entry.marked,
                }
            })
            .collect(),
        preferences: list.preferences,
    })
}

#[tauri::command]
pub(crate) async fn subtitle_translator_watch_save(
    app: AppHandle,
    path: PathBuf,
    position: u64,
    duration: u64,
    ended: bool,
    sync: bool,
) -> Result<(), String> {
    let (_, changed) = update(&file()?, &user(&app)?, |list| {
        let key = episodes::watch_key(&path);
        let mut entry = list.episodes.get(&key).cloned().unwrap_or_default();
        if entry.record(position, duration, ended, now_ms()) {
            list.episodes.insert(key, entry);
        }
    })?;
    if changed {
        let _ = app.emit(EVENT, ());
    }
    if sync {
        send_soon(&app);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_watch_mark(
    app: AppHandle,
    path: PathBuf,
    watched: bool,
) -> Result<(), String> {
    update(&file()?, &user(&app)?, |list| {
        list.episodes
            .entry(episodes::watch_key(&path))
            .or_default()
            .mark(watched, now_ms());
    })?;
    let _ = app.emit(EVENT, ());
    send_soon(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn subtitle_translator_watch_preferences(
    app: AppHandle,
    speed: f64,
    auto_next: bool,
) -> Result<(), String> {
    update(&file()?, &user(&app)?, |list| {
        list.preferences = Some(Preferences {
            speed: speed.clamp(0.5, 2.0),
            auto_next,
            at: now_ms(),
        });
    })?;
    send_soon(&app);
    Ok(())
}

/// An episode's progress as the page kept it before there was a list.
#[derive(Deserialize)]
pub(crate) struct Earlier {
    path: PathBuf,
    position: u64,
    percent: u64,
}

/// The oldest time there is, so anything the list knows by itself is newer.
const EARLIER: u64 = 1;

fn import(list: &mut List, earlier: &[Earlier]) {
    for Earlier { path, position, percent } in earlier {
        let watched = *percent >= 90;
        if !watched && *position == 0 {
            continue;
        }
        list.episodes.entry(episodes::watch_key(path)).or_insert_with(|| Entry {
            position: if *percent >= 100 { 0 } else { *position },
            duration: position.saturating_mul(100).checked_div(*percent).unwrap_or(0),
            at: EARLIER,
            watched,
            marked: if watched { EARLIER } else { 0 },
        });
    }
}

#[tauri::command]
pub(crate) async fn subtitle_translator_watch_import(
    app: AppHandle,
    earlier: Vec<Earlier>,
) -> Result<(), String> {
    let (_, changed) = update(&file()?, &user(&app)?, |list| import(list, &earlier))?;
    if changed {
        let _ = app.emit(EVENT, ());
        send_soon(&app);
    }
    Ok(())
}

/// Looks for what another PC did since, at most now and then.
#[tauri::command]
pub(crate) async fn subtitle_translator_watch_refresh(app: AppHandle) -> Result<(), String> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_some_and(|at| at.elapsed() < REFRESH_EVERY) {
            return Ok(());
        }
        *last = Some(Instant::now());
    }
    let _gate = GATE.lock().await;
    let user = user(&app)?;
    let section = account::section(&app, SECTION).await?;
    if account::user_id(&app).as_deref() != Some(&user) {
        return Ok(());
    }
    receive(&app, &user, section.as_ref()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: u64 = 60_000;

    fn list(entries: &[(&str, Entry)]) -> List {
        List {
            episodes: entries.iter().map(|(key, entry)| ((*key).into(), entry.clone())).collect(),
            preferences: None,
        }
    }

    #[test]
    fn an_episode_is_watched_from_ninety_percent_and_stays_so_when_seen_again() {
        let mut entry = Entry::default();
        assert!(entry.record(21 * MINUTE, 24 * MINUTE, false, 10));
        assert!(!entry.watched);
        assert_eq!(entry.resume(), 21 * MINUTE);
        entry.record(22 * MINUTE, 24 * MINUTE, false, 20);
        assert!(entry.watched && entry.marked == 20);
        entry.record(5 * MINUTE, 24 * MINUTE, false, 30);
        assert!(entry.watched && entry.marked == 20);
        assert_eq!(entry.resume(), 5 * MINUTE);
        entry.record(24 * MINUTE - 1, 24 * MINUTE, false, 40);
        assert_eq!(entry.resume(), 0, "not into the last seconds");
    }

    #[test]
    fn the_start_of_a_loading_video_does_not_replace_the_place() {
        let mut entry = Entry { position: 12 * MINUTE, duration: 24 * MINUTE, at: 5, ..Entry::default() };
        let before = entry.clone();
        assert!(!entry.record(0, 24 * MINUTE, false, 10));
        assert!(!entry.record(12 * MINUTE, 0, false, 10));
        assert_eq!(entry, before);
        // The end counts even when the engine has already let go of the video.
        assert!(entry.record(0, 0, true, 20));
        assert_eq!((entry.watched, entry.position, entry.duration), (true, 0, 24 * MINUTE));
    }

    #[test]
    fn an_episode_unmarked_near_its_end_is_not_marked_again_by_playing_on() {
        let mut entry = Entry::default();
        entry.record(22 * MINUTE, 24 * MINUTE, false, 10);
        entry.mark(false, 20);
        entry.record(22 * MINUTE + 4000, 24 * MINUTE, false, 30);
        assert!(!entry.watched);
    }

    #[test]
    fn two_pcs_keep_each_others_episodes_marks_and_places() {
        let finished = Entry { duration: 9, at: 10, watched: true, marked: 10, ..Entry::default() };
        let stale = Entry { position: 5, duration: 9, at: 20, ..Entry::default() };
        let one = list(&[("a", finished), ("b", stale.clone())]);
        let two = list(&[("a", stale.clone()), ("c", stale)]);
        let (mut left, mut right) = (one.clone(), two.clone());
        left.merge(&two);
        right.merge(&one);
        assert_eq!(left, right);
        assert_eq!(left.episodes.len(), 3);
        let a = &left.episodes["a"];
        assert!(a.watched, "an older place elsewhere does not undo the mark");
        assert_eq!(a.position, 5);
    }

    #[test]
    fn only_the_newest_episodes_are_kept() {
        let mut all = List::default();
        let more = List {
            episodes: (0..KEPT as u64 + 5)
                .map(|at| (format!("{at:05}"), Entry { at, ..Entry::default() }))
                .collect(),
            preferences: None,
        };
        all.merge(&more);
        assert_eq!(all.episodes.len(), KEPT);
        assert!(!all.episodes.contains_key("00004") && all.episodes.contains_key("00005"));
    }

    #[test]
    fn the_accounts_copy_survives_the_round_trip_and_damage_to_one_episode() {
        let mut ours = list(&[("a", Entry { at: 4, position: 7, ..Entry::default() })]);
        ours.preferences = Some(Preferences { speed: 1.25, auto_next: false, at: 3 });
        let mut section = json!(ours);
        assert_eq!(List::read(Some(&section)), ours);
        section["episodes"]["b"] = json!("broken");
        assert_eq!(List::read(Some(&section)), ours);
        assert_eq!(List::read(Some(&Value::Null)), List::default());
        assert_eq!(List::read(None), List::default());
    }

    #[test]
    fn earlier_progress_is_taken_over_without_replacing_anything() {
        let earlier = |path: &str, position, percent| Earlier { path: path.into(), position, percent };
        let known = Entry { at: 50, position: 9, ..Entry::default() };
        let mut all = list(&[(&episodes::watch_key(Path::new(r"C:\Show - 03.mkv")), known.clone())]);
        import(&mut all, &[
            earlier(r"C:\Show - 01.mkv", 0, 100),
            earlier(r"C:\Show - 02.mkv", 600, 50),
            earlier(r"C:\Show - 03.mkv", 600, 50),
            earlier(r"C:\Show - 04.mkv", 0, 0),
            earlier(r"C:\Show - 05.mkv", 4000, 0),
        ]);
        let of = |number| all.episodes.get(&episodes::watch_key(Path::new(&format!(r"D:\Show - {number}.mkv"))));
        assert!(of("01").unwrap().watched);
        assert_eq!((of("02").unwrap().position, of("02").unwrap().duration), (600, 1200));
        assert_eq!(of("03"), Some(&known));
        assert_eq!(of("04"), None);
        assert_eq!(of("05").unwrap().resume(), 4000);
    }

    #[test]
    fn each_account_has_its_own_list_on_this_pc() {
        let file = crate::test_dirs::temp_dir("watched").join("new").join(FILE);
        let add = |list: &mut List| {
            list.episodes.insert("a".into(), Entry::default());
        };
        assert!(update(&file, "first", add).unwrap().1);
        assert!(!update(&file, "first", add).unwrap().1);
        assert_eq!(update(&file, "second", |_| {}).unwrap().0, List::default());
        assert_eq!(update(&file, "first", |_| {}).unwrap().0.episodes.len(), 1);
    }
}
