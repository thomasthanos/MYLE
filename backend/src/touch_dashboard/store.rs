//! What the dashboard remembers, in `touch-dashboard.json` beside MYLE's
//! other settings. Its profiles are kept a second time (`earlier`).
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use super::discord::{Favourite, MOST_FAVOURITES, Shows};
use super::fans::{self, Names};
use super::model::{MOST_PROFILES, Profile};
use super::earlier;

const FILE: &str = "touch-dashboard.json";
const SCHEMA: u32 = 1;
const WORD: usize = 64;
const DARKEST: u8 = 80;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Settings {
    schema: u32,
    /// The screen the user chose, by its device path. Without one it is found by itself.
    pub(super) screen: Option<String>,
    /// The one it was on last.
    pub(super) last: Option<String>,
    pub(super) open_with_windows: bool,
    /// MYLE starts with Windows only since the switch above was turned on, so it stops with it.
    pub(super) made_startup: bool,
    pub(super) options: Options,
    /// Discord's channels that are one tap away.
    pub(super) channels: Vec<Favourite>,
    /// MYLE Sensors may be asked, once it is approved.
    pub(super) temperatures: bool,
    /// What the user calls the fans that are plugged into the board.
    pub(super) fans: Names,
    /// The one that was chosen by hand. There is always one.
    pub(super) profile: u32,
    pub(super) profiles: Vec<Profile>,
    /// The file before this one made no sense, and nobody has looked at the earlier layouts since.
    pub(super) lost: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { schema: SCHEMA, screen: None, last: None, open_with_windows: false, made_startup: false, options: Options::default(), channels: Vec::new(), temperatures: true, fans: Names::new(), profile: 1, profiles: vec![Profile::first()], lost: false }
    }
}

/// What is chosen on the dashboard itself. The page knows what the words mean
/// (`frontend/touch-dashboard/options.ts`), and takes its own first one for one it does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Options {
    text: String,
    fahrenheit: bool,
    /// Network speeds in bits.
    bits: bool,
    /// Milliseconds from one reading to the next.
    pace: u32,
    /// How much darker the screen is, in percent.
    dim: u8,
    /// The graphics card that counts. Without one it is the one with the most memory.
    card: Option<String>,
    /// MYLE stays connected to Discord while the dashboard is closed: Discord forgets the volumes otherwise.
    keep: bool,
    /// How much is shown of who writes to you.
    messages: String,
}
impl Default for Options {
    fn default() -> Self {
        Self { text: String::new(), fahrenheit: false, bits: false, pace: 1000, dim: 0, card: None, keep: true, messages: String::new() }
    }
}
impl Options {
    /// A dashboard that is black, or does nothing but read, could not be set right again on it.
    pub(super) fn within_bounds(mut self) -> Self {
        for word in [&mut self.text, &mut self.messages].into_iter().chain(&mut self.card) {
            word.truncate(word.floor_char_boundary(WORD));
        }
        self.pace = self.pace.clamp(500, 5000);
        self.dim = self.dim.min(DARKEST);
        self
    }
    pub(super) fn keeps_volumes(&self) -> bool {
        self.keep
    }
    /// The one choice that is not the page's alone: what is not to be seen is not kept either.
    pub(super) fn messages(&self) -> Shows {
        match self.messages.as_str() {
            "full" => Shows::Everything,
            "off" => Shows::Nothing,
            _ => Shows::Names,
        }
    }
    pub(super) fn pace(&self) -> Duration {
        Duration::from_millis(self.pace.into())
    }
}

/// One change at a time.
static CHANGING: Mutex<()> = Mutex::new(());

fn path() -> Result<PathBuf, String> {
    Ok(crate::storage::roaming_dir()?.join(FILE))
}
/// The defaults where nothing can be read.
pub(super) fn load() -> Settings {
    path().and_then(|path| read(&path)).unwrap_or_default()
}
/// The file makes no sense, or the one before it did not: these settings are new ones.
pub(super) fn is_lost() -> bool {
    path().is_ok_and(|path| read(&path).map_or(true, |settings| settings.lost))
}
pub(super) fn change(work: impl FnOnce(&mut Settings)) -> Result<(), String> {
    try_change(|settings| {
        work(settings);
        Ok(())
    })
}
/// Nothing is written if `work` says no.
pub(super) fn try_change(work: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<(), String> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    change_at(&path()?, &earlier::folder()?, work)
}

