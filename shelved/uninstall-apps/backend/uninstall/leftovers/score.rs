//! How sure we are that a leftover belongs to the app being removed: names are
//! normalized and compared, every finding collects reasons with points, and the
//! total (with two caps) becomes a level.
use regex_lite::Regex;
use serde::Serialize;
use std::sync::OnceLock;

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a fixed pattern"))
}

/// Lowercase text without parenthesized parts, versions, architecture words and
/// the publisher's first word (when something remains), as single-spaced words.
pub fn normalize(text: &str, publisher: &str) -> String {
    static PAREN: OnceLock<Regex> = OnceLock::new();
    static VERSION: OnceLock<Regex> = OnceLock::new();
    static ARCH: OnceLock<Regex> = OnceLock::new();
    let mut lower = re(&PAREN, r"\([^)]*\)").replace_all(&text.to_lowercase(), " ").into_owned();
    // Until nothing changes, so a run of neighbouring tokens that share separators all go.
    loop {
        let before = lower.clone();
        lower = re(&ARCH, r"(^|[^a-z0-9])(x86_64|x64|x86|arm64|amd64|win64|win32|64-bit|32-bit)($|[^a-z0-9])")
            .replace_all(&lower, " ")
            .into_owned();
        lower = re(&VERSION, r"(^|[^a-z0-9])v?\d+(\.\d+)+(\+\d+)?($|[^a-z0-9])").replace_all(&lower, " ").into_owned();
        if lower == before {
            break;
        }
    }
    let mut words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // Inno Setup calls an app "<name> version <number>": the number is gone, so this goes too.
    while words.len() > 1 && words.last().is_some_and(|word| matches!(*word, "version" | "ver")) {
        words.pop();
    }
    let publisher = publisher.to_lowercase();
    let mut own: Vec<&str> = publisher.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    while own.len() > 1 && own.last().is_some_and(|word| COMPANY_WORDS.contains(word)) {
        own.pop();
    }
    // The whole publisher as a prefix, else its first word; never down to nothing.
    let skip = if !own.is_empty() && words.len() > own.len() && words[..own.len()] == own[..] {
        own.len()
    } else if !own.is_empty() && words.len() > 1 && words[0] == own[0] && words != own {
        1
    } else {
        0
    };
    words[skip..].join(" ")
}

/// What companies put after their name; an app's name and a folder leave it out.
pub const COMPANY_WORDS: &[&str] = &[
    "inc", "incorporated", "llc", "ltd", "limited", "corp", "corporation", "co", "company", "gmbh", "ag", "ab", "bv",
    "srl", "sarl", "sa", "oy", "kg", "e", "u", "v",
];

/// How a folder, key or file name relates to the app's, the surest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NameMatch {
    /// The same name, however it is spaced: `EpicGamesLauncher`.
    Exact,
    /// One letter apart, or the updater's folder of the same name.
    Close,
    /// The same three letters (`Git`, `DSX`): too few to be sure.
    Short,
    /// One holds the other as whole words.
    Dodgy,
    /// Only what every other app could be called is left without the publisher
    /// (`Launcher` of "Rockstar Games Launcher"): it counts inside the
    /// publisher's own folder and nowhere else (`NameMatch::here`).
    UnderPublisher,
}

impl NameMatch {
    /// The match as it counts where the name was found.
    pub fn here(self, inside_publisher: bool) -> Option<Self> {
        match self {
            Self::UnderPublisher => inside_publisher.then_some(Self::Exact),
            found => Some(found),
        }
    }

    /// Names the app, not only something like it.
    pub fn is_sure(self) -> bool {
        matches!(self, Self::Exact | Self::Close)
    }
}

