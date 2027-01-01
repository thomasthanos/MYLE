//! Which profile is shown: the one that was chosen, or the one of the game
//! that runs. And what both windows do with profiles.
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;
use myle_sensors::{Kind, Shown};
use super::earlier::{self, Earlier};
use super::fans::{Names, tidy};
use super::model::{Game, MOST_PROFILES, Profile};
use super::store::{self, Options};
use super::{CHANGED, Dashboard, sensors};
use crate::game_saves::{atomic, detection, watch};

/// A game is looked for so often, while somebody sees the dashboard.
const LOOK_EVERY: Duration = Duration::from_secs(3);
/// What a file of layouts says about itself.
const WHAT: &str = "MYLE Touch Dashboard";
const SCHEMA: u32 = 1;
const MOST_BYTES: u64 = 1024 * 1024;
const FILTER: (&str, &[&str]) = ("Layouts of the Touch Dashboard", &["json"]);
const ENOUGH: &str = "There are enough profiles. Delete one first.";

#[derive(Default)]
pub(super) struct Profiles {
    /// Goes up with every change, so that each window asks for them anew.
    version: AtomicU32,
    watch: Mutex<Watch>,
}
/// The number of each, and its games.
type Wanted = Vec<(u32, Vec<Game>)>;
#[derive(Default)]
struct Watch {
    /// As they were read last: the one that was chosen, and the games of each.
    known: Option<(u32, Wanted)>,
    looked: Option<Instant>,
    /// The game that runs, and the profile that it brings up.
    game: Option<(Game, u32)>,
    /// Another one was chosen by hand while this game ran. That counts until it has ended.
    held: Option<Game>,
}
impl Watch {
    fn known(&mut self) -> &(u32, Wanted) {
        self.known.get_or_insert_with(|| {
            let settings = store::load();
            (settings.profile, settings.profiles.into_iter().map(|profile| (profile.id, profile.when)).collect())
        })
    }
    fn saw(&mut self, game: Option<(Game, u32)>) {
        if game.as_ref().map(|(game, _)| game) != self.held.as_ref() {
            self.held = None;
        }
        self.game = game;
    }
    fn shown(&mut self) -> u32 {
        match &self.game {
            Some((game, profile)) if self.held.as_ref() != Some(game) => *profile,
            _ => self.known().0,
        }
    }
    /// By hand. `false`: it is the one that the game brings up, so nothing is to be remembered.
    fn choose(&mut self, id: u32) -> bool {
        let its_own = self.game.as_ref().is_some_and(|(_, profile)| *profile == id);
        self.held = self.game.as_ref().filter(|_| !its_own).map(|(game, _)| game.clone());
        !its_own
    }
}
/// The first profile with a game that runs.
fn found(profiles: &[(u32, Vec<Game>)], steam: Option<u32>, runs: impl Fn(&str) -> bool) -> Option<(Game, u32)> {
    profiles.iter().find_map(|(id, when)| {
        let game = when.iter().find(|game| (game.steam.is_some() && game.steam == steam) || game.program.as_deref().is_some_and(&runs))?;
        Some((game.clone(), *id))
    })
}