fn read(path: &Path) -> Result<Settings, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(error) => return Err(error.to_string()),
    };
    let mut settings: Settings = match serde_json::from_slice(&bytes) {
        Ok(settings) => settings,
        // A newer one may have what this version cannot read. It is not damaged for that.
        Err(error) => match serde_json::from_slice::<Written>(&bytes) {
            Ok(Written { schema }) if schema > SCHEMA => Settings { schema, ..Settings::default() },
            _ => return Err(error.to_string()),
        },
    };
    settings.channels.truncate(MOST_FAVOURITES);
    settings.fans = fans::within_bounds(settings.fans);
    settings.profiles.truncate(MOST_PROFILES);
    settings.profiles = settings.profiles.into_iter().map(Profile::within_bounds).collect();
    if settings.profiles.is_empty() {
        settings.profiles.push(Profile::first());
    }
    if !settings.profiles.iter().any(|profile| profile.id == settings.profile) {
        settings.profile = settings.profiles[0].id;
    }
    Ok(settings)
}
/// By which version, and nothing else.
#[derive(Deserialize)]
struct Written {
    schema: u32,
}
fn change_at(path: &Path, earlier: &Path, work: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<(), String> {
    let before = read(path);
    if before.as_ref().is_ok_and(|settings| settings.schema > SCHEMA) {
        return Err("A newer MYLE wrote the dashboard's settings. Update MYLE to change them.".into());
    }
    // What cannot be read is kept beside the new file, and the user is told.
    let damaged = before.is_err();
    if damaged {
        std::fs::copy(path, path.with_extension("damaged.json")).map_err(|error| error.to_string())?;
    }
    let before = before.unwrap_or_default();
    let mut after = Settings { lost: before.lost || damaged, ..before.clone() };
    work(&mut after)?;
    if after == before && !damaged && path.exists() {
        return Ok(());
    }
    if after.profiles != before.profiles {
        earlier::keep(earlier, &before.profiles, &after.profiles)?;
    }
    crate::game_saves::atomic::write(path, &serde_json::to_vec_pretty(&after).map_err(|error| error.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::model::tests::profile;

    fn change(path: &Path, work: impl FnOnce(&mut Settings)) -> Result<(), String> {
        change_at(path, &path.with_file_name("earlier"), |settings| {
            work(settings);
            Ok(())
        })
    }
    /// The names in each set of profiles to go back to.
    fn kept(path: &Path) -> Vec<String> {
        let before = earlier::before(&path.with_file_name("earlier"), &read(path).unwrap().profiles);
        before.into_iter().map(|one| one.profiles.into_iter().map(|profile| profile.name).collect::<Vec<_>>().join(" ")).collect()
    }

    #[test]
    fn a_change_is_there_the_next_time() {
        let path = crate::test_dirs::temp_dir("touch-settings").join(FILE);
        assert_eq!(read(&path), Ok(Settings::default()));
        change(&path, |settings| settings.screen = Some("panel".into())).unwrap();
        change(&path, |settings| settings.open_with_windows = true).unwrap();
        let now = read(&path).unwrap();
        assert_eq!((now.screen.as_deref(), now.open_with_windows, now.lost, kept(&path).len()), (Some("panel"), true, false, 0));
        change_at(&path, Path::new("nowhere"), |settings| {
            settings.screen = None;
            Err("No.".into())
        })
        .unwrap_err();
        assert_eq!(read(&path).unwrap(), now, "half a change is none");
    }
    #[test]
    fn there_is_always_a_profile_and_a_way_back_to_the_ones_before() {
        let path = crate::test_dirs::temp_dir("touch-profiles").join(FILE);
        // As version 13.6.0's own trials wrote it, without any.
        std::fs::write(&path, r#"{"schema":1,"options":{"layout":"big","text":"small","bits":true},"temperatures":true}"#).unwrap();
        let first = read(&path).unwrap();
        assert_eq!((&first.profiles, first.profile, first.options.bits), (&vec![Profile::first()], 1, true));
        change(&path, |settings| settings.profiles.push(profile(2, "Hades"))).unwrap();
        change(&path, |settings| settings.profile = 2).unwrap();
        assert_eq!((read(&path).unwrap().profile, kept(&path)), (2, vec!["Everyday".into()]), "which one is shown is no change of them");
        change(&path, |settings| settings.profiles.retain(|one| one.id != 2)).unwrap();
        assert_eq!((read(&path).unwrap().profile, kept(&path)), (1, vec!["Everyday Hades".into()]), "the one that was chosen is gone");
        change(&path, |settings| settings.profiles[0].name = "Mine".into()).unwrap();
        assert_eq!(kept(&path), ["Everyday", "Everyday Hades"]);
        change(&path, |settings| settings.profiles.clear()).unwrap();
        assert_eq!(read(&path).unwrap().profiles, [Profile::first()]);
    }
    #[test]
    fn a_page_is_never_half_written() {
        // Whoever reads meanwhile, or after the power went, finds the one before or the one after.
        let path = crate::test_dirs::temp_dir("touch-half").join(FILE);
        change(&path, |settings| settings.profiles = vec![profile(1, "0")]).unwrap();
        let reader = {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut seen = 0;
                while seen < 400 {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let settings: Settings = serde_json::from_slice(&bytes).expect("never half of it");
                            assert_eq!(settings.profiles.len(), 1);
                            seen += 1;
                        }
                        // For a moment the file is changing its name.
                        Err(_) => std::thread::yield_now(),
                    }
                }
            })
        };
        let mut writes = 0;
        while !reader.is_finished() {
            writes += 1;
            // Somebody who reads may hold it: then nothing changes, and it can be tried again.
            let _ = change(&path, |settings| settings.profiles = vec![profile(1, &writes.to_string())]);
        }
        reader.join().unwrap();
        assert!(read(&path).is_ok() && writes > 1);
    }
    #[test]
    fn nothing_that_is_chosen_makes_it_useless() {
        let given = r#"{"text":"large","dim":100,"pace":1,"card":"gpu:1.0","fahrenheit":true,"tomorrow":1}"#;
        let options = serde_json::from_str::<Options>(given).unwrap().within_bounds();
        assert_eq!((options.dim, options.pace(), options.text.as_str(), options.card.as_deref()), (80, Duration::from_millis(500), "large", Some("gpu:1.0")));
        assert!(options.fahrenheit && !options.bits, "what is not said stays as it is made");
        let long = Options { text: "λ".repeat(50), ..Default::default() }.within_bounds();
        assert_eq!(long.text, "λ".repeat(WORD / 2));
        assert_eq!(Options::default().within_bounds(), Options::default());
        let shows = |word: &str| Options { messages: word.into(), ..Default::default() }.messages();
        assert_eq!([shows("full"), shows("off"), shows("names"), shows(""), shows("tomorrow")], [Shows::Everything, Shows::Nothing, Shows::Names, Shows::Names, Shows::Names]);
    }
    #[test]
    fn a_damaged_file_is_kept_and_so_is_what_was_in_it() {
        let path = crate::test_dirs::temp_dir("touch-damaged").join(FILE);
        change(&path, |settings| settings.profiles = vec![profile(1, "Mine")]).unwrap();
        let half = |text: &str| {
            std::fs::write(&path, text).unwrap();
            assert!(read(&path).is_err());
        };
        half("{ half");
        // The dashboard only remembers its screen, and that must not be the end of it.
        change(&path, |settings| settings.last = Some("panel".into())).unwrap();
        assert_eq!(std::fs::read_to_string(path.with_extension("damaged.json")).unwrap(), "{ half");
        change(&path, |settings| settings.temperatures = false).unwrap();
        let now = read(&path).unwrap();
        assert_eq!((now.last.as_deref(), now.lost, &now.profiles), (Some("panel"), true, &vec![Profile::first()]));
        assert_eq!(kept(&path), ["Mine"], "the last ones that the user made");
        // They have been seen: with a file like this one, or before there is another.
        change(&path, |settings| settings.lost = false).unwrap();
        assert!(!read(&path).unwrap().lost);
        half("{ another half");
        change(&path, |settings| settings.lost = false).unwrap();
        assert!(!read(&path).unwrap().lost);
        assert_eq!(std::fs::read_to_string(path.with_extension("damaged.json")).unwrap(), "{ another half");
    }
    #[test]
    fn a_newer_file_is_left_alone() {
        let path = crate::test_dirs::temp_dir("touch-newer").join(FILE);
        for (newer, screen) in [(r#"{"schema":2,"screen":"x","layouts":[1]}"#, Some("x")), (r#"{"schema":2,"screen":"x","profiles":{"another":"way"}}"#, None)] {
            std::fs::write(&path, newer).unwrap();
            assert!(change(&path, |settings| settings.screen = None).unwrap_err().contains("newer"));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
            assert_eq!(read(&path).unwrap().screen.as_deref(), screen, "what is known of it still counts");
        }
    }
}