/// Words that describe what an app is, not which one it is. A name made only of
/// these says nothing: "Wallpaper Engine" without its publisher is "Engine",
/// which BlueStacks and Unreal have too.
const WEAK: &[&str] = &[
    "agent", "app", "application", "applications", "apps", "assistant", "audio", "browser", "center", "centre", "chat",
    "client", "clients", "cloud", "common", "components", "connect", "control", "core", "desktop", "device", "display",
    "driver", "drivers", "edition", "editor", "engine", "enterprise", "express", "extension", "extensions", "framework",
    "free", "game", "games", "helper", "home", "host", "hub", "installer", "keyboard", "launcher", "library", "lite",
    "live", "mail", "manager", "media", "mobile", "monitor", "mouse", "music", "net", "network", "office", "one",
    "online", "package", "packages", "panel", "photo", "photos", "platform", "player", "plugin", "plugins", "premium",
    "pro", "professional", "project", "remote", "runtime", "sdk", "security", "server", "service", "services", "setup",
    "shared", "software", "sound", "studio", "suite", "support", "system", "team", "tool", "tools", "update", "updater",
    "utilities", "utility", "version", "versions", "video", "viewer", "vpn", "web", "windows",
];

/// A name as it is compared: without its spaces, and whether its words say anything.
struct Form {
    compact: String,
    weak: bool,
}

impl Form {
    fn of(normalized: &str) -> Self {
        Self {
            compact: normalized.replace(' ', ""),
            weak: normalized.split(' ').all(|word| WEAK.contains(&word)),
        }
    }
}

/// A name as written, without spaces, and where its words begin: after a
/// separator, or at a capital after a small letter (`EpicGames`).
struct Words {
    text: Vec<char>,
    starts: Vec<usize>,
}

impl Words {
    fn of(name: &str) -> Self {
        let (mut text, mut starts) = (Vec::new(), Vec::new());
        let mut before: Option<char> = None;
        for c in name.chars() {
            if c.is_alphanumeric() {
                if before.is_none_or(|b| !b.is_alphanumeric() || (b.is_lowercase() && c.is_uppercase())) {
                    starts.push(text.len());
                }
                text.extend(c.to_lowercase());
            }
            before = Some(c);
        }
        Self { text, starts }
    }

    /// Whether it begins with `part`: a wider name, such as the series an app is of.
    fn begins_with(&self, part: &str) -> bool {
        self.text.iter().copied().take(part.chars().count()).eq(part.chars())
    }

    /// Whether `part` stands in it from the beginning of a word.
    fn holds(&self, part: &str) -> bool {
        let part: Vec<char> = part.chars().collect();
        self.starts.iter().any(|&start| self.text[start..].starts_with(&part))
    }
}

/// The app's name, ready to be compared with many others.
pub struct AppName {
    publisher: String,
    words: Words,
    whole: Form,
    /// Without the publisher's name, when that leaves something else.
    product: Option<Form>,
}

impl AppName {
    pub fn new(app: &str, publisher: &str) -> Self {
        let whole = normalize(app, "");
        let product = normalize(app, publisher);
        Self {
            publisher: publisher.to_owned(),
            words: Words::of(app),
            product: (product != whole).then(|| Form::of(&product)),
            whole: Form::of(&whole),
        }
    }

    /// The app's full name, not only the product's or a part of it.
    pub fn is_whole(&self, candidate: &str) -> bool {
        Form::of(&normalize(candidate, "")).compact == self.whole.compact
    }

    /// How a folder, key or file name relates to the app's name, if it does.
    pub fn find(&self, candidate: &str) -> Option<NameMatch> {
        let whole = normalize(candidate, "");
        let product = normalize(candidate, &self.publisher);
        let words = Words::of(candidate);
        let candidates = [Some(Form::of(&whole)), (product != whole).then(|| Form::of(&product))];
        let mut best: Option<NameMatch> = None;
        for (app, is_whole) in std::iter::once((&self.whole, true)).chain(self.product.iter().map(|form| (form, false))) {
            for (index, form) in candidates.iter().enumerate() {
                let Some(form) = form else { continue };
                if let Some(found) = self.compare(app, is_whole, form, index == 0, &words) {
                    best = Some(best.map_or(found, |known| known.min(found)));
                }
            }
        }
        best
    }