impl Profiles {
    fn watch(&self) -> MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(|p| p.into_inner())
    }
    /// The one to be shown, and how often they have changed. Once in a while it looks for a game.
    pub(super) fn now(&self, app: &AppHandle) -> (u32, u32) {
        let mut watch = self.watch();
        if watch.looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY) {
            watch.looked = Some(Instant::now());
            let programs = OnceCell::new();
            let runs = |name: &str| {
                let all = || crate::processes::all().unwrap_or_default().into_iter().map(|process| process.name.to_lowercase()).collect::<BTreeSet<_>>();
                programs.get_or_init(all).contains(&name.to_lowercase())
            };
            let game = found(&watch.known().1, steam_game(app), runs);
            watch.saw(game);
        }
        (watch.shown(), self.version.load(Ordering::SeqCst))
    }
}
/// The one that Steam has open. It names those that MYLE itself keeps open as well, and nobody plays these.
fn steam_game(app: &AppHandle) -> Option<u32> {
    watch::steam_app().filter(|_| !app.state::<crate::steam_automation::commands::SteamAutomationState>().is_idling())
}
/// They are different now, or another one is chosen.
fn changed(app: &AppHandle) {
    let state = app.state::<Dashboard>();
    state.profiles.version.fetch_add(1, Ordering::SeqCst);
    let mut watch = state.profiles.watch();
    (watch.known, watch.looked) = (None, None);
    drop(watch);
    state.feed.say_now();
    let _ = app.emit_to("main", CHANGED, ());
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Layouts {
    profiles: Vec<Profile>,
    /// The one that is shown.
    profile: u32,
    version: u32,
    /// It runs, and no profile is for it.
    game: Option<Game>,
    /// The settings could not be read, so these are new ones. The ones before are among the earlier ones.
    lost: bool,
    options: Options,
    fans: Names,
}
pub(super) fn layouts(app: &AppHandle) -> Layouts {
    let state = app.state::<Dashboard>();
    let (profile, version) = state.profiles.now(app);
    let settings = store::load();
    let steam = steam_game(app).filter(|id| !settings.profiles.iter().flat_map(|profile| &profile.when).any(|game| game.steam == Some(*id)));
    let game = steam.and_then(|id| library().into_iter().find(|game| game.steam == Some(id)));
    Layouts { profiles: settings.profiles, profile, version, game, lost: store::is_lost(), options: settings.options.within_bounds(), fans: settings.fans }
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_layouts(app: AppHandle) -> Layouts {
    layouts(&app)
}
/// In the place of the one with its number, or as a new one.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_save_profile(app: AppHandle, profile: Profile) -> Result<(), String> {
    let profile = profile.within_bounds();
    store::try_change(|settings| {
        match settings.profiles.iter().position(|one| one.id == profile.id) {
            Some(at) => settings.profiles[at] = profile,
            None if settings.profiles.len() < MOST_PROFILES => settings.profiles.push(profile),
            None => return Err(ENOUGH.into()),
        }
        Ok(())
    })?;
    changed(&app);
    Ok(())
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_remove_profile(app: AppHandle, id: u32) -> Result<(), String> {
    store::try_change(|settings| {
        if settings.profiles.len() < 2 {
            return Err("The last profile stays.".into());
        }
        settings.profiles.retain(|profile| profile.id != id);
        Ok(())
    })?;
    changed(&app);
    Ok(())
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_choose_profile(app: AppHandle, id: u32) -> Result<(), String> {
    if app.state::<Dashboard>().profiles.watch().choose(id) {
        store::change(|settings| settings.profile = id)?;
    }
    changed(&app);
    Ok(())
}
/// The ones to go back to. Whoever has seen them need not be told any more that the settings were lost.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_earlier(app: AppHandle) -> Result<Vec<Earlier>, String> {
    if store::is_lost() && store::change(|settings| settings.lost = false).is_ok() {
        changed(&app);
    }
    Ok(earlier::before(&earlier::folder()?, &store::load().profiles))
}
/// All profiles as they were then. The ones of now can be had back in the same way.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_restore(app: AppHandle, at: u64) -> Result<(), String> {
    let before = earlier::before(&earlier::folder()?, &[]).into_iter().find(|one| one.at == at).ok_or("That one is not there any more.")?;
    store::change(|settings| settings.profiles = before.profiles)?;
    changed(&app);
    Ok(())
}

/// What could bring up a profile.
#[derive(Serialize)]
pub(crate) struct Games {
    /// Programs with a window, and the game that Steam has open.
    running: Vec<Game>,
    /// What Steam has on this PC.
    steam: Vec<Game>,
}
#[tauri::command(async)]
pub(crate) fn touch_dashboard_games(app: AppHandle) -> Games {
    let steam = library();
    let open = steam_game(&app).and_then(|id| steam.iter().find(|game| game.steam == Some(id)).cloned());
    Games { running: open.into_iter().chain(open_programs()).collect(), steam }
}
/// The games that Steam has installed, by their names.
fn library() -> Vec<Game> {
    let steam = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").and_then(|key| key.get_value::<String, _>("SteamPath"));
    let Ok(steam) = steam else { return Vec::new() };
    let folders = std::fs::read_to_string(Path::new(&steam).join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut games: Vec<_> = detection::parse_library_paths(&folders).iter().flat_map(|folder| std::fs::read_dir(Path::new(folder).join("steamapps")).into_iter().flatten().flatten())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("appmanifest_"))
        .filter_map(|entry| installed(&std::fs::read_to_string(entry.path()).ok()?))
        .collect();
    games.sort_by_cached_key(|game| game.name.to_lowercase());
    games
}
/// The game that one of Steam's own notes is about, if it is on this PC. What only helps games to run is none.
fn installed(note: &str) -> Option<Game> {
    let value = |key: &str| note.lines().find_map(|line| line.trim().strip_prefix(&format!("\"{key}\""))?.trim().strip_prefix('"')?.strip_suffix('"').map(str::to_owned));
    // One that is only wanted has no size yet. And where Steam has not noted a name, its folder has one.
    if value("SizeOnDisk").is_some_and(|size| size == "0") {
        return None;
    }
    let name = value("name").filter(|name| !name.starts_with("appid_")).or_else(|| value("installdir"))?;
    let game = Game { steam: Some(value("appid")?.parse().ok()?), program: None, name };
    Some(game).filter(|game| !["Steamworks", "Steam Linux Runtime", "Proton "].iter().any(|helper| game.name.starts_with(helper)))
}
/// The programs with a window, by their names. Windows' own are no games.
fn open_programs() -> Vec<Game> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut programs = BTreeMap::new();
    for process in crate::processes::all().unwrap_or_default() {
        let name = process.name.to_lowercase();
        if process.id != std::process::id()
            && !programs.contains_key(&name)
            && crate::processes::program_of(process.id).is_some_and(|path| !path.starts_with(&windows))
            && crate::shown_window::has_shown_window(process.id)
        {
            programs.insert(name, Game { steam: None, name: process.name.trim_end_matches(".exe").into(), program: Some(process.name) });
        }
    }
    programs.into_values().collect()
}
/// What the PC does, for the editor on MYLE's page: while it asks every second.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_devices(state: State<'_, Dashboard>, kinds: Vec<Kind>) -> Vec<Shown> {
    sensors::begin();
    state.looks.now(&kinds)
}

