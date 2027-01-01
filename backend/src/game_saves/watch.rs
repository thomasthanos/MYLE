//! Whether a background check is worth its while. It starts three heavy
//! processes, so it waits until something in a known save folder was written,
//! and never runs while a game does.
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use super::models::GameSavesScan;
use super::settings;
use super::state::GameSavesState;

/// It looks anyway after this long: saves in the registry, or backups another PC made, do not show here.
const ANYWAY_AFTER: Duration = Duration::from_secs(3 * 60 * 60);
/// A folder with more files than this is not counted to the end: only the time above decides for it.
const AT_MOST: usize = 20_000;

/// A folder as it was: whatever is written, added or deleted in it changes this.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Stamp {
    files: usize,
    bytes: u64,
    newest: Option<SystemTime>,
}
pub(crate) type Stamps = HashMap<String, Option<Stamp>>;
struct Seen {
    stamps: Stamps,
    /// The last scheduled backup by then: a newer one changes what is backed up.
    scheduled: Option<u64>,
    at: Instant,
}
/// The save folders as the last scan found them.
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// Read from the folders' own lists: nothing is opened, no folder is held, and a file that is only in the cloud stays there.
fn stamp(path: &Path) -> Option<Stamp> {
    let mut stamp = Stamp::default();
    let mut add = |meta: &std::fs::Metadata| {
        stamp.files += 1;
        stamp.bytes += meta.len();
        stamp.newest = stamp.newest.max(meta.modified().ok());
        stamp.files <= AT_MOST
    };
    let mut folders = vec![path.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            if let Ok(meta) = std::fs::metadata(&folder) {
                add(&meta);
            }
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                folders.push(entry.path());
            } else if !add(&meta) {
                return None;
            }
        }
    }
    Some(stamp)
}
fn paths(scan: &GameSavesScan) -> impl Iterator<Item = &String> {
    scan.on_this_pc.iter().flat_map(|game| &game.paths)
}
/// The save folders of a scan, as they are now.
pub(crate) fn look(scan: &GameSavesScan) -> Stamps {
    paths(scan).map(|path| (path.clone(), stamp(Path::new(path)))).collect()
}
/// After a scan. `before`: how the folders were as it began, so what a game wrote meanwhile still counts as new.
pub(crate) fn remember(before: &Stamps, scan: &GameSavesScan, scheduled: Option<u64>) {
    let stamps = paths(scan)
        .map(|path| (path.clone(), before.get(path).copied().unwrap_or_else(|| stamp(Path::new(path)))))
        .collect();
    *SEEN.lock().unwrap_or_else(|p| p.into_inner()) = Some(Seen { stamps, scheduled, at: Instant::now() });
}
fn changed(scan: &GameSavesScan, scheduled: Option<u64>) -> bool {
    let seen = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    seen.as_ref().is_none_or(|seen| seen.scheduled != scheduled || seen.at.elapsed() > ANYWAY_AFTER || seen.stamps != look(scan))
}
/// A program that fills the screen: a game, a film.
pub(crate) fn full_screen() -> bool {
    use windows_sys::Win32::UI::Shell::{QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    let mut state = 0;
    // SAFETY: fills in one number.
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// The game that Steam has open, by its number there.
pub(crate) fn steam_app() -> Option<u32> {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .and_then(|key| key.get_value::<u32, _>("RunningAppID"))
        .ok()
        .filter(|id| *id != 0)
}
/// Whether Steam has a game open.
pub(crate) fn steam_game() -> bool {
    steam_app().is_some()
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    playing: bool,
    changed: bool,
}
/// Asked every few minutes; costs a few milliseconds.
#[tauri::command]
pub async fn game_saves_watch(app: AppHandle, state: State<'_, GameSavesState>) -> Result<Watch, String> {
    let scan = state.cached_scan();
    // Steam names the games MYLE itself keeps open (Steam Automation) as well: those are not played.
    let idling = app.state::<crate::steam_automation::commands::SteamAutomationState>().is_idling();
    tauri::async_runtime::spawn_blocking(move || {
        if full_screen() || steam_game() && !idling {
            return Ok(Watch { playing: true, changed: false });
        }
        let scheduled = settings::load(&app)?.last_scheduled_attempt;
        Ok(Watch { playing: false, changed: scan.is_none_or(|scan| changed(&scan, scheduled)) })
    })
    .await
    .map_err(|error| error.to_string())?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_written_added_or_deleted_save_asks_for_a_check() {
        let dir = crate::test_dirs::temp_dir("saves-watch");
        let (saves, other) = (dir.join("saves"), dir.join("other"));
        std::fs::create_dir_all(saves.join("slot 1")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(saves.join("slot 1").join("a.sav"), "one").unwrap();
        let game = |id: &str, folder: &Path| -> super::super::models::GameSaveEntry {
            serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "status": "backedUp", "platformBadges": [], "fileCount": 1, "totalBytes": 3,
                "lastSaveAt": null, "lastBackupAt": null, "paths": [folder.to_string_lossy()], "autoBackup": true,
                "hasLocalData": true, "hasBackup": true, "error": null, "snapshots": [],
            }))
            .unwrap()
        };
        let scan = GameSavesScan { on_this_pc: vec![game("one", &saves), game("two", &other)], ..Default::default() };
        assert!(changed(&scan, None), "nothing was looked at yet");
        remember(&look(&scan), &scan, None);
        assert!(!changed(&scan, None));
        assert!(changed(&scan, Some(7)), "a scheduled backup ran meanwhile");
        // Written while the scan ran: its first look decides.
        let before = look(&scan);
        std::fs::write(saves.join("slot 1").join("a.sav"), "one more").unwrap();
        remember(&before, &scan, None);
        assert!(changed(&scan, None));
        remember(&look(&scan), &scan, None);
        std::fs::write(other.join("new.sav"), "x").unwrap();
        assert!(changed(&scan, None));
        remember(&look(&scan), &scan, None);
        std::fs::remove_file(other.join("new.sav")).unwrap();
        assert!(changed(&scan, None));
        // A game with no folder on this PC any more changes nothing by itself.
        std::fs::remove_dir_all(&other).unwrap();
        remember(&look(&scan), &scan, None);
        assert!(!changed(&scan, None));
    }
}