    fn compare(&self, app: &Form, app_whole: bool, candidate: &Form, candidate_whole: bool, words: &Words) -> Option<NameMatch> {
        let (a, b) = (app.compact.as_str(), candidate.compact.as_str());
        let shorter = a.chars().count().min(b.chars().count());
        if a == b {
            return match shorter {
                0..=2 => None,
                3 => (app_whole && candidate_whole).then_some(NameMatch::Short),
                _ if app.weak && !app_whole => Some(NameMatch::UnderPublisher),
                _ => Some(NameMatch::Exact),
            };
        }
        if app.weak || candidate.weak || shorter < 5 {
            return None;
        }
        if one_letter_apart(a, b) || b.strip_prefix(a).is_some_and(|rest| matches!(rest, "updater" | "update")) {
            return Some(NameMatch::Close);
        }
        let wider = self.words.begins_with(b) || self.product.as_ref().is_some_and(|product| product.compact.starts_with(b));
        (words.holds(a) || wider).then_some(NameMatch::Dodgy)
    }
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 1 {
        return 2;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != cb)).min(above + 1).min(row[j] + 1);
            diagonal = above;
        }
    }
    row[b.len()]
}

/// One edit apart, and not in a digit: "Studio 2022" is not a misspelled "Studio 2023".
fn one_letter_apart(a: &str, b: &str) -> bool {
    let digits = |text: &str| text.chars().filter(char::is_ascii_digit).collect::<String>();
    distance(a, b) == 1 && digits(a) == digits(b)
}

/// `AppName::find` for a single comparison.
pub fn name_match(app: &str, publisher: &str, candidate: &str) -> Option<NameMatch> {
    AppName::new(app, publisher).find(candidate)
}

const GENERIC: &[&str] = &[
    "install", "settings", "config", "configuration", "users", "data", "common", "shared", "temp", "cache", "logs",
    "update", "updater", "plugins", "bin",
];