/// Layouts that go anywhere.
#[derive(Serialize, Deserialize)]
struct Given {
    what: String,
    schema: u32,
    profiles: Vec<Profile>,
}
/// Nothing of Discord, of this PC's devices or of its folders is in it: a profile knows none of that but its devices, and these become numbers.
fn to_give_away(profiles: Vec<Profile>, devices: &[(Kind, String)]) -> Result<String, String> {
    let given = Given { what: WHAT.into(), schema: SCHEMA, profiles: profiles.into_iter().map(|profile| profile.given_away(devices)).collect() };
    serde_json::to_string_pretty(&given).map_err(|error| error.to_string())
}
fn from_outside(text: &str) -> Result<Vec<Profile>, String> {
    const NOT_OURS: &str = "That file has no layouts of the Touch Dashboard.";
    let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| NOT_OURS)?;
    if value["what"] != WHAT {
        return Err(NOT_OURS.into());
    }
    if value["schema"].as_u64().is_none_or(|schema| schema > SCHEMA.into()) {
        return Err("A newer MYLE wrote that file. Update MYLE to use it.".into());
    }
    let given: Given = serde_json::from_value(value).map_err(|_| "That file is damaged, so nothing was taken from it.")?;
    if given.profiles.is_empty() { Err(NOT_OURS.into()) } else { Ok(given.profiles.into_iter().take(MOST_PROFILES).map(Profile::within_bounds).collect()) }
}
fn certain(profiles: &[Profile]) -> Vec<Kind> {
    Kind::ALL.into_iter().filter(|kind| profiles.iter().any(|profile| profile.certain().contains(kind))).collect()
}
/// `false`: the user thought better of it.
#[tauri::command]
pub(crate) async fn touch_dashboard_export(app: AppHandle) -> Result<bool, String> {
    off_the_runtime(move || {
        let Some(path) = app.dialog().file().set_title("Save the layouts").set_file_name("Touch Dashboard layouts.json").add_filter(FILTER.0, FILTER.1).blocking_save_file() else { return Ok(false) };
        let profiles = store::load().profiles;
        let devices = app.state::<Dashboard>().looks.devices(&certain(&profiles));
        let path = path.into_path().map_err(|error| error.to_string())?;
        // In one go: a file that was there before is whole until then.
        atomic::write(&path, to_give_away(profiles, &devices)?.as_bytes()).map_err(|error| format!("The file could not be written: {error}"))?;
        Ok(true)
    })
    .await
}
/// What is in a file that the user picks. Nothing of it counts yet: the page shows it first.
#[tauri::command]
pub(crate) async fn touch_dashboard_import(app: AppHandle) -> Result<Option<Vec<Profile>>, String> {
    off_the_runtime(move || {
        let Some(path) = app.dialog().file().set_title("Open layouts").add_filter(FILTER.0, FILTER.1).blocking_pick_file() else { return Ok(None) };
        let path = path.into_path().map_err(|error| error.to_string())?;
        let unread = |error: std::io::Error| format!("The file could not be read: {error}");
        if std::fs::metadata(&path).map_err(unread)?.len() > MOST_BYTES {
            return Err("That file is too large to be one of layouts.".into());
        }
        from_outside(&std::fs::read_to_string(&path).map_err(unread)?).map(Some)
    })
    .await
}
/// They go beside the ones that are there, whatever their numbers and names.
#[tauri::command(async)]
pub(crate) fn touch_dashboard_add_profiles(app: AppHandle, profiles: Vec<Profile>) -> Result<(), String> {
    let devices = app.state::<Dashboard>().looks.devices(&certain(&profiles));
    store::try_change(|settings| {
        for profile in profiles {
            if settings.profiles.len() >= MOST_PROFILES {
                return Err(ENOUGH.into());
            }
            let profile = beside(&settings.profiles, profile.at_home(&devices).within_bounds());
            settings.profiles.push(profile);
        }
        Ok(())
    })?;
    changed(&app);
    Ok(())
}
/// With a number and a name of its own.
fn beside(there: &[Profile], mut profile: Profile) -> Profile {
    profile.id = there.iter().map(|one| one.id).max().unwrap_or_default().saturating_add(1);
    let wanted = profile.name.clone();
    for again in 2.. {
        if there.iter().all(|one| one.name != profile.name) {
            break;
        }
        // Short enough for the number to be there as well.
        profile.name = tidy(&wanted.chars().take(20).chain(format!(" {again}").chars()).collect::<String>()).unwrap_or_default();
    }
    profile
}
async fn off_the_runtime<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::model::tests::profile;

    fn steam(id: u32) -> Game {
        Game { steam: Some(id), name: id.to_string(), ..Game::default() }
    }
    fn program(name: &str) -> Game {
        Game { program: Some(name.into()), name: name.into(), ..Game::default() }
    }

    #[test]
    fn a_game_is_found_by_steams_number_or_by_its_program() {
        let profiles = [(1, vec![]), (2, vec![steam(10), program("Valorant.exe")]), (3, vec![steam(20), steam(10)])];
        let found = |steam, running: &[&str]| found(&profiles, steam, |name| running.iter().any(|one| one.eq_ignore_ascii_case(name))).map(|(game, id)| (id, game.name));
        assert_eq!(found(None, &[]), None);
        assert_eq!(found(Some(99), &["explorer.exe"]), None, "a game that nobody has asked about");
        assert_eq!(found(Some(10), &[]), Some((2, "10".into())), "the first one that wants it");
        assert_eq!(found(Some(20), &[]), Some((3, "20".into())));
        assert_eq!(found(Some(20), &["VALORANT.exe"]), Some((2, "Valorant.exe".into())));
    }
    #[test]
    fn what_was_chosen_by_hand_counts_until_the_game_has_ended() {
        let mut watch = Watch { known: Some((1, Vec::new())), ..Watch::default() };
        assert_eq!(watch.shown(), 1);
        let hades = Some((steam(10), 2));
        watch.saw(hades.clone());
        assert_eq!(watch.shown(), 2, "it comes up by itself");

        assert!(watch.choose(3));
        watch.known = Some((3, Vec::new()));
        watch.saw(hades.clone());
        assert_eq!(watch.shown(), 3, "and waits while the same game runs");
        assert!(!watch.choose(2), "back to the one of the game: the one before it is not forgotten");
        assert_eq!(watch.shown(), 2);

        watch.choose(3);
        watch.saw(None);
        assert_eq!(watch.shown(), 3);
        watch.saw(hades.clone());
        assert_eq!(watch.shown(), 2, "the next time it comes up again");
        watch.choose(3);
        watch.saw(Some((program("other.exe"), 4)));
        assert_eq!(watch.shown(), 4, "another game has its own");
        // By hand while nothing runs, and then a game.
        watch.saw(None);
        assert!(watch.choose(1));
        watch.saw(hades);
        assert_eq!(watch.shown(), 2);
    }
    #[test]
    fn steams_notes_name_the_games_and_not_their_helpers() {
        let sized = |id: &str, name: &str, size: &str| format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"its folder\"\n\t\"SizeOnDisk\"\t\t\"{size}\"\n}}\n");
        let note = |id: &str, name: &str| sized(id, name, "1231658591");
        assert_eq!(installed(&note("1145350", "Hades II")), Some(Game { steam: Some(1_145_350), program: None, name: "Hades II".into() }));
        for helper in ["Steamworks Common Redistributables", "Proton 9.0", "Steam Linux Runtime 3.0 (sniper)"] {
            assert_eq!(installed(&note("228980", helper)), None);
        }
        assert_eq!((installed(""), installed(&note("x", "y"))), (None, None));
        assert!(installed(&note("2", "Protonium")).is_some());
        assert_eq!(installed(&note("431960", "appid_431960")).unwrap().name, "its folder");
        assert_eq!(installed(&sized("3", "Wanted, not there yet", "0")), None);
    }
    #[test]
    fn a_file_to_give_away_has_nothing_of_this_pc_or_of_discord() {
        // Everything the dashboard knows that is the user's alone, beside the profiles.
        let mut settings = serde_json::to_value(store::Settings::default()).unwrap();
        settings["screen"] = r"\\?\DISPLAY#LEN1086#4&2c97a94a&0&UID49#{e6f07b5f}".into();
        settings["fans"] = serde_json::json!({ "1": "Over Maria's desk" });
        settings["channels"] = serde_json::json!([{ "id": "812345678901234567", "name": "Secret channel", "server": "Family" }]);
        settings["profiles"] = serde_json::to_value([profile(1, "Everyday"), profile(2, "Hades")]).unwrap();
        let settings: store::Settings = serde_json::from_value(settings).unwrap();
        let profiles: Vec<_> = settings.profiles.into_iter().map(Profile::within_bounds).collect();
        let devices = [(Kind::Disk, "disk:a".to_owned()), (Kind::Disk, "disk:b".to_owned()), (Kind::Disk, "disk:c".to_owned())];
        let text = to_give_away(profiles.clone(), &devices).unwrap();
        for private in ["DISPLAY", "UID49", "Maria", "8123456", "Secret", "Family", "disk:", r":\\", "Users"] {
            assert!(!text.contains(private), "{private} is in it: {text}");
        }
        let back = from_outside(&text).unwrap();
        assert_eq!(back.into_iter().map(|profile| profile.at_home(&devices)).collect::<Vec<_>>(), profiles, "and nothing else is missing");
    }
    #[test]
    fn only_a_file_of_layouts_is_taken() {
        for (other, why) in [
            ("", "has no layouts"), ("[]", "has no layouts"), (r#"{"apps":["x"]}"#, "has no layouts"), (r#"{"what":"MYLE Touch Dashboard","schema":1,"profiles":[]}"#, "has no layouts"),
            (r#"{"what":"MYLE Touch Dashboard","schema":2,"profiles":7}"#, "newer"), (r#"{"what":"MYLE Touch Dashboard","profiles":[{}]}"#, "newer"),
            (r#"{"what":"MYLE Touch Dashboard","schema":1,"profiles":[{"pages":7}]}"#, "damaged"),
        ] {
            assert!(from_outside(other).unwrap_err().contains(why), "{other}");
        }
        let sparse = from_outside("\u{feff}{\"what\":\"MYLE Touch Dashboard\",\"schema\":1,\"profiles\":[{}]}").unwrap();
        assert_eq!((sparse.len(), sparse[0].name.as_str()), (1, "Profile"));
    }
    #[test]
    fn what_comes_from_a_file_goes_beside_the_others() {
        let mut there = vec![profile(1, "Everyday"), profile(7, "Hades")];
        for expected in ["Hades 2", "Hades 3"] {
            there.push(beside(&there, profile(1, "Hades")));
            assert_eq!((there.last().unwrap().name.as_str(), there.last().unwrap().id as usize), (expected, there.len() + 5));
        }
        let long = "N".repeat(24);
        let second = beside(&[profile(1, &long)], profile(1, &long));
        assert_eq!(second.name, format!("{} 2", "N".repeat(20)));
    }
}
