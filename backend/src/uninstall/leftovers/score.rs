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
        lower = re(&VERSION, r"(^|[^a-z0-9])v?\d+(\.\d+)+($|[^a-z0-9])").replace_all(&lower, " ").into_owned();
        if lower == before {
            break;
        }
    }
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let publisher = publisher.to_lowercase();
    let own: Vec<&str> = publisher.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NameMatch {
    Exact,
    Close,
    Dodgy,
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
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

/// How two normalized names relate: equal (4+ characters), one edit apart or
/// one inside the other (5+ characters, judged on the shorter name).
fn compare(app: &str, candidate: &str) -> Option<NameMatch> {
    let shorter = app.chars().count().min(candidate.chars().count());
    if shorter < 4 {
        return None;
    }
    if app == candidate {
        return Some(NameMatch::Exact);
    }
    if shorter < 5 {
        return None;
    }
    if distance(app, candidate) == 1 {
        return Some(NameMatch::Close);
    }
    if app.contains(candidate) || candidate.contains(app) {
        return Some(NameMatch::Dodgy);
    }
    None
}

/// How a folder, key or file name relates to the app's name, if it does. Both
/// are compared with and without the publisher's name; the best match counts.
pub fn name_match(app: &str, publisher: &str, candidate: &str) -> Option<NameMatch> {
    let apps = [normalize(app, ""), normalize(app, publisher)];
    let candidates = [normalize(candidate, ""), normalize(candidate, publisher)];
    apps.iter().flat_map(|a| candidates.iter().map(move |c| compare(a, c))).flatten().min()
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
    Dodgy,
    /// Levels below the known folder the app's own item sits in (0 = directly inside).
    Depth(u8),
    PublisherParent,
    NameIsPublisher,
    EmptyOrAllMatched,
    StillUsed,
    Executables,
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
            Reason::Exact | Reason::TraceExecutableName => 3,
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
            Reason::Dodgy => "Its name only partly matches the app's name",
            Reason::Depth(_) => "How deep inside its folder it sits",
            Reason::PublisherParent => "It sits in a folder named after the publisher",
            Reason::NameIsPublisher => "The name is the publisher's, not the app's",
            Reason::EmptyOrAllMatched => "It is empty, or everything inside matched",
            Reason::StillUsed => "Another installed app still uses it",
            Reason::Executables => "It holds programs the app's records do not mention",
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
        // Exact: equal normalized names only (spaces count).
        assert_eq!(name_match("Notepad Plus", "X", "NotepadPlus"), Some(NameMatch::Close));
        // Close: exactly one edit, never two, whatever the length.
        assert_eq!(name_match("Wandering", "X", "Wanderinx"), Some(NameMatch::Close));
        assert_eq!(name_match("Visual Studio 2019", "X", "Visual Studio 2022"), None);
        // Dodgy: either name inside the other.
        assert_eq!(name_match("Wandering Tools", "X", "Wandering"), Some(NameMatch::Dodgy));
        assert_eq!(name_match("Steam", "Valve", "SteamLibrary"), Some(NameMatch::Dodgy));
        assert_eq!(name_match("Wandering", "X", "Something else"), None);
    }
    #[test]
    fn the_publisher_is_tried_with_and_without() {
        assert_eq!(normalize("Rockstar Games Launcher", "Rockstar Games"), "launcher");
        assert_eq!(normalize("Rockstar Games", "Rockstar Games"), "rockstar games");
        assert_eq!(name_match("Rockstar Games Launcher", "Rockstar Games", "Launcher"), Some(NameMatch::Exact));
        assert_eq!(name_match("Rockstar Games Launcher", "Rockstar Games", "Rockstar Games Launcher"), Some(NameMatch::Exact));
        assert_eq!(name_match("Microsoft Edge", "Microsoft Corporation", "Edge"), Some(NameMatch::Exact));
        assert_eq!(name_match("Microsoft Edge", "Microsoft Corporation", "Microsoft Edge"), Some(NameMatch::Exact));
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
