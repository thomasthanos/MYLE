//! What the dashboard remembers, in `touch-dashboard.json` beside MYLE's
//! other settings.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use super::discord::{Favourite, MOST_FAVOURITES, Shows};
use super::fans::{self, Names};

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
}
impl Default for Settings {
    fn default() -> Self {
        Self { schema: SCHEMA, screen: None, last: None, open_with_windows: false, made_startup: false, options: Options::default(), channels: Vec::new(), temperatures: true, fans: Names::new() }
    }
}

/// What is chosen on the dashboard itself. The page knows what the words mean
/// (`frontend/touch-dashboard/options.ts`), and takes its own first one for one it does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Options {
    layout: String,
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
        Self { layout: String::new(), text: String::new(), fahrenheit: false, bits: false, pace: 1000, dim: 0, card: None, keep: true, messages: String::new() }
    }
}
impl Options {
    /// A dashboard that is black, or does nothing but read, could not be set right again on it.
    pub(super) fn within_bounds(mut self) -> Self {
        for word in [&mut self.layout, &mut self.text, &mut self.messages].into_iter().chain(&mut self.card) {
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
    let mut settings = path().and_then(|path| read(&path)).unwrap_or_default();
    settings.channels.truncate(MOST_FAVOURITES);
    settings.fans = fans::within_bounds(settings.fans);
    settings
}
pub(super) fn change(work: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let _one = CHANGING.lock().unwrap_or_else(|p| p.into_inner());
    change_at(&path()?, work)
}

fn read(path: &Path) -> Result<Settings, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error.to_string()),
    }
}
fn change_at(path: &Path, work: impl FnOnce(&mut Settings)) -> Result<(), String> {
    let before = read(path);
    if before.as_ref().is_ok_and(|settings| settings.schema > SCHEMA) {
        return Err("A newer MYLE wrote the dashboard's settings. Update MYLE to change them.".into());
    }
    // What cannot be read is kept beside the new file, not lost.
    if before.is_err() && path.exists() {
        std::fs::copy(path, path.with_extension("damaged.json")).map_err(|error| error.to_string())?;
    }
    let before = before.unwrap_or_default();
    let mut after = before.clone();
    work(&mut after);
    if after == before && path.exists() {
        return Ok(());
    }
    crate::game_saves::atomic::write(path, &serde_json::to_vec_pretty(&after).map_err(|error| error.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_there_the_next_time() {
        let path = crate::test_dirs::temp_dir("touch-settings").join(FILE);
        assert_eq!(read(&path), Ok(Settings::default()));
        change_at(&path, |settings| settings.screen = Some("panel".into())).unwrap();
        change_at(&path, |settings| settings.open_with_windows = true).unwrap();
        let now = read(&path).unwrap();
        assert_eq!((now.screen.as_deref(), now.open_with_windows), (Some("panel"), true));
    }
    #[test]
    fn nothing_that_is_chosen_makes_it_useless() {
        let given = r#"{"layout":"big","dim":100,"pace":1,"card":"gpu:1.0","fahrenheit":true,"tomorrow":1}"#;
        let options = serde_json::from_str::<Options>(given).unwrap().within_bounds();
        assert_eq!((options.dim, options.pace(), options.layout.as_str(), options.card.as_deref()), (80, Duration::from_millis(500), "big", Some("gpu:1.0")));
        assert!(options.fahrenheit && !options.bits, "what is not said stays as it is made");
        let long = Options { layout: "λ".repeat(50), ..Default::default() }.within_bounds();
        assert_eq!(long.layout, "λ".repeat(WORD / 2));
        assert_eq!(Options::default().within_bounds(), Options::default());
        let shows = |word: &str| Options { messages: word.into(), ..Default::default() }.messages();
        assert_eq!([shows("full"), shows("off"), shows("names"), shows(""), shows("tomorrow")], [Shows::Everything, Shows::Nothing, Shows::Names, Shows::Names, Shows::Names]);
    }
    #[test]
    fn a_damaged_file_is_kept_and_a_newer_one_is_left_alone() {
        let path = crate::test_dirs::temp_dir("touch-damaged").join(FILE);
        std::fs::write(&path, "{ half").unwrap();
        change_at(&path, |settings| settings.last = Some("panel".into())).unwrap();
        assert_eq!(std::fs::read_to_string(path.with_extension("damaged.json")).unwrap(), "{ half");
        assert_eq!(read(&path).unwrap().last.as_deref(), Some("panel"));

        let newer = r#"{"schema":2,"screen":"x","layouts":[1]}"#;
        std::fs::write(&path, newer).unwrap();
        assert!(change_at(&path, |settings| settings.screen = None).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        assert_eq!(read(&path).unwrap().screen.as_deref(), Some("x"), "what is known of it still counts");
    }
}