/// Names too common to say anything about which app owns them.
pub fn is_generic(name: &str) -> bool {
    let name = normalize(name, "");
    GENERIC.contains(&name.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Explicit,
    AppCache,
    TraceExecutableName,
    AppData,
    Exact,
    Close,
    ShortName,
    Dodgy,
    /// Levels below the known folder the app's own item sits in (0 = directly inside).
    Depth(u8),
    PublisherParent,
    NameIsPublisher,
    EmptyOrAllMatched,
    StillUsed,
    Executables,
    /// Programs in a folder that has the app's own name: most likely the app's,
    /// still never removed without asking.
    ProgramsInside,
    /// An install folder known only from the installer or the app's entry, with
    /// another name: several apps can be told to install into one such folder.
    OtherName,
    /// A shortcut to something that is gone: reported, never automatic.
    DeadShortcut,
    ManyFiles,
    Generic,
    SimilarApp,
    PersonalFiles,
    DriverFiles,
    DriverOutsideFolder,
    /// A file an MSI package installed outside the app's own folder: reported, never automatic.
    SharedMsiFile,
    /// R34: a Registry entry of an MSI component that outlived the uninstall, most
    /// likely because another product still uses the component: reported, never automatic.
    SharedMsiKey,
    /// U4: a top-level Registry key that records the app but also holds keys that
    /// are not the app's (a vendor's key): reported, never automatic.
    VendorKey,
    /// Part of it could not be inspected (unreadable folder, or a size or time limit).
    Incomplete,
    /// A finding inside it is never removed automatically, so neither is this one.
    ContainsCautiousItem,
}

impl Reason {
    pub fn points(&self) -> i32 {
        match self {
            Reason::Explicit | Reason::AppCache | Reason::AppData => 5,
            Reason::Exact | Reason::ShortName | Reason::TraceExecutableName | Reason::DeadShortcut => 3,
            Reason::Close => 2,
            Reason::Dodgy => -2,
            Reason::Depth(depth) => 2 - 2 * i32::from(*depth),
            Reason::PublisherParent => 4,
            Reason::NameIsPublisher => -2,
            Reason::EmptyOrAllMatched => 4,
            Reason::StillUsed => -7,
            Reason::Executables => -4,
            Reason::ManyFiles => -2,
            Reason::Generic => -3,
            Reason::SimilarApp => -2,
            Reason::PersonalFiles
            | Reason::ProgramsInside
            | Reason::OtherName
            | Reason::DriverFiles
            | Reason::DriverOutsideFolder
            | Reason::SharedMsiFile
            | Reason::SharedMsiKey
            | Reason::VendorKey
            | Reason::Incomplete
            | Reason::ContainsCautiousItem => 0,
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Reason::Explicit => "The app's own records point to it",
            Reason::AppCache => "A known cache inside this app's own data folder",
            Reason::TraceExecutableName => "The trace matches an executable name captured before uninstall",
            Reason::AppData => "A matching data folder in the current user's AppData",
            Reason::Exact => "Its name is the app's name",
            Reason::Close => "Its name is very close to the app's name",
            Reason::ShortName => "It has the app's name, but the name is very short",
            Reason::Dodgy => "Its name only partly matches the app's name",
            Reason::Depth(_) => "How deep inside its folder it sits",
            Reason::PublisherParent => "It sits in a folder named after the publisher",
            Reason::NameIsPublisher => "The name is the publisher's, not the app's",
            Reason::EmptyOrAllMatched => "It is empty, or everything inside matched",
            Reason::StillUsed => "Another installed app still uses it",
            Reason::Executables => "It holds programs the app's records do not mention",
            Reason::ProgramsInside => "It holds programs",
            Reason::DeadShortcut => "What it leads to is gone",
            Reason::OtherName => "It does not have the app's name, so other apps may use it too",
            Reason::ManyFiles => "It holds a great many files",
            Reason::Generic => "The name is too common to tell whose it is",
            Reason::SimilarApp => "A similarly named app is still installed",
            Reason::PersonalFiles => "It may hold your own files",
            Reason::DriverFiles => "Includes a Windows driver file",
            Reason::DriverOutsideFolder => "A driver outside the app's own folder",
            Reason::SharedMsiFile => "An installer file outside the app's own folder",
            Reason::SharedMsiKey => "An installer Registry entry another app may still share",
            Reason::VendorKey => "It also holds keys that are not the app's",
            Reason::Incomplete => "It could not be fully inspected",
            Reason::ContainsCautiousItem => "Contains an item that is never removed automatically",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Bad,
    Questionable,
    Good,
    VeryGood,
}

#[derive(Clone, Debug, Default)]
pub struct Score {
    pub reasons: Vec<Reason>,
}

impl Score {
    pub fn points(&self) -> i32 {
        self.reasons.iter().map(Reason::points).sum()
    }

    pub fn level(&self) -> Level {
        let mut level = match self.points() {
            5.. => Level::VeryGood,
            2..=4 => Level::Good,
            0..=1 => Level::Questionable,
            _ => Level::Bad,
        };
        if self.reasons.contains(&Reason::PersonalFiles) {
            level = level.min(Level::Questionable);
        }
        if self.reasons.contains(&Reason::DriverOutsideFolder)
            || self.reasons.contains(&Reason::DriverFiles)
            || self.reasons.contains(&Reason::SharedMsiFile)
            || self.reasons.contains(&Reason::SharedMsiKey)
            || self.reasons.contains(&Reason::VendorKey)
            || self.reasons.contains(&Reason::ShortName)
            || self.reasons.contains(&Reason::OtherName)
            || self.reasons.contains(&Reason::DeadShortcut)
            || self.reasons.contains(&Reason::ProgramsInside)
            || self.reasons.contains(&Reason::Incomplete)
        {
            level = level.min(Level::Good);
        }
        level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_names_score_very_good_directly_inside_appdata() {
        let s = Score { reasons: vec![Reason::Exact, Reason::Depth(0)] };
        assert_eq!(s.points(), 5);
        assert_eq!(s.level(), Level::VeryGood);
    }
    #[test]
    fn explicit_connection_alone_is_very_good() {
        assert_eq!(Score { reasons: vec![Reason::Explicit] }.level(), Level::VeryGood);
    }
    #[test]
    fn personal_files_cap_the_level_at_questionable() {
        assert_eq!(Score { reasons: vec![Reason::Explicit, Reason::PersonalFiles] }.level(), Level::Questionable);
    }
    #[test]
    fn a_driver_outside_the_install_folder_is_never_automatic() {
        let s = Score { reasons: vec![Reason::Explicit, Reason::Exact, Reason::DriverOutsideFolder] };
        assert_eq!(s.level(), Level::Good);
    }
    // S3
    #[test]
    fn an_incomplete_inspection_is_never_automatic() {
        let s = Score { reasons: vec![Reason::Explicit, Reason::Incomplete] };
        assert_eq!(s.points(), 5);
        assert_eq!(s.level(), Level::Good);
    }
    // R30
    #[test]
    fn an_msi_file_outside_the_install_folder_is_never_automatic() {
        let s = Score { reasons: vec![Reason::Explicit, Reason::SharedMsiFile] };
        assert_eq!(s.points(), 5);
        assert_eq!(s.level(), Level::Good);
    }
    // R34
    #[test]
    fn a_remaining_msi_registry_entry_is_never_automatic() {
        let s = Score { reasons: vec![Reason::Explicit, Reason::Exact, Reason::SharedMsiKey] };
        assert_eq!(s.points(), 8);
        assert_eq!(s.level(), Level::Good);
    }
    // U4
    #[test]
    fn a_vendor_key_that_holds_other_keys_is_never_automatic() {
        let s = Score { reasons: vec![Reason::Explicit, Reason::VendorKey] };
        assert_eq!(s.points(), 5);
        assert_eq!(s.level(), Level::Good);
    }
    #[test]
    fn thresholds_and_serialized_names() {
        let level = |reasons| Score { reasons }.level();
        assert_eq!(level(vec![Reason::Close]), Level::Good);
        assert_eq!(level(vec![Reason::Close, Reason::Generic]), Level::Bad);
        assert_eq!(level(vec![Reason::Depth(1)]), Level::Questionable);
        assert_eq!(level(vec![Reason::Depth(3)]), Level::Bad);
        assert_eq!(serde_json::to_string(&Level::VeryGood).unwrap(), "\"veryGood\"");
        assert_eq!(serde_json::to_string(&Level::Questionable).unwrap(), "\"questionable\"");
    }
    #[test]
    fn short_and_generic_names_do_not_match_by_name() {
        assert_eq!(name_match("Go", "Google", "Go"), None);
        assert_eq!(name_match("Data", "X", "Data"), Some(NameMatch::Exact));
        assert!(is_generic("data"));
        assert_eq!(name_match("Wand", "Wand", "Wanda"), None);
    }
    #[test]
    fn close_and_dodgy_follow_the_spec_exactly() {
        // Exact: equal normalized names, however they are spaced.
        assert_eq!(name_match("Notepad Plus", "X", "NotepadPlus"), Some(NameMatch::Exact));
        // Close: exactly one edit, never two, whatever the length.
        assert_eq!(name_match("Wandering", "X", "Wanderinx"), Some(NameMatch::Close));
        assert_eq!(name_match("Visual Studio 2019", "X", "Visual Studio 2022"), None);
        assert_eq!(name_match("Visual Studio 2022", "X", "Visual Studio 2023"), None, "another version, not a misspelling");
        // Dodgy: either name inside the other.
        assert_eq!(name_match("Wandering Tools", "X", "Wandering"), Some(NameMatch::Dodgy));
        assert_eq!(name_match("Steam", "Valve", "SteamLibrary"), Some(NameMatch::Dodgy));
        assert_eq!(name_match("Wandering", "X", "Something else"), None);
    }
    #[test]
    fn the_publisher_is_tried_with_and_without() {
        assert_eq!(normalize("Rockstar Games Launcher", "Rockstar Games"), "launcher");
        assert_eq!(normalize("Rockstar Games", "Rockstar Games"), "rockstar games");
        assert_eq!(name_match("Rockstar Games Launcher", "Rockstar Games", "Launcher"), Some(NameMatch::UnderPublisher));
        assert_eq!(NameMatch::UnderPublisher.here(true), Some(NameMatch::Exact));
        assert_eq!(NameMatch::UnderPublisher.here(false), None);
        assert_eq!(name_match("Rockstar Games Launcher", "Rockstar Games", "Rockstar Games Launcher"), Some(NameMatch::Exact));
        assert_eq!(name_match("Microsoft Edge", "Microsoft Corporation", "Edge"), Some(NameMatch::Exact));
        assert_eq!(name_match("Microsoft Edge", "Microsoft Corporation", "Microsoft Edge"), Some(NameMatch::Exact));
    }
    // What the scan of a real PC got wrong.
    #[test]
    fn names_match_however_they_are_written_and_never_inside_a_word() {
        let find = |app, publisher, candidate| name_match(app, publisher, candidate);
        assert_eq!(find("Epic Games Launcher", "Epic Games, Inc.", "EpicGamesLauncher"), Some(NameMatch::Exact));
        assert_eq!(find("nekodrop version 2.9.0", "nekodrop", "nekodrop"), Some(NameMatch::Exact));
        assert_eq!(find("Bionic 1.2.3+7", "Bionic", "Bionic"), Some(NameMatch::Exact));
        assert_eq!(find("NordPass", "NordPass Team", "nordpass-updater"), Some(NameMatch::Close));
        assert_eq!(find("DSX", "Paliverse", "DSX"), Some(NameMatch::Short));
        assert_eq!(find("BlueStacks", "now.gg, Inc.", "BlueStacks_nxt"), Some(NameMatch::Dodgy));
        // "Engine" is BlueStacks' folder and "Studio" anyone's.
        for other in ["Engine", "UnrealEngine", "UnrealEngineLauncher"] {
            assert_eq!(find("Wallpaper Engine", "Wallpaper Engine Team", other).and_then(|found| found.here(false)), None, "{other}");
        }
        for other in ["Lefto Studio", "roblox-studio", "Studio"] {
            assert_eq!(find("OBS Studio", "OBS Project", other).and_then(|found| found.here(false)), None, "{other}");
        }
        assert_eq!(find("OBS Studio", "OBS Project", "obs-studio-hook"), Some(NameMatch::Dodgy));
        assert_eq!(find("Wand", "WeMod", "Wonderland"), None);
        assert_eq!(find("Stream", "X", "Upstream Tools"), None, "only from the beginning of a word");
    }
    #[test]
    fn a_short_name_or_programs_inside_are_never_automatic() {
        for reason in [Reason::ShortName, Reason::ProgramsInside, Reason::OtherName] {
            let s = Score { reasons: vec![Reason::Explicit, Reason::Depth(0), reason] };
            assert_eq!(s.level(), Level::Good, "{reason:?}");
        }
    }
    #[test]
    fn normalization_strips_versions_architecture_and_publisher() {
        assert_eq!(normalize("Grand Theft Auto V Enhanced (x64)", "Rockstar Games"), "grand theft auto v enhanced");
        assert_eq!(normalize("Microsoft Edge", "Microsoft Corporation"), "edge");
        assert_eq!(normalize("7-Zip 26.06 (x64 edition)", "Igor Pavlov"), "7 zip");
        assert_eq!(normalize("Wand", "Wand"), "wand");
        assert_eq!(normalize("Tool 64-bit", "X"), "tool");
    }
    #[test]
    fn more_architecture_and_version_spellings() {
        for arch in ["x64", "x86", "arm64", "amd64", "x86_64", "win64", "win32", "64-bit", "32-bit"] {
            assert_eq!(normalize(&format!("Wand {arch}"), ""), "wand", "{arch}");
            assert_eq!(normalize(&format!("Wand_{arch}"), ""), "wand", "_{arch}");
        }
        assert_eq!(normalize("Wand x64 x86", ""), "wand");
        assert_eq!(normalize("Wand v1.2", ""), "wand");
        assert_eq!(normalize("wand_1.2", ""), "wand");
        assert_eq!(normalize("wand-1.2.3", ""), "wand");
        assert_eq!(normalize("Wand 2.0 beta", ""), "wand beta");
    }
    // R14
    #[test]
    fn stripping_runs_until_nothing_more_changes() {
        assert_eq!(normalize("Wand x64 x86 arm64 amd64 win32 win64 1.2 v3.4 2.0", ""), "wand");
        assert_eq!(normalize("Wand 1.2 1.3 1.4 1.5 x64 x64 x64", ""), "wand");
    }
}
