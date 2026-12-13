//! The filesystem part of the leftover scan: what is still on disk after an
//! app's own uninstaller ran, each item rated by `score`.
use super::guard::{self, Places};
use super::score::{AppName, COMPANY_WORDS, Level, NameMatch, Reason, Score, is_generic, name_match, normalize};
use super::{Evidence, Group, Proof};
use crate::uninstall::cleanup::{self, Candidate, Claim, Target, file_identity};
use crate::uninstall::inventory::{self, Record};
use std::collections::HashSet;
use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

/// The places that are searched; tests build their own.
#[derive(Clone, Debug, Default)]
pub struct Roots {
    pub program_files: Vec<PathBuf>,
    pub data: Vec<PathBuf>,
    /// The current user's own AppData roots, where app-specific profiles live.
    pub user_data: Vec<PathBuf>,
    /// `%APPDATA%`, where Visual Studio Code keeps its caches.
    pub roaming: Option<PathBuf>,
    pub start_menu: Vec<PathBuf>,
    pub desktops: Vec<PathBuf>,
    pub prefetch: Option<PathBuf>,
    pub crash_dumps: Vec<PathBuf>,
    pub packages: Option<PathBuf>,
}

impl Roots {
    pub fn of_this_pc() -> Self {
        use crate::storage::known_folder;
        use windows_sys::Win32::UI::Shell::{
            FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow,
            FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_Programs,
            FOLDERID_PublicDesktop, FOLDERID_RoamingAppData, FOLDERID_Windows,
        };
        fn unique(list: Vec<PathBuf>) -> Vec<PathBuf> {
            let mut seen = std::collections::HashSet::new();
            list.into_iter().filter(|p| seen.insert(crate::disk_analyzer::protect::parts(p))).collect()
        }
        let local = known_folder(&FOLDERID_LocalAppData);
        let user_data: Vec<PathBuf> = [&FOLDERID_RoamingAppData, &FOLDERID_LocalAppData, &FOLDERID_LocalAppDataLow]
            .into_iter()
            .filter_map(known_folder)
            .collect();
        let mut data = user_data.clone();
        data.extend(known_folder(&FOLDERID_ProgramData));
        if let Some(local) = &local {
            data.push(local.join("Programs"));
            if let Ok(children) = std::fs::read_dir(local.join("VirtualStore")) {
                for child in children.flatten() {
                    if child.metadata().is_ok_and(|m| m.is_dir() && !is_link(&m)) {
                        data.push(child.path());
                    }
                }
            }
        }
        Roots {
            program_files: unique([&FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86].into_iter().filter_map(known_folder).collect()),
            data: unique(data),
            user_data: unique(user_data),
            roaming: known_folder(&FOLDERID_RoamingAppData),
            start_menu: unique([&FOLDERID_Programs, &FOLDERID_CommonPrograms].into_iter().filter_map(known_folder).collect()),
            desktops: unique([&FOLDERID_Desktop, &FOLDERID_PublicDesktop].into_iter().filter_map(known_folder).collect()),
            prefetch: known_folder(&FOLDERID_Windows).map(|w| w.join("Prefetch")),
            crash_dumps: local.iter().map(|l| l.join("CrashDumps")).collect(),
            packages: local.map(|l| l.join("Packages")),
        }
    }
}

fn is_link(meta: &Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Folders of this many levels below a root are looked at (0 = directly inside).
const MAX_DEPTH: u8 = 2;
const MANY_FILES: usize = 200;
/// Fewer installer files than this are listed one by one.
const FEW_FILES: usize = 12;
/// Entries all the walks of one `scan` may look at together.
const SCAN_BUDGET: usize = 500_000;
/// Time one finding's walk may take.
const WALK_TIME: Duration = Duration::from_secs(5);
const PERSONAL_NAMES: &[&str] = &["saves", "profiles", "user data", "documents", "projects"];
const PROFILE_DATA: &[&str] = &[
    "bookmarks", "cookies", "history", "indexeddb", "local state", "local storage", "login data",
    "network", "preferences", "session storage", "sessions", "webstorage",
];
const CACHE_NAMES: &[&str] = &[
    "cache", "cacheddata", "code cache", "dawncache", "dawngraphitecache", "dawnwebgpucache",
    "gpucache", "graphitedawncache", "grshadercache", "httpcache", "inetcache", "shadercache", "v8-code-cache",
];
const CACHE_DEPTH: u8 = 8;
/// Documents and saves count everywhere.
const PERSONAL_EXTENSIONS: &[&str] = &["doc", "docx", "xls", "xlsx", "pdf", "psd", "sav"];
/// Pictures and media count only outside the install folder (apps ship assets).
const MEDIA_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "mp4", "mov", "mp3"];

fn personal_file(name_lower: &str, media: bool) -> bool {
    let extension = Path::new(name_lower).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    PERSONAL_EXTENSIONS.contains(&extension.as_str()) || (media && MEDIA_EXTENSIONS.contains(&extension.as_str()))
}

#[derive(Default)]
struct Stats {
    size: u64,
    files: usize,
    unknown_executable: bool,
    driver_binary: bool,
    personal: bool,
    /// Something was not looked at: an unreadable folder, or a limit was hit.
    incomplete: bool,
    links: bool,
}

/// Sizes and inspects a folder without following (or counting) any link.
/// `media` says whether pictures and media count as personal files.
fn walk(dir: &Path, executables: &[PathBuf], media: bool, budget: &mut usize, time: Duration) -> Stats {
    let mut stats = Stats::default();
    let deadline = Instant::now() + time;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            stats.incomplete = true;
            continue;
        };
        for entry in entries {
            if *budget == 0 || Instant::now() > deadline {
                stats.incomplete = true;
                return stats;
            }
            *budget -= 1;
            let Ok(entry) = entry else {
                stats.incomplete = true;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                stats.incomplete = true;
                continue;
            };
            if is_link(&meta) {
                stats.links = true;
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            stats.personal |= media && PROFILE_DATA.contains(&name.as_str());
            if meta.is_dir() {
                stats.personal |= PERSONAL_NAMES.iter().any(|word| name.contains(word));
                pending.push(entry.path());
            } else {
                stats.files += 1;
                stats.size += meta.len();
                stats.personal |= personal_file(&name, media);
                let filename = Path::new(&name);
                stats.driver_binary |= is_driver_binary(filename);
                let is_exe = filename.extension().is_some_and(|e| e == "exe");
                if is_exe && !executables.iter().any(|known| inventory::same_path(known, &entry.path())) {
                    stats.unknown_executable = true;
                }
            }
        }
    }
    stats
}

fn safe_contents(stats: &Stats, include_app_data: bool) -> bool {
    (include_app_data || !stats.personal) && !stats.incomplete && !stats.links && !stats.unknown_executable && !stats.driver_binary
}

pub(in crate::uninstall) fn automatic_directory_is_safe(path: &Path, executables: &[PathBuf], include_app_data: bool) -> bool {
    if inventory::plain_path(path).is_err() {
        return false;
    }
    let stats = walk(path, executables, true, &mut 12_000, WALK_TIME);
    safe_contents(&stats, include_app_data)
}

pub(in crate::uninstall) fn is_driver_binary(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sys"))
}

/// What sits directly in a folder: whether any file (or link), and the folders' names.
struct Children {
    files: bool,
    dirs: Vec<String>,
    incomplete: bool,
}

fn children(dir: &Path) -> Children {
    let mut found = Children { files: false, dirs: Vec::new(), incomplete: false };
    match std::fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries {
                let Ok(entry) = entry else {
                    found.incomplete = true;
                    continue;
                };
                match entry.metadata() {
                    Ok(meta) if meta.is_dir() && !is_link(&meta) => found.dirs.push(entry.file_name().to_string_lossy().into_owned()),
                    Ok(_) => found.files = true,
                    Err(_) => found.incomplete = true,
                }
            }
        }
        Err(_) => found.incomplete = true,
    }
    found
}

/// The tests a registered install folder goes through, and the scan's limits;
/// tests swap them. `real()` is what the app uses.
pub(super) struct Rules<'a> {
    /// `inventory::is_program_root`: an app folder under Program Files or AppData.
    pub is_program_root: &'a dyn Fn(&Path) -> bool,
    /// Places where only the Program Files/AppData rule may vouch for a folder.
    pub excluded_tree: &'a dyn Fn(&Path) -> bool,
    /// Entries all the walks of one scan may look at together.
    pub budget: usize,
    /// Time one finding's walk may take.
    pub walk_time: Duration,
    /// Whether `Code.exe` runs now.
    pub code_running: &'a dyn Fn() -> bool,
}

impl<'a> Rules<'a> {
    pub fn new(is_program_root: &'a dyn Fn(&Path) -> bool, excluded_tree: &'a dyn Fn(&Path) -> bool) -> Self {
        Rules { is_program_root, excluded_tree, budget: SCAN_BUDGET, walk_time: WALK_TIME, code_running: &code_is_running }
    }
}

fn code_is_running() -> bool {
    crate::cleaner::health::sys::running("Code.exe")
}

impl Rules<'static> {
    pub fn real() -> Self {
        Rules::new(&inventory::is_program_root, &in_program_files_or_users)
    }
}

/// The path's folder names, lowercase, without the drive.
fn names_of(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Under `X:\Program Files*` or `X:\Users`, on any drive.
fn in_program_files_or_users(path: &Path) -> bool {
    names_of(path).first().is_some_and(|first| first.starts_with("program files") || first == "users")
}

/// A folder directly inside a shared one, judged by the path's shape on any drive
/// and for any profile: `X:\Program Files*\<leaf>`, `X:\ProgramData\<leaf>`,
/// `X:\Users\<who>\AppData\{Roaming,Local,LocalLow}\<leaf>` and `...\Local\Programs\<leaf>`.
fn directly_in_a_shared_folder(path: &Path) -> bool {
    let n = names_of(path);
    match n.first().map(String::as_str) {
        Some(first) if first.starts_with("program files") => n.len() == 2,
        Some("programdata") => n.len() == 2,
        Some("users") => {
            n.get(2).map(String::as_str) == Some("appdata")
                && match n.get(3).map(String::as_str) {
                    Some("roaming" | "locallow") => n.len() == 5,
                    Some("local") => n.len() == 5 || (n.len() == 6 && n[4] == "programs"),
                    _ => false,
                }
        }
        _ => false,
    }
}

/// How an install folder earned trust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trust {
    /// An app folder under Program Files or AppData.
    ProgramRoot,
    /// Anywhere else, by its name alone: pictures and media in it may be the user's.
    ByName,
}

/// Folders that only say which build of an app is in them.
const RELEASE_FOLDERS: &[&str] = &["live", "current", "release", "stable", "latest", "app", "bin", "x64", "win64"];

/// The names a publisher's own folder can have: the whole name, the name
/// without "Inc.", and its first word. Such a folder holds its other apps too.
pub(super) fn publisher_folders(publisher: &str) -> Vec<String> {
    let whole = normalize(publisher, "");
    let mut words: Vec<&str> = whole.split(' ').filter(|word| !word.is_empty()).collect();
    let first = words.first().map(|word| word.to_string());
    while words.len() > 1 && words.last().is_some_and(|word| COMPANY_WORDS.contains(word)) {
        words.pop();
    }
    let mut names = vec![words.concat(), whole.replace(' ', "")];
    names.extend(first);
    names.retain(|name| !name.is_empty());
    names.dedup();
    names
}

/// Whether another installed app is by the same publisher, so a folder or key of
/// that name can hold its things too.
pub(super) fn publisher_has_others(publisher: &str, others: &[Record]) -> bool {
    let own = publisher_folders(publisher);
    others.iter().any(|other| publisher_folders(&other.publisher).first().is_some_and(|name| own.first() == Some(name)))
}

/// `%LOCALAPPDATA%\Microsoft\WinGet\Packages\<id>`, where WinGet unpacks an
/// app that has no installer: one folder for each, named by its identifier.
fn winget_package(path: &Path) -> bool {
    let n = names_of(path);
    n.len() == 8 && n[0] == "users" && n[2..7] == ["appdata", "local", "microsoft", "winget", "packages"]
}

/// Two or more levels below `Common Files`: a vendor's shared folder, then the
/// app's own.
fn own_folder_in_common_files(path: &Path) -> bool {
    let n = names_of(path);
    n.len() >= 4 && n[0].starts_with("program files") && n[1] == "common files"
}

/// Whether a registered install folder can be trusted to say what is the app's.
/// The guard must allow it, and either it is an app folder under Program Files or
/// AppData (one directly inside a shared folder must be named after the app; U6:
/// the publisher's name alone is not enough there, since a publisher's folder holds
/// its other apps too), or, outside those trees, it is at least two folders below
/// a drive with a last part that names the app or is the publisher.
///
/// Named after the app means an exact or close match, never a partial one. U8: a
/// match of the app's full name always counts (`Dropbox` for "Dropbox" by
/// "Dropbox, Inc."); one that only matches once the publisher is stripped from the
/// name does not when the folder is just the publisher's first word (`Adobe` for
/// "Adobe Photoshop 2024" by "Adobe Inc."). The publisher counts only in full.
#[cfg(test)]
fn root_acceptable(root: &Path, name: &str, publisher: &str, places: &Places, rules: &Rules) -> Option<Trust> {
    root_trusted(root, name, publisher, Proof::Name, places, rules)
}

/// `proof` is what ties the folder to the app besides its name: with it, a
/// folder directly inside a shared one may be called anything (`Voicemod V3`,
/// `BlueStacks_nxt`) except the publisher's own name or a generic one.
pub(super) fn root_trusted(root: &Path, name: &str, publisher: &str, proof: Proof, places: &Places, rules: &Rules) -> Option<Trust> {
    if guard::check_path(root, places, None).is_err() {
        return None;
    }
    let folder = naming_folder(root);
    let folder_name = normalize(&folder, "");
    let full_publisher = normalize(publisher, "");
    let by_name = has_apps_name(root, name, publisher);
    let by_publisher = !folder.is_empty() && !full_publisher.is_empty() && folder_name == full_publisher;
    let shared_parent = directly_in_a_shared_folder(root);
    let proven = proof != Proof::Name
        && !folder.is_empty()
        && !is_generic(&folder)
        && !publisher_folders(publisher).contains(&folder_name.replace(' ', ""));
    if (rules.is_program_root)(root) {
        return (!shared_parent || by_name || proven).then_some(Trust::ProgramRoot);
    }
    if (proof == Proof::Package && winget_package(root)) || (proof != Proof::Name && by_name && own_folder_in_common_files(root)) {
        return Some(Trust::ProgramRoot);
    }
    // V1: `X:\ProgramData\<leaf>` is no app folder by the rules above, but the publisher
    // alone still never vouches for a folder directly inside a shared one.
    let named = by_name || (by_publisher && !shared_parent);
    (!(rules.excluded_tree)(root) && names_of(root).len() >= 2 && named).then_some(Trust::ByName)
}

fn last_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The folder whose name says whose an install folder is: itself, or the one
/// above it when it only names a release (`Teamfight Tactics\Live`).
fn naming_folder(root: &Path) -> String {
    let folder = last_name(root);
    if RELEASE_FOLDERS.contains(&folder.to_lowercase().as_str()) && names_of(root).len() > 2 {
        return root.parent().map(last_name).unwrap_or(folder);
    }
    folder
}

/// Whether an install folder is called like the app.
fn has_apps_name(root: &Path, name: &str, publisher: &str) -> bool {
    let folder = naming_folder(root);
    let folder_name = normalize(&folder, "");
    let full_publisher = normalize(publisher, "");
    let first_word = full_publisher.split(' ').next().unwrap_or_default();
    let close = |found: Option<NameMatch>| found.is_some_and(NameMatch::is_sure);
    let in_publisher = root.parent().is_some_and(|parent| publisher_folders(publisher).contains(&normalize(&last_name(parent), "").replace(' ', "")));
    // With no publisher given, `name_match` compares the full names only. Three
    // letters (`Git`, `RHI`) are enough here: Windows registered this folder for the
    // app, and `EA` is still not "EA Sports FC".
    let by_full_name = match name_match(name, "", &folder) {
        Some(NameMatch::Short) => !is_generic(&folder) && folder_name != full_publisher && folder_name != first_word,
        found => close(found),
    };
    !folder.is_empty()
        && (by_full_name
            || (close(name_match(name, publisher, &folder).and_then(|found| found.here(in_publisher)))
                && (first_word.is_empty() || folder_name != first_word)))
}

/// The folders Windows keeps for every user, where changing things needs administrator rights.
fn admin_places(roots: &Roots) -> Vec<PathBuf> {
    use crate::storage::known_folder;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu, FOLDERID_ProgramData, FOLDERID_PublicDesktop,
    };
    let mut places: Vec<PathBuf> = roots.program_files.clone();
    places.extend(roots.prefetch.clone());
    places.extend(
        [&FOLDERID_ProgramData, &FOLDERID_PublicDesktop, &FOLDERID_CommonStartMenu, &FOLDERID_CommonPrograms]
            .into_iter()
            .filter_map(known_folder),
    );
    places
}

struct Scanner<'a> {
    e: &'a Evidence,
    name: AppName,
    roots: &'a Roots,
    places: &'a Places,
    /// The install folder once vetted, whether or not it is still there.
    root: Option<PathBuf>,
    /// The vetted install folder, when it is still there.
    root_dir: Option<PathBuf>,
    /// The folder was trusted by its name alone, so media in it may be the user's.
    root_media: bool,
    /// Other installed apps' folders.
    claims: Vec<Claim>,
    executables: Vec<PathBuf>,
    /// Lowercase file names of the captured executables, once each, without
    /// generic helper names (`update.exe`…), which say nothing by name alone.
    exe_names: HashSet<String>,
    /// What the publisher's own folder can be called, without spaces.
    publisher_folders: Vec<String>,
    /// Normalized names of the other installed apps, with and without their publisher.
    other_names: Vec<String>,
    /// Their full names alone, without spaces.
    other_apps: HashSet<String>,
    /// The app's publisher made another app that is installed.
    publisher_has_others: bool,
    admin: Vec<PathBuf>,
    budget: usize,
    walk_time: Duration,
    /// One finding per path: its points and the finding itself.
    found: Vec<(Vec<String>, i32, Candidate)>,
    observe: &'a dyn Fn(&Candidate),
}

impl Scanner<'_> {
    fn needs_admin(&self, path: &Path) -> bool {
        self.admin.iter().any(|r| inventory::within(path, r))
    }

    fn walk(&mut self, dir: &Path, media: bool) -> Stats {
        let mut budget = self.budget;
        let stats = walk(dir, &self.executables, media, &mut budget, self.walk_time);
        self.budget = budget;
        stats
    }

    /// Rates and records one path. Anything the guard refuses, that cannot be
    /// identified or that scores Bad is dropped. The same path twice keeps the
    /// more cautious level (ties: the higher score).
    fn add(&mut self, path: &Path, dir: bool, mut reasons: Vec<Reason>, detail: &str, size: Option<u64>) {
        if !dir && is_driver_binary(path) {
            reasons.push(Reason::DriverFiles);
        }
        let group = if reasons.contains(&Reason::AppCache) || reasons.contains(&Reason::TraceExecutableName) {
            Group::Cache
        } else if reasons.contains(&Reason::AppData) {
            Group::AppData
        } else {
            Group::Files
        };
        let score = Score { reasons };
        if score.level() == Level::Bad || guard::check_path(path, self.places, None).is_err() {
            return;
        }
        let Ok(identity) = file_identity(path) else { return };
        let candidate = Candidate::scored(
            path.display().to_string(),
            detail.into(),
            group,
            &score,
            Some(Target::Path { path: path.to_path_buf(), identity, dir }),
            size,
            self.needs_admin(path),
        );
        let key = crate::disk_analyzer::protect::parts(path);
        let points = score.points();
        match self.found.iter_mut().find(|(known, ..)| *known == key) {
            Some(known) => {
                let (old_level, old_points) = (known.2.view.level, known.1);
                if candidate.view.level < old_level || (candidate.view.level == old_level && points > old_points) {
                    *known = (key, points, candidate);
                }
            }
            None => {
                (self.observe)(&candidate);
                self.found.push((key, points, candidate));
            }
        }
    }

    fn used_by_other(&self, path: &Path) -> bool {
        Claim::any_touches(&self.claims, path)
    }

    fn install_folder(&mut self) {
        let Some(root) = self.root_dir.clone() else { return };
        let stats = self.walk(&root, self.root_media);
        // The app's own folder: only what it may hold of yours, or who else uses it, counts.
        let mut reasons = vec![Reason::Explicit];
        if stats.personal {
            reasons.push(Reason::PersonalFiles);
        }
        if stats.driver_binary {
            reasons.push(Reason::DriverFiles);
        }
        if stats.incomplete {
            reasons.push(Reason::Incomplete);
        }
        if self.used_by_other(&root) {
            reasons.push(Reason::StillUsed);
        }
        // What is left there may be another product's, unless the app's own uninstaller was in it.
        if matches!(self.e.proof, Proof::Name | Proof::Installer) && !has_apps_name(&root, &self.e.name, &self.e.publisher) {
            reasons.push(Reason::OtherName);
        }
        self.add(&root, true, reasons, "The app's install folder, still on disk", Some(stats.size));
    }

    fn visit(&mut self, dir: &Path, depth: u8, parent: Option<&str>, data: bool, caches_only: bool) {
        let profile_parent = data && self.roots.user_data.iter().any(|root| {
            inventory::same_path(dir, root)
                || (parent.is_some_and(|parent| self.data_publisher(parent))
                    && dir.parent().is_some_and(|parent| inventory::same_path(parent, root)))
        });
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut folders: Vec<(PathBuf, String)> = Vec::new();
        for entry in entries.flatten() {
            if entry.metadata().is_ok_and(|m| m.is_dir() && !is_link(&m)) {
                folders.push((entry.path(), entry.file_name().to_string_lossy().into_owned()));
            }
        }
        for (path, name) in folders {
            if self.root_dir.as_ref().is_some_and(|root| inventory::within(&path, root)) {
                continue;
            }
            let matched = self
                .name
                .find(&name)
                .and_then(|found| found.here(parent.is_some_and(|parent| self.data_publisher(parent))))
                // Microsoft's folder holds Windows' and every other product's: only the app's own name counts there.
                .filter(|found| *found != NameMatch::Dodgy || !parent.is_some_and(|parent| parent.eq_ignore_ascii_case("Microsoft")));
            // A folder that has another installed app's name is that app's, with all that is in it.
            if !matched.is_some_and(NameMatch::is_sure) && self.names_other_app(&name) {
                continue;
            }
            let holds_root = self.root_dir.as_ref().is_some_and(|root| inventory::within(root, &path));
            let app_data = data && self.owns_data_folder(&name, parent);
            if app_data && !holds_root && !self.used_by_other(&path) {
                self.cache_folders(&path, 0);
            }
            if !caches_only && !holds_root {
                self.rate_folder(&path, &name, depth, parent, matched, app_data && profile_parent);
            }
            if !app_data && (matched.is_none() || (data && self.data_publisher(&name))) && depth < MAX_DEPTH {
                self.visit(&path, depth + 1, Some(&name), data, caches_only);
            }
        }
    }

    fn owns_data_folder(&self, name: &str, parent: Option<&str>) -> bool {
        let product = normalize(&self.e.name, "");
        let directory = normalize(name, "");
        if product.chars().count() < 4 || is_generic(name) || self.similar_app(&self.e.name) {
            return false;
        }
        if directory == product || directory.replace(' ', "") == product.replace(' ', "") {
            return true;
        }
        // A product can have a longer data-folder name under its publisher.
        parent.is_some_and(|parent| self.data_publisher(parent))
            && directory.strip_suffix(" browser") == Some(product.as_str())
    }

    fn data_publisher(&self, name: &str) -> bool {
        self.publisher_folders.contains(&normalize(name, "").replace(' ', ""))
    }

    fn names_other_app(&self, name: &str) -> bool {
        let name = normalize(name, "").replace(' ', "");
        name.chars().count() >= 4 && self.other_apps.contains(&name)
    }

    fn cache_folders(&mut self, folder: &Path, depth: u8) {
        if depth >= CACHE_DEPTH || self.budget == 0 || guard::check_path(folder, self.places, None).is_err() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        let parent = folder.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        for entry in entries.flatten() {
            if self.budget == 0 { break; }
            self.budget -= 1;
            if !entry.metadata().is_ok_and(|meta| meta.is_dir() && !is_link(&meta)) { continue; }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let path = entry.path();
            if CACHE_NAMES.contains(&name.as_str()) || (parent.eq_ignore_ascii_case("Service Worker") && name == "scriptcache") {
                self.add_cache_folder(&path, "Cache from the removed app");
            } else if matches!(name.as_str(), "user data" | "default" | "partitions" | "ebwebview" | "webview2" | "localcache" | "ac" | "service worker")
                || name.ends_with(".webview2")
                || name.strip_prefix("profile ").is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
                || (parent.eq_ignore_ascii_case("Partitions") && !PROFILE_DATA.contains(&name.as_str()))
            {
                self.cache_folders(&path, depth + 1);
            }
        }
    }

    fn similar_app(&self, name: &str) -> bool {
        [normalize(name, ""), normalize(name, &self.e.publisher)]
            .iter()
            .any(|form| !form.is_empty() && self.other_names.iter().any(|other| other.contains(form.as_str())))
    }

    fn rate_folder(&mut self, path: &Path, name: &str, depth: u8, parent: Option<&str>, matched: Option<NameMatch>, profile: bool) {
        let publisher_named = self.data_publisher(name);
        if matched.is_none() && !publisher_named && !profile {
            return;
        }
        let mut profile_stats = None;
        if profile && !self.needs_admin(path) && !self.used_by_other(path) {
            let stats = self.walk(path, true);
            if safe_contents(&stats, true) {
                self.add(path, true, vec![Reason::AppData], "Data and settings from the removed app", Some(stats.size));
                return;
            }
            profile_stats = Some(stats);
        }
        let inside = children(path);
        let names_match =
            !inside.files && !inside.incomplete && inside.dirs.iter().all(|d| self.name.find(d).is_some());
        // A publisher's folder goes only when the app's folders are all it holds.
        if matched.is_none() && !(publisher_named && !inside.dirs.is_empty() && names_match) {
            return;
        }
        let stats = profile_stats.unwrap_or_else(|| self.walk(path, true));
        let all_matched = names_match && !stats.incomplete;
        if matched.is_none() && !all_matched {
            return;
        }
        let mut reasons = Vec::new();
        reasons.push(match matched {
            Some(NameMatch::Exact | NameMatch::UnderPublisher) => Reason::Exact,
            Some(NameMatch::Close) => Reason::Close,
            Some(NameMatch::Short) => Reason::ShortName,
            Some(NameMatch::Dodgy) => Reason::Dodgy,
            None => Reason::NameIsPublisher,
        });
        // An app called like its maker (Dropbox, Spotify) is meant, unless the maker has others here.
        if matched.is_some() && publisher_named && !(self.name.is_whole(name) && !self.publisher_has_others) {
            reasons.push(Reason::NameIsPublisher);
        }
        reasons.push(Reason::Depth(depth));
        if parent.is_some_and(|parent| self.data_publisher(parent)) {
            reasons.push(Reason::PublisherParent);
        }
        if all_matched {
            reasons.push(Reason::EmptyOrAllMatched);
        }
        if stats.incomplete {
            reasons.push(Reason::Incomplete);
        }
        if self.used_by_other(path) {
            reasons.push(Reason::StillUsed);
        }
        if stats.unknown_executable {
            // Updaters and plugins live in an app's data folder: its name says whose they are.
            let named = matched.is_some_and(NameMatch::is_sure) && !self.used_by_other(path);
            reasons.push(if named { Reason::ProgramsInside } else { Reason::Executables });
        }
        if stats.files > MANY_FILES && !matched.is_some_and(NameMatch::is_sure) {
            reasons.push(Reason::ManyFiles);
        }
        if is_generic(name) {
            reasons.push(Reason::Generic);
        }
        if self.similar_app(name) {
            reasons.push(Reason::SimilarApp);
        }
        if stats.personal {
            reasons.push(Reason::PersonalFiles);
        }
        if stats.driver_binary {
            reasons.push(Reason::DriverFiles);
        }
        self.add(path, true, reasons, "A folder the app left behind", Some(stats.size));
    }

    fn msi_files(&mut self) {
        // Only an install folder that was accepted and listed makes its files the app's own,
        // and then the folder already covers them.
        let root_listed = self.root.clone().filter(|root| {
            self.found.iter().any(|(_, _, c)| matches!(&c.target, Some(Target::Path { path, .. }) if inventory::same_path(path, root)))
        });
        // Folders count only inside the app's own folder, which covers them.
        let files: Vec<(PathBuf, Metadata)> = self
            .e
            .msi_files
            .iter()
            .filter(|path| !root_listed.as_ref().is_some_and(|root| inventory::within(path, root)))
            .filter_map(|path| Some((path.clone(), std::fs::symlink_metadata(path).ok()?)))
            .filter(|(_, meta)| !is_link(meta) && !meta.is_dir())
            .collect();
        let whole = self.whole_folders(&files);
        for folder in &whole {
            let stats = self.walk(folder, true);
            let mut reasons = vec![Reason::Explicit, Reason::SharedMsiFile];
            if stats.personal {
                reasons.push(Reason::PersonalFiles);
            }
            if stats.incomplete {
                reasons.push(Reason::Incomplete);
            }
            if self.used_by_other(folder) {
                reasons.push(Reason::StillUsed);
            }
            self.add(folder, true, reasons, "A folder of files the app's installer put on disk", Some(stats.size));
        }
        for (path, meta) in files {
            if whole.iter().any(|folder| inventory::within(&path, folder)) {
                continue;
            }
            let mut reasons = vec![Reason::Explicit, Reason::SharedMsiFile];
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if personal_file(&name, true) {
                reasons.push(Reason::PersonalFiles);
            }
            if self.used_by_other(&path) {
                reasons.push(Reason::StillUsed);
            }
            self.add(&path, false, reasons, "A file the app's installer put on disk", Some(meta.len()));
        }
    }

    /// The folders that hold nothing but these files: each is one finding instead
    /// of one for every file. Never a place many apps put things in.
    fn whole_folders(&self, files: &[(PathBuf, Metadata)]) -> Vec<PathBuf> {
        let key = |path: &Path| path.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
        let known: HashSet<String> = files.iter().map(|(path, _)| key(path)).collect();
        let mut seen: std::collections::HashMap<PathBuf, bool> = std::collections::HashMap::new();
        fn only_known(dir: &Path, known: &HashSet<String>, key: &dyn Fn(&Path) -> String, seen: &mut std::collections::HashMap<PathBuf, bool>) -> bool {
            if let Some(answer) = seen.get(dir) {
                return *answer;
            }
            let answer = std::fs::read_dir(dir).is_ok_and(|entries| {
                entries.into_iter().all(|entry| {
                    let Ok(entry) = entry else { return false };
                    match entry.metadata() {
                        Ok(meta) if is_link(&meta) => false,
                        Ok(meta) if meta.is_dir() => only_known(&entry.path(), known, key, seen),
                        Ok(_) => known.contains(&key(&entry.path())),
                        Err(_) => false,
                    }
                })
            });
            seen.insert(dir.to_path_buf(), answer);
            answer
        }
        let mut whole: Vec<PathBuf> = Vec::new();
        // A few files are clearer one by one.
        if files.len() < FEW_FILES {
            return whole;
        }
        for (path, _) in files {
            if whole.iter().any(|folder| inventory::within(path, folder)) {
                continue;
            }
            let highest = path
                .ancestors()
                .skip(1)
                .take_while(|dir| names_of(dir).len() > 2 && guard::check_path(dir, self.places, None).is_ok())
                .take_while(|dir| only_known(dir, &known, &key, &mut seen))
                .last();
            whole.extend(highest.map(Path::to_path_buf));
        }
        whole
    }

    fn shortcut_is_the_apps(&self, path: &Path) -> bool {
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")) {
            return false;
        }
        let Some(link) = crate::uninstall::shortcuts::load_link(path) else { return false };
        let Some(target) = crate::uninstall::shortcuts::link_target(&link) else { return false };
        self.executables.iter().any(|exe| inventory::same_path(exe, &target))
            || self.root.as_ref().is_some_and(|root| inventory::within(&target, root))
    }

    /// A shortcut to something its uninstaller took from the publisher's shared
    /// folder beside the app's (`Image-Line\Shared`).
    fn shortcut_leads_nowhere(&self, path: &Path) -> bool {
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("lnk")) {
            return false;
        }
        let Some(shared) = self.root.as_deref().and_then(Path::parent).filter(|folder| self.data_publisher(&last_name(folder))) else {
            return false;
        };
        crate::uninstall::shortcuts::load_link(path)
            .and_then(|link| crate::uninstall::shortcuts::link_target(&link))
            .is_some_and(|target| {
                inventory::within(&target, shared) && !Claim::any_holds(&self.claims, &target) && inventory::missing_on_local_drive(&target)
            })
    }

    fn shortcuts(&mut self) {
        let _com = crate::disk_analyzer::delete::Com::init();
        for menu in self.roots.start_menu.clone() {
            self.start_menu_folder(&menu, 0, true);
        }
        for desktop in self.roots.desktops.clone() {
            let Ok(entries) = std::fs::read_dir(&desktop) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if entry.metadata().is_ok_and(|m| m.is_file() && !is_link(&m)) && self.shortcut_is_the_apps(&path) {
                    self.add_shortcut(&path);
                }
            }
        }
    }

    fn add_shortcut(&mut self, path: &Path) {
        let size = std::fs::symlink_metadata(path).ok().map(|m| m.len());
        self.add(path, false, vec![Reason::Explicit], "A shortcut to the removed app", size);
    }

    /// A Start Menu folder; a named, matching one made only of the app's
    /// shortcuts goes as a whole, otherwise its shortcuts go one by one.
    fn start_menu_folder(&mut self, dir: &Path, level: u8, is_root: bool) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut mine = Vec::new();
        let mut dead = Vec::new();
        let mut folders = Vec::new();
        let publishers = !is_root && self.data_publisher(&last_name(dir));
        let mut others = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            match entry.metadata() {
                Ok(meta) if meta.is_file() && !is_link(&meta) && self.shortcut_is_the_apps(&path) => mine.push(path),
                Ok(meta) if meta.is_dir() && !is_link(&meta) => {
                    folders.push(path);
                    others += 1;
                }
                Ok(meta) if publishers && meta.is_file() && !is_link(&meta) && self.shortcut_leads_nowhere(&path) => {
                    dead.push((path, meta.len()));
                    others += 1;
                }
                _ => others += 1,
            }
        }
        for (path, size) in dead {
            self.add(&path, false, vec![Reason::DeadShortcut], "A shortcut of the app's publisher to something that is gone", Some(size));
        }
        let named = dir.file_name().is_some_and(|name| self.name.find(&name.to_string_lossy()).is_some());
        if !is_root && named && others == 0 && !mine.is_empty() {
            let stats = self.walk(dir, true);
            let mut reasons = vec![Reason::Explicit];
            if stats.incomplete {
                reasons.push(Reason::Incomplete);
            } else {
                reasons.push(Reason::EmptyOrAllMatched);
            }
            if stats.driver_binary {
                reasons.push(Reason::DriverFiles);
            }
            self.add(dir, true, reasons, "A Start Menu folder of the app's shortcuts", Some(stats.size));
            return;
        }
        for path in mine {
            self.add_shortcut(&path);
        }
        if level < MAX_DEPTH {
            for folder in folders {
                self.start_menu_folder(&folder, level + 1, false);
            }
        }
    }

    fn prefetch_and_dumps(&mut self) {
        if self.exe_names.is_empty() {
            return;
        }
        if let Some(prefetch) = self.roots.prefetch.clone() {
            self.trace_files(&prefetch, Trace::Prefetch);
        }
        for dumps in self.roots.crash_dumps.clone() {
            self.trace_files(&dumps, Trace::CrashDump);
        }
    }

    fn trace_files(&mut self, dir: &Path, trace: Trace) {
        if inventory::unlinked_local_path(dir).is_err() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if trace.executable_name(&name).is_some_and(|exe| self.exe_names.contains(exe))
                && let Ok(metadata) = entry.metadata()
                && metadata.is_file() && !is_link(&metadata)
            {
                self.add(&entry.path(), false, vec![Reason::TraceExecutableName], trace.detail(), Some(metadata.len()));
            }
        }
    }

    /// The two app-specific rules: Visual Studio Code's caches in `%APPDATA%Code`
    /// (the per-user entry, no other Code installed, `Code.exe` not running) and a
    /// Steam game's shader cache (no other installed record has that App ID).
    fn app_caches(&mut self, others: &[Record], rules: &Rules) {
        if self.e.vscode_user
            && !others.iter().any(crate::uninstall::rules::code_product)
            && !(rules.code_running)()
            && let Some(base) = self.roots.roaming.clone().map(|dir| dir.join("Code"))
        {
            for name in crate::uninstall::rules::CODE_CACHES {
                self.add_cache_folder(&base.join(name), "Visual Studio Code cache");
            }
        }
        if let Some(cache) = self.e.steam_cache.clone()
            && !others.iter().any(|other| crate::uninstall::launchers::steam_id(other) == Some(cache.app_id))
        {
            let detail = format!("Steam shader cache for App ID {} in the game's registered library.", cache.app_id);
            self.add_cache_folder(&cache.folder, &detail);
        }
    }

    fn add_cache_folder(&mut self, folder: &Path, detail: &str) {
        if self.budget == 0
            || !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && !is_link(&m))
            || guard::check_path(folder, self.places, None).is_err()
            || self.used_by_other(folder)
        {
            return;
        }
        let stats = self.walk(folder, true);
        if safe_contents(&stats, false) {
            self.add(folder, true, vec![Reason::AppCache], detail, Some(stats.size));
        }
    }

    fn store_package(&mut self, caches_only: bool) {
        let (Some(packages), Some(family)) = (self.roots.packages.clone(), self.e.store_family.clone()) else { return };
        // One path part only; never a way out of the Packages folder.
        if family.is_empty() || family.contains(['\\', '/', ':', '\0']) || family == "." || family == ".." {
            return;
        }
        let path = packages.join(&family);
        if !self.used_by_other(&path) && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !is_link(&m)) {
            self.cache_folders(&path, 0);
            if caches_only { return; }
            let stats = self.walk(&path, true);
            let mut reasons = vec![Reason::Explicit];
            if stats.personal {
                reasons.push(Reason::PersonalFiles);
            }
            if stats.driver_binary {
                reasons.push(Reason::DriverFiles);
            }
            if stats.incomplete {
                reasons.push(Reason::Incomplete);
            }
            self.add(&path, true, reasons, "The Store app's data folder", Some(stats.size));
        }
    }

    /// A finding that holds other findings is no surer than the least sure of them.
    fn reconcile(&mut self) {
        let paths: Vec<(PathBuf, Level)> = self
            .found
            .iter()
            .filter_map(|(_, _, c)| match &c.target {
                Some(Target::Path { path, .. }) => Some((path.clone(), c.view.level)),
                _ => None,
            })
            .collect();
        for (_, _, candidate) in &mut self.found {
            let Some(Target::Path { path, dir: true, .. }) = &candidate.target else { continue };
            let lowest = paths
                .iter()
                .filter(|(inner, _)| inventory::within(inner, path) && !inventory::same_path(inner, path))
                .map(|(_, level)| *level)
                .min();
            if let Some(lowest) = lowest.filter(|lowest| *lowest < candidate.view.level) {
                candidate.view.level = lowest;
                candidate.view.eligible = lowest >= Level::Questionable;
                candidate.view.reasons.push(Reason::ContainsCautiousItem.describe());
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Trace {
    Prefetch,
    CrashDump,
}

impl Trace {
    fn executable_name(self, name: &str) -> Option<&str> {
        match self {
            Self::Prefetch => {
                let (exe, hash) = name.strip_suffix(".pf")?.rsplit_once('-')?;
                (hash.len() == 8 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(exe)
            }
            Self::CrashDump => {
                let (exe, pid) = name.strip_suffix(".dmp")?.rsplit_once('.')?;
                (!pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit())).then_some(exe)
            }
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Prefetch => "Windows startup trace matching this app's executable name",
            Self::CrashDump => "Crash dump matching this app's executable name",
        }
    }
}

pub(super) fn trace_names(executables: &[PathBuf], others: &[Record]) -> HashSet<String> {
    let basename = |path: &Path| path.file_name().map(|name| name.to_string_lossy().to_lowercase());
    let mut names: HashSet<String> = executables.iter()
        .filter_map(|path| basename(path))
        .filter(|name| !super::generic_helper(name))
        .collect();
    for other in others {
        if names.is_empty() {
            break;
        }
        let command = other.command.as_deref().and_then(inventory::parse_registered_command);
        for path in other.icon.iter().chain(command.iter().map(|(exe, _)| exe)) {
            if let Some(name) = basename(path) {
                names.remove(&name);
            }
        }
    }
    names
}

/// Every other installed app's registered folder.
pub(in crate::uninstall) fn claimed_folders(others: &[Record], places: &Places) -> Vec<Claim> {
    let shared = |path: &Path| places.protected_roots.iter().any(|root| inventory::same_path(path, root));
    others
        .iter()
        .filter_map(|record| {
            let raw = record.display.steam_recovered_folder.clone().or_else(|| cleanup::root(record)).or_else(|| {
                let command = record.command.as_deref().and_then(inventory::parse_registered_command);
                super::uninstaller_folder(&command?.0)
            })?;
            inventory::local_path(&raw)?;
            if shared(&raw) {
                return None;
            }
            let claim = Claim::of(record, raw);
            (!claim.resolved().is_some_and(shared)).then_some(claim)
        })
        .collect()
}

/// The install folder as far as it can be trusted (see `root_acceptable`), also
/// refused when it is, holds, or sits inside another installed app's folder.
pub(super) fn vetted_root(e: &Evidence, claimed: &[Claim], places: &Places, rules: &Rules) -> Option<(PathBuf, Trust)> {
    let root = e.root.as_ref()?;
    let trust = root_trusted(root, &e.name, &e.publisher, e.proof, places, rules)?;
    (!Claim::any_touches(claimed, root)).then(|| (root.clone(), trust))
}

/// Everything on disk that belongs to the app, rated. Findings the guard
/// refuses and ones that score Bad are left out.
pub fn scan(e: &Evidence, others: &[Record], roots: &Roots, places: &Places, out: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    scan_observed(e, others, roots, places, out, (&Rules::real(), false), observe);
}

pub(in crate::uninstall) fn scan_caches(e: &Evidence, others: &[Record], out: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    scan_observed(e, others, &Roots::of_this_pc(), &Places::of_this_pc(), out, (&Rules::real(), true), observe);
}

#[cfg(test)]
fn scan_with(e: &Evidence, others: &[Record], roots: &Roots, places: &Places, out: &mut Vec<Candidate>, rules: &Rules) {
    scan_observed(e, others, roots, places, out, (rules, false), &|_| {});
}

fn scan_observed(e: &Evidence, others: &[Record], roots: &Roots, places: &Places, out: &mut Vec<Candidate>, (rules, caches_only): (&Rules, bool), observe: &dyn Fn(&Candidate)) {
    // Programs that sit in another app's folder, or in a folder we do not trust, are not this app's.
    let claims = claimed_folders(others, places);
    let e = &e.filtered_claims(&claims, places, rules);
    let vetted = vetted_root(e, &claims, places, rules);
    let executables = e.executables.clone();
    let exe_names = trace_names(&executables, others);
    let root_media = vetted.as_ref().is_some_and(|(_, trust)| *trust == Trust::ByName);
    let root = vetted.map(|(root, _)| root);
    let root_dir = root.clone().filter(|root| std::fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && !is_link(&m)));
    let mut scanner = Scanner {
        e,
        name: AppName::new(&e.name, &e.publisher),
        roots,
        places,
        root,
        root_dir,
        root_media,
        executables,
        exe_names,
        publisher_folders: publisher_folders(&e.publisher),
        claims,
        other_apps: others.iter().map(|r| normalize(&r.name, "").replace(' ', "")).collect(),
        publisher_has_others: publisher_has_others(&e.publisher, others),
        other_names: others
            .iter()
            .flat_map(|r| [normalize(&r.name, ""), normalize(&r.name, &r.publisher)])
            .filter(|name| !name.is_empty())
            .collect(),
        admin: admin_places(roots),
        budget: rules.budget,
        walk_time: rules.walk_time,
        found: Vec::new(),
        observe,
    };
    if !caches_only {
        scanner.app_caches(others, rules);
        if let Some(root) = scanner.root_dir.clone() {
            scanner.cache_folders(&root, 0);
        }
        scanner.install_folder();
        for root in &roots.program_files {
            scanner.visit(root, 0, None, false, false);
        }
        scanner.msi_files();
        scanner.shortcuts();
        scanner.prefetch_and_dumps();
    }
    for root in &roots.data {
        scanner.visit(root, 0, None, true, caches_only);
    }
    scanner.store_package(caches_only);
    scanner.reconcile();
    out.extend(scanner.found.into_iter().map(|(_, _, candidate)| candidate));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    fn temp(topic: &str) -> PathBuf {
        let dir = super::super::long_temp_dir().join(format!("myle-{topic}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Nothing is protected but Windows, so fixture folders in the temp dir are allowed.
    fn places() -> Places {
        Places { windows: vec![PathBuf::from(r"C:\Windows")], ..Default::default() }
    }

    fn evidence(name: &str, publisher: &str) -> Evidence {
        Evidence { name: name.into(), publisher: publisher.into(), ..Default::default() }
    }

    #[test]
    fn app_profile_caches_are_eligible_independently_of_saved_app_data() {
        let dir = temp("profile-caches");
        let app = dir.join("Grok Bot");
        let caches = [app.join("GPUCache"), app.join(r"Partitions\account-a\Code Cache"), app.join(r"EBWebView\Profile 2\Cache")];
        let state = app.join(r"Local Storage\Cache");
        let unrelated = dir.join(r"Grok Bot Companion\Cache");
        let personal_cache = app.join("CachedData");
        for folder in caches.iter().chain([&state, &unrelated, &personal_cache]) {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("data_0"), b"data").unwrap();
        }
        std::fs::write(app.join("Preferences"), b"profile preferences").unwrap();
        std::fs::write(personal_cache.join("notes.pdf"), b"document").unwrap();
        let roots = Roots { data: vec![dir.clone()], ..Default::default() };
        let mut found = Vec::new();
        scan_with(&evidence("Grok Bot 1.3.0", "SpaceXAI"), &[], &roots, &places(), &mut found, &Rules::real());
        std::fs::remove_dir_all(&dir).unwrap();

        let cache_candidates: Vec<_> = found.iter().filter(|candidate| candidate.view.group == Group::Cache).collect();
        assert_eq!(cache_candidates.len(), caches.len());
        for path in caches {
            assert!(cache_candidates.iter().any(|candidate| {
                candidate.view.level == Level::VeryGood && candidate.view.eligible && candidate.view.size_bytes == Some(4)
                    && matches!(&candidate.target, Some(Target::Path { path: actual, dir: true, .. }) if *actual == path)
            }), "Missing cache {path:?}");
        }
        assert!(found.iter().any(|candidate| candidate.view.level < Level::VeryGood
            && matches!(&candidate.target, Some(Target::Path { path, .. }) if *path == app)));
    }

    #[test]
    fn verified_appdata_includes_saved_settings_and_refuses_shared_or_changed_profiles() {
        let dir = temp("owned-profile");
        let app = dir.join("Grok Bot");
        let unrelated = dir.join("Grok Bot Companion");
        for folder in [&app, &unrelated] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join("Preferences"), b"saved app settings").unwrap();
        }
        let roots = Roots { data: vec![dir.clone()], user_data: vec![dir.clone()], ..Default::default() };
        let e = evidence("Grok Bot 1.3.0", "SpaceXAI");
        let found = run(&e, &[], &roots);
        let profiles: Vec<_> = found.iter().filter(|candidate| candidate.view.group == Group::AppData).collect();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].view.level, Level::VeryGood);
        assert!(profiles[0].view.eligible);
        assert!(!profiles[0].view.contains_personal_data);
        assert!(matches!(&profiles[0].target, Some(Target::Path { path, dir: true, .. }) if *path == app));
        assert!(automatic_directory_is_safe(&app, &[], true));
        assert!(!automatic_directory_is_safe(&app, &[], false));

        let found = run(&e, &[record("Another app", "Other", &app)], &roots);
        assert!(found.iter().all(|candidate| candidate.view.group != Group::AppData));
        std::fs::write(app.join("other.exe"), b"another executable").unwrap();
        assert!(!automatic_directory_is_safe(&app, &[], true));
        assert!(run(&e, &[], &roots).iter().all(|candidate| candidate.view.group != Group::AppData));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn publisher_and_browser_layouts_do_not_claim_another_installed_apps_cache() {
        let dir = temp("publisher-caches");
        let product = dir.join(r"BraveSoftware\Brave-Browser");
        let cache = product.join(r"User Data\Default\Cache");
        std::fs::create_dir_all(&cache).unwrap();
        let roots = Roots { data: vec![dir.clone()], ..Default::default() };
        let e = evidence("Brave", "Brave Software Inc.");
        let mut found = Vec::new();
        scan_with(&e, &[], &roots, &places(), &mut found, &Rules::real());
        let mut claimed = Vec::new();
        scan_with(&e, &[record("Other Browser", "Other", &product)], &roots, &places(), &mut claimed, &Rules::real());
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(found.iter().any(|candidate| candidate.view.group == Group::Cache
            && matches!(&candidate.target, Some(Target::Path { path, .. }) if *path == cache)));
        assert!(claimed.iter().all(|candidate| candidate.view.group != Group::Cache));
    }

    fn record(name: &str, publisher: &str, location: &Path) -> Record {
        use crate::uninstall::inventory::{Identity, Scope, View};
        Record {
            identity: Identity::Desktop { scope: Scope::User, view: View::Registry64, key: name.into() },
            name: name.into(),
            publisher: publisher.into(),
            version: "1.0".into(),
            location: Some(location.to_path_buf()),
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        }
    }

    fn run(e: &Evidence, others: &[Record], roots: &Roots) -> Vec<Candidate> {
        let mut out = Vec::new();
        scan_with(e, others, roots, &places(), &mut out, &Rules::new(&|_| true, &|_| false));
        out
    }

    fn paths(found: &[Candidate]) -> Vec<PathBuf> {
        found
            .iter()
            .filter_map(|c| match &c.target {
                Some(Target::Path { path, .. }) => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    fn at<'a>(found: &'a [Candidate], path: &Path) -> Option<&'a Candidate> {
        found.iter().find(|c| matches!(&c.target, Some(Target::Path { path: p, .. }) if inventory::same_path(p, path)))
    }

    #[test]
    fn exact_named_appdata_folder_is_very_good() {
        let tmp = temp("files-exact");
        std::fs::create_dir_all(tmp.join("data").join("Wand")).unwrap();
        std::fs::write(tmp.join("data").join("Wand").join("a.cfg"), b"12345").unwrap();
        std::fs::create_dir_all(tmp.join("data").join("Other")).unwrap();
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        let view = &found[0].view;
        assert_eq!(view.level, Level::VeryGood);
        assert!(view.eligible);
        assert_eq!(view.size_bytes, Some(5));
        assert!(!view.needs_admin);
        assert!(matches!(&found[0].target, Some(Target::Path { dir: true, .. })));
    }

    #[test]
    fn a_nested_driver_file_keeps_its_folder_out_of_automatic_cleanup() {
        let tmp = temp("files-kernel-driver");
        let folder = tmp.join("Wand");
        let nested = folder.join("bin");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(folder.join("settings.ini"), b"fixture").unwrap();
        assert!(automatic_directory_is_safe(&folder, &[], false));
        std::fs::write(nested.join("filter.SYS"), b"fixture").unwrap();
        let allowed = automatic_directory_is_safe(&folder, &[], false);
        let roots = Roots { data: vec![tmp.clone()], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(!allowed);
        let candidate = at(&found, &folder).expect("folder is available for review");
        assert_eq!(candidate.view.level, Level::Good);
    }

    #[test]
    fn the_shared_publisher_folder_is_kept_when_another_app_uses_it() {
        let tmp = temp("files-publisher");
        let pf = tmp.join("pf");
        std::fs::create_dir_all(pf.join("Adobe").join("Photoshop")).unwrap();
        std::fs::write(pf.join("Adobe").join("Photoshop").join("x.dat"), b"x").unwrap();
        std::fs::create_dir_all(pf.join("Adobe").join("Creative Cloud")).unwrap();
        std::fs::write(pf.join("Adobe").join("Creative Cloud").join("y.dat"), b"y").unwrap();
        let other = record("Creative Cloud", "Adobe Inc.", &pf.join("Adobe").join("Creative Cloud"));
        let roots = Roots { program_files: vec![pf.clone()], ..Default::default() };
        let found = run(&evidence("Photoshop", "Adobe Inc."), &[other], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        let photoshop = at(&found, &pf.join("Adobe").join("Photoshop")).expect("a finding for Photoshop");
        assert_eq!(photoshop.view.level, Level::VeryGood);
        assert!(photoshop.view.needs_admin);
        assert!(at(&found, &pf.join("Adobe")).is_none_or(|c| !c.view.eligible));
        assert!(at(&found, &pf.join("Adobe").join("Creative Cloud")).is_none());
    }

    #[test]
    fn a_publisher_folder_holding_only_the_app_is_good_not_automatic() {
        let tmp = temp("files-publisher-only");
        let pf = tmp.join("pf");
        std::fs::create_dir_all(pf.join("Adobe").join("Photoshop")).unwrap();
        let roots = Roots { program_files: vec![pf.clone()], ..Default::default() };
        let found = run(&evidence("Photoshop", "Adobe Inc."), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(at(&found, &pf.join("Adobe")).expect("the publisher folder").view.level, Level::Good);
    }

    #[test]
    fn a_folder_with_saves_is_shown_but_never_very_good() {
        let tmp = temp("files-saves");
        std::fs::create_dir_all(tmp.join("data").join("Game").join("saves")).unwrap();
        std::fs::write(tmp.join("data").join("Game").join("saves").join("x.sav"), b"s").unwrap();
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Game", "Acme"), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].view.level, Level::Questionable);
        assert!(found[0].view.eligible);
    }

    #[test]
    fn a_junction_inside_a_leftover_is_not_followed() {
        let tmp = temp("files-junction");
        let wand = tmp.join("data").join("Wand");
        let elsewhere = tmp.join("elsewhere");
        std::fs::create_dir_all(&wand).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(wand.join("own.txt"), b"1234").unwrap();
        std::fs::write(elsewhere.join("big.bin"), vec![0u8; 4096]).unwrap();
        let made = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "mklink", "/J"]).arg(wand.join("link")).arg(&elsewhere).output().unwrap();
        assert!(made.status.success());
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        let _ = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(wand.join("link")).output();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].view.size_bytes, Some(4));
        assert!(paths(&found).iter().all(|p| !p.starts_with(&elsewhere) && p.file_name().is_some_and(|n| n != "link")));
    }

    #[test]
    fn a_junction_as_a_leftover_itself_is_skipped() {
        let tmp = temp("files-junction-top");
        let elsewhere = tmp.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(tmp.join("data")).unwrap();
        let made = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "mklink", "/J"]).arg(tmp.join("data").join("Wand")).arg(&elsewhere).output().unwrap();
        assert!(made.status.success());
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        let _ = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(tmp.join("data").join("Wand")).output();
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(found.is_empty());
    }

    fn make_shortcut(path: &Path, target: &Path) {
        let _com = crate::disk_analyzer::delete::Com::init();
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(target.as_os_str())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(path.as_os_str()), true).unwrap();
        }
    }

    #[test]
    fn shortcuts_to_captured_executables_are_explicit() {
        let tmp = temp("files-shortcuts");
        let menu = tmp.join("menu");
        std::fs::create_dir_all(&menu).unwrap();
        let exe = tmp.join("gone").join("Wand.exe");
        make_shortcut(&menu.join("Wand.lnk"), &exe);
        make_shortcut(&menu.join("Unrelated.lnk"), &tmp.join("gone").join("Other.exe"));
        let mut e = evidence("Wand", "Acme");
        e.executables = vec![exe];
        let roots = Roots { start_menu: vec![menu.clone()], ..Default::default() };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        assert_eq!(found[0].view.level, Level::VeryGood);
        assert!(matches!(&found[0].target, Some(Target::Path { dir: false, .. })));
        assert!(inventory::same_path(&paths(&found)[0], &menu.join("Wand.lnk")));
    }

    /// FL Studio left "More…" behind: its uninstaller took what it led to, in the
    /// folder Image-Line's apps share.
    #[test]
    fn a_publishers_shortcut_to_something_gone_is_offered_but_never_automatic() {
        let tmp = temp("files-dead-shortcut");
        let (menu, vendor) = (tmp.join("menu"), tmp.join("pf").join("Image-Line"));
        let in_menu = menu.join("Image-Line");
        std::fs::create_dir_all(&in_menu).unwrap();
        std::fs::create_dir_all(vendor.join("Shared")).unwrap();
        std::fs::write(vendor.join("Shared").join("kept.dll"), b"x").unwrap();
        make_shortcut(&in_menu.join("More.lnk"), &vendor.join("Shared").join("Start"));
        make_shortcut(&in_menu.join("Kept.lnk"), &vendor.join("Shared").join("kept.dll"));
        make_shortcut(&in_menu.join("Elsewhere.lnk"), &tmp.join("gone").join("a.exe"));
        make_shortcut(&in_menu.join("Other app.lnk"), &vendor.join("Other").join("gone.exe"));
        // Not in the publisher's own Start Menu folder.
        make_shortcut(&menu.join("Loose.lnk"), &vendor.join("Shared").join("Start"));
        let mut e = evidence("FL Studio 2026", "Image-Line");
        e.root = Some(vendor.join("FL Studio 2026"));
        let roots = Roots { start_menu: vec![menu.clone()], ..Default::default() };
        let found = run(&e, &[record("Other", "Image-Line", &vendor.join("Other"))], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(paths(&found), [in_menu.join("More.lnk")]);
        assert_eq!(found[0].view.level, Level::Good);
    }

    #[test]
    fn a_start_menu_folder_of_only_such_shortcuts_goes_whole_and_desktop_links_inside_root_match() {
        let tmp = temp("files-menu-folder");
        let menu = tmp.join("menu");
        let desktop = tmp.join("desktop");
        let root = tmp.join("pf").join("Wand");
        std::fs::create_dir_all(menu.join("Wand")).unwrap();
        std::fs::create_dir_all(menu.join("Mixed Wand")).unwrap();
        std::fs::create_dir_all(&desktop).unwrap();
        make_shortcut(&menu.join("Wand").join("Wand.lnk"), &root.join("bin").join("wand.exe"));
        make_shortcut(&menu.join("Wand").join("Uninstall.lnk"), &root.join("unins.exe"));
        make_shortcut(&menu.join("Mixed Wand").join("Wand.lnk"), &root.join("wand.exe"));
        std::fs::write(menu.join("Mixed Wand").join("Help.txt"), b"x").unwrap();
        make_shortcut(&desktop.join("Anything.lnk"), &root.join("wand.exe"));
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        let roots = Roots { start_menu: vec![menu.clone()], desktops: vec![desktop.clone()], ..Default::default() };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        let got = paths(&found);
        assert!(got.iter().any(|p| inventory::same_path(p, &menu.join("Wand"))), "{got:?}");
        assert!(!got.iter().any(|p| inventory::within(p, &menu.join("Wand")) && !inventory::same_path(p, &menu.join("Wand"))));
        assert!(got.iter().any(|p| inventory::same_path(p, &menu.join("Mixed Wand").join("Wand.lnk"))));
        assert!(!got.iter().any(|p| inventory::same_path(p, &menu.join("Mixed Wand"))));
        assert!(got.iter().any(|p| inventory::same_path(p, &desktop.join("Anything.lnk"))));
        assert!(found.iter().all(|c| c.view.level == Level::VeryGood));
    }

    #[test]
    fn installation_and_package_folders_are_stronger_evidence_than_windows_traces() {
        let tmp = temp("files-explicit");
        let root = tmp.join("pf").join("Wand");
        let prefetch = tmp.join("prefetch");
        let dumps = tmp.join("dumps");
        let packages = tmp.join("packages");
        for dir in [&root, &prefetch, &dumps, &packages.join("Wand.App_abc"), &packages.join("Other_abc")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(root.join("f.dll"), b"x").unwrap();
        for name in ["WAND.EXE-1A2B3C4D.pf", "WANDER.EXE-1A2B3C4D.pf", "WAND.EXE-NOTAHASH.pf"] {
            std::fs::write(prefetch.join(name), b"x").unwrap();
        }
        for name in ["wand.exe.1234.dmp", "wand.exe.dmp", "wander.exe.1234.dmp"] {
            std::fs::write(dumps.join(name), b"x").unwrap();
        }
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        e.executables = vec![root.join("Wand.exe")];
        e.store_family = Some("Wand.App_abc".into());
        let roots = Roots {
            prefetch: Some(prefetch.clone()),
            crash_dumps: vec![dumps.clone()],
            packages: Some(packages.clone()),
            ..Default::default()
        };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        let got = paths(&found);
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(level_of(&found, &root), Some(Level::VeryGood));
        assert_eq!(level_of(&found, &packages.join("Wand.App_abc")), Some(Level::VeryGood));
        assert_eq!(level_of(&found, &prefetch.join("WAND.EXE-1A2B3C4D.pf")), Some(Level::Good));
        assert_eq!(level_of(&found, &dumps.join("wand.exe.1234.dmp")), Some(Level::Good));
    }

    #[test]
    fn an_install_folder_with_another_name_waits_for_the_user_unless_its_uninstaller_was_there() {
        let tmp = temp("files-other-name");
        let shared = tmp.join("Kits").join("Facade");
        let release = tmp.join("Wand").join("x64");
        for folder in [&shared, &release] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("a.dll"), b"x").unwrap();
        }
        let level = |root: &Path, proof: Proof| {
            let e = Evidence { root: Some(root.to_path_buf()), proof, ..evidence("Wand", "Acme") };
            level_of(&run(&e, &[], &Roots::default()), root)
        };
        let levels = [Proof::Name, Proof::Installer, Proof::Uninstaller, Proof::Package].map(|proof| level(&shared, proof));
        let named = level(&release, Proof::Installer);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(levels, [Some(Level::Good), Some(Level::Good), Some(Level::VeryGood), Some(Level::VeryGood)]);
        assert_eq!(named, Some(Level::VeryGood), "the name is one folder up");
    }

    #[test]
    fn a_shared_registration_root_does_not_hide_an_apps_files() {
        let tmp = temp("files-shared-registration");
        let shared = tmp.join("Program Files");
        let root = shared.join("Wand");
        std::fs::create_dir_all(&root).unwrap();
        let e = Evidence { root: Some(root.clone()), ..evidence("Wand", "Acme") };
        let mut places = places();
        places.protected_roots.push(shared.clone());
        let rules = Rules::new(&|_| true, &|_| false);

        let mut found = Vec::new();
        scan_with(&e, &[record("Other App", "Other", &shared)], &Roots::default(), &places, &mut found, &rules);
        let mut owned = Vec::new();
        scan_with(&e, &[record("Other App", "Other", &root)], &Roots::default(), &places, &mut owned, &rules);
        let _ = std::fs::remove_dir_all(&tmp);

        assert_eq!(level_of(&found, &root), Some(Level::VeryGood));
        assert!(at(&owned, &root).is_none());
    }

    fn level_of(found: &[Candidate], path: &Path) -> Option<Level> {
        at(found, path).map(|c| c.view.level)
    }

    fn has(found: &[Candidate], path: &Path, reason: Reason) -> bool {
        at(found, path).is_some_and(|c| c.view.reasons.contains(&reason.describe()))
    }

    // R30, S1
    #[test]
    fn msi_entries_inside_the_listed_install_folder_are_covered_by_it_and_outside_it_are_capped_at_good() {
        let tmp = temp("files-msi");
        let root = tmp.join("pf").join("Wand");
        let shared = tmp.join("shared");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(shared.join("dir")).unwrap();
        std::fs::write(root.join("a.dll"), b"x").unwrap();
        std::fs::write(root.join("sub").join("b.dll"), b"x").unwrap();
        std::fs::write(shared.join("wand.dll"), b"x").unwrap();
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        e.msi_files = vec![root.join("a.dll"), root.join("sub"), shared.join("wand.dll"), shared.join("dir")];
        let roots = Roots { program_files: vec![tmp.join("pf")], ..Default::default() };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &root), Some(Level::VeryGood));
        assert!(at(&found, &root.join("a.dll")).is_none(), "the install folder already covers it");
        assert!(at(&found, &root.join("sub")).is_none());
        assert_eq!(level_of(&found, &shared.join("wand.dll")), Some(Level::Good));
        assert!(at(&found, &shared.join("dir")).is_none(), "folders count only under the root");
    }

    // S1
    #[test]
    fn msi_entries_in_a_shared_install_folder_are_treated_as_outside_and_checked_for_use() {
        let tmp = temp("files-msi-shared");
        let root = tmp.join("pf").join("Wand");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.dll"), b"x").unwrap();
        std::fs::write(root.join("sub").join("b.dll"), b"x").unwrap();
        let other = record("Wand Suite", "Acme", &root.join("sub"));
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        e.msi_files = vec![root.join("a.dll"), root.join("sub").join("b.dll")];
        let found = run(&e, &[other], &Roots { program_files: vec![tmp.join("pf")], ..Default::default() });
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(at(&found, &root).is_none(), "a folder another app is in is not the app's own");
        assert_eq!(level_of(&found, &root.join("a.dll")), Some(Level::Good));
        assert!(has(&found, &root.join("a.dll"), Reason::SharedMsiFile));
        assert!(at(&found, &root.join("sub").join("b.dll")).is_none(), "used by another app");
    }

    // S1
    #[test]
    fn msi_files_that_look_personal_are_capped() {
        let tmp = temp("files-msi-personal");
        std::fs::write(tmp.join("holiday.jpg"), b"x").unwrap();
        let mut e = evidence("Wand", "Acme");
        e.msi_files = vec![tmp.join("holiday.jpg")];
        let found = run(&e, &[], &Roots::default());
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &tmp.join("holiday.jpg")), Some(Level::Questionable));
    }

    // S2
    #[test]
    fn an_untrusted_install_folder_gives_no_install_folder_finding_and_no_root_shortcuts() {
        let tmp = temp("files-untrusted");
        let menu = tmp.join("menu");
        let root = tmp.join("games");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let exe = tmp.join("bin").join("wand.exe");
        make_shortcut(&menu.join("Exact.lnk"), &exe);
        make_shortcut(&menu.join("Neighbour.lnk"), &root.join("other.exe"));
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        e.executables = vec![exe];
        let roots = Roots { start_menu: vec![menu.clone()], ..Default::default() };
        // The real app-folder test: a folder in the temp dir is not an app folder.
        let mut found = Vec::new();
        let reported = std::cell::RefCell::new(Vec::new());
        scan(&e, &[], &roots, &places(), &mut found, &|candidate| {
            reported.borrow_mut().push(cleanup::activity_key(candidate));
        });
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(at(&found, &root).is_none());
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        assert_eq!(reported.into_inner(), [cleanup::activity_key(&found[0])]);
        assert!(inventory::same_path(&paths(&found)[0], &menu.join("Exact.lnk")));
    }

    // S2, T4
    #[test]
    fn a_root_that_holds_or_sits_inside_another_apps_folder_is_rejected() {
        let tmp = temp("files-root-rules");
        let pf = tmp.join("pf");
        std::fs::create_dir_all(pf.join("Adobe").join("Photoshop")).unwrap();
        std::fs::create_dir_all(pf.join("Wand").join("inner")).unwrap();
        let other = record("Photoshop", "Adobe Inc.", &pf.join("Adobe").join("Photoshop"));
        let roots = Roots { program_files: vec![pf.clone()], ..Default::default() };

        let mut holds = evidence("Wand", "Adobe Inc.");
        holds.root = Some(pf.join("Adobe"));
        let found = run(&holds, &[other], &roots);
        assert!(at(&found, &pf.join("Adobe")).is_none(), "holds another app's folder");

        let mut nested = evidence("Photoshop", "Adobe Inc.");
        nested.root = Some(pf.join("Adobe").join("Photoshop").join("deeper"));
        std::fs::create_dir_all(pf.join("Adobe").join("Photoshop").join("deeper")).unwrap();
        let other = record("Photoshop CC", "Adobe Inc.", &pf.join("Adobe").join("Photoshop"));
        let found = run(&nested, &[other], &roots);
        assert!(at(&found, &pf.join("Adobe").join("Photoshop").join("deeper")).is_none(), "inside another app's folder");

        let mut named = evidence("Wand", "Acme");
        named.root = Some(pf.join("Wand"));
        let found = run(&named, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &pf.join("Wand")), Some(Level::VeryGood));
    }

    // T4, T6: the "claimed" check changes what shortcuts and MSI entries do
    #[test]
    fn a_rejected_root_makes_neither_its_shortcuts_nor_its_executables_the_apps() {
        let tmp = temp("files-claimed");
        let menu = tmp.join("menu");
        let root = tmp.join("pf").join("Wand");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(&menu).unwrap();
        make_shortcut(&menu.join("Inside.lnk"), &root.join("wand.exe"));
        make_shortcut(&menu.join("Suite.lnk"), &root.join("sub").join("suite.exe"));
        let other = record("Wand Suite", "Acme", &root.join("sub"));
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        // Both programs were collected from the root before it was known to be shared.
        e.executables = vec![root.join("wand.exe"), root.join("sub").join("suite.exe")];
        let roots = Roots { start_menu: vec![menu.clone()], ..Default::default() };
        let rejected = run(&e, &[other], &roots);
        let accepted = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(rejected.is_empty(), "{:?}", rejected.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        assert_eq!(accepted.len(), 3, "the root and both shortcuts");
    }

    // T1
    #[test]
    fn programs_in_another_apps_folder_or_an_untrusted_root_are_not_evidence() {
        let tmp = temp("files-exes");
        let menu = tmp.join("menu");
        let dumps = tmp.join("dumps");
        let steam = tmp.join("Steam");
        std::fs::create_dir_all(&menu).unwrap();
        std::fs::create_dir_all(&dumps).unwrap();
        std::fs::create_dir_all(&steam).unwrap();
        make_shortcut(&menu.join("Steam.lnk"), &steam.join("steam.exe"));
        std::fs::write(dumps.join("steam.exe.1234.dmp"), b"x").unwrap();
        make_shortcut(&menu.join("Photoshop.lnk"), &tmp.join("Adobe").join("Photoshop.exe"));
        std::fs::write(dumps.join("photoshop.exe.77.dmp"), b"x").unwrap();
        let mut e = evidence("Game", "Acme");
        e.root = Some(tmp.join("Adobe"));
        e.executables = vec![steam.join("steam.exe"), tmp.join("Adobe").join("Photoshop.exe")];
        // Steam is installed: its folder is another app's. The Adobe folder is rejected by the guard.
        let steam_app = record("Steam", "Valve", &steam);
        let mut places = places();
        places.protected_roots = vec![tmp.join("Adobe")];
        let roots = Roots { start_menu: vec![menu.clone()], crash_dumps: vec![dumps.clone()], ..Default::default() };
        let mut found = Vec::new();
        scan_with(&e, &[steam_app], &roots, &places, &mut found, &Rules::new(&|_| true, &|_| false));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(found.is_empty(), "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
    }

    // S8, T2, T3
    #[test]
    fn install_folders_outside_program_files_are_trusted_when_their_name_says_so() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &real);
        assert_eq!(check(r"C:\Riot Games\League of Legends", "League of Legends", "Riot Games"), Some(Trust::ByName));
        assert_eq!(check(r"C:\Games", "Wand", "Acme"), None, "one level below the drive");
        assert_eq!(check(r"C:\Games\Stuff", "Wand", "Acme"), None, "the last part names neither");
        assert_eq!(check(r"C:\Riot Games", "Riot Client", "Riot Games"), None, "one level below the drive");
        assert_eq!(check(r"C:\Games\Acme", "Wand", "Acme"), Some(Trust::ByName), "the last part is the publisher");
        assert_eq!(check(r"C:\Games\Acme", "Wand", "Acme Corporation"), None, "only the whole publisher counts");
        // The guard still decides first.
        assert_eq!(check(r"C:\Windows\Wand", "Wand", "Acme"), None);
        // T2: Documents, Program Files subfolders and other profile folders are never vouched for by name alone.
        assert_eq!(check(r"C:\Users\Someone\Documents\Blender", "Blender", "Blender Foundation"), None);
        assert_eq!(check(r"C:\Program Files\Common Files\Blender", "Blender", "Acme"), None);
        assert_eq!(check(r"C:\Program Files (x86)\Microsoft", "Microsoft Edge", "Microsoft Corporation"), None);
    }

    // RHI: Inno Setup reports "RHI version 2.8.8.0", whose normalization leaves
    // "rhi version". The three-character folder never reached the four
    // characters `compare` needs, so the install folder was never trusted and
    // its leftovers were offered one file at a time.
    #[test]
    fn a_short_name_with_a_version_suffix_still_trusts_its_folder() {
        let places = places();
        let yes = Rules::new(&|_| true, &|_| false);
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &yes);
        assert_eq!(
            check(r"C:\Program Files\RHI", "RHI version 2.8.8.0", "RankFTW"),
            Some(Trust::ProgramRoot)
        );
        // Only the first word plus version noise: a name with real words after
        // it must not make a publisher-named folder the app's own.
        assert_eq!(check(r"C:\Program Files\EA", "EA Sports FC 24", "Electronic Arts"), None);
        // An app that has its publisher's name is in the folder of that name.
        assert_eq!(check(r"C:\Program Files\Dropbox", "Dropbox version 1.0", "Dropbox, Inc."), Some(Trust::ProgramRoot));
    }

    // T2: Program Files roots still go by the app-folder rule and the full publisher
    #[test]
    fn a_program_files_root_needs_its_full_name() {
        let places = places();
        let yes = Rules::new(&|_| true, &|_| false);
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &yes);
        assert_eq!(check(r"C:\Program Files\Adobe", "Photoshop", "Adobe Inc."), None, "the first word of the publisher is not enough");
        // U6: directly inside a shared folder, not even the whole publisher is enough.
        assert_eq!(check(r"C:\Program Files\Adobe Inc", "Photoshop", "Adobe Inc."), None);
        assert_eq!(check(r"C:\Program Files\Adobe\Photoshop", "Photoshop", "Adobe Inc."), Some(Trust::ProgramRoot));
    }

    // U6, V1: with the rules the app uses
    #[test]
    fn the_publisher_alone_never_vouches_for_a_folder_directly_in_a_shared_one() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &real);
        for root in [
            r"C:\Program Files\Adobe",
            r"C:\Program Files (x86)\Adobe",
            r"C:\ProgramData\Adobe",
            r"D:\ProgramData\Adobe",
            r"C:\Users\Someone\AppData\Roaming\Adobe",
            r"C:\Users\Someone\AppData\Local\Programs\Adobe",
        ] {
            assert_eq!(check(root, "Photoshop", "Adobe"), None, "{root}");
        }
        assert_eq!(check(r"C:\Program Files\Photoshop", "Photoshop", "Adobe"), Some(Trust::ProgramRoot));
        assert_eq!(check(r"C:\ProgramData\Photoshop", "Photoshop", "Adobe"), Some(Trust::ByName), "the app's own name still vouches");
        // Further down a shared folder the app-folder rule alone decides, as before.
        assert_eq!(check(r"C:\Program Files\Adobe\Stuff", "Photoshop", "Adobe"), Some(Trust::ProgramRoot));
        assert_eq!(check(r"C:\ProgramData\Adobe\Adobe", "Photoshop", "Adobe"), Some(Trust::ByName));
        // Outside Program Files and the profiles (S8(b)) the whole publisher still vouches.
        assert_eq!(check(r"C:\Games\Adobe", "Photoshop", "Adobe"), Some(Trust::ByName));
    }

    // Folders of real apps that were refused because they are not called like the app.
    #[test]
    fn what_proves_a_folder_lets_it_have_another_name() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str, proof| root_trusted(Path::new(root), name, publisher, proof, &places, &real);
        for (root, name, publisher, proof) in [
            (r"C:\Program Files\Voicemod V3", "Voicemod", "Voicemod Inc., Sucursal en España", Proof::Uninstaller),
            (r"C:\Program Files\BlueStacks_nxt", "BlueStacks", "now.gg, Inc.", Proof::Uninstaller),
            (r"C:\Program Files\Process Hacker 2", "Process Hacker 2.39 (r124)", "wj32", Proof::Uninstaller),
            (r"C:\Program Files\nodejs", "Node.js", "Node.js Foundation", Proof::Installer),
        ] {
            assert_eq!(check(root, name, publisher, proof), Some(Trust::ProgramRoot), "{root}");
        }
        // A publisher's folder holds its other apps, whoever's uninstaller is in it.
        for root in [r"C:\Program Files\Epic Games", r"C:\Program Files\Epic"] {
            assert_eq!(check(root, "Unreal Tournament", "Epic Games, Inc.", Proof::Uninstaller), None, "{root}");
        }
        assert_eq!(check(r"C:\Program Files\Common", "Wand", "Acme", Proof::Uninstaller), None, "a generic name");
        assert_eq!(check(r"C:\Tools", "Wand", "Acme", Proof::Uninstaller), None, "outside Program Files the name still counts");
        // WinGet's own folder for one portable app, and not its parent.
        let packages = r"C:\Users\Someone\AppData\Local\Microsoft\WinGet\Packages";
        assert_eq!(check(&format!(r"{packages}\Gyan.FFmpeg_Source"), "FFmpeg", "Gyan", Proof::Package), Some(Trust::ProgramRoot));
        assert_eq!(check(packages, "FFmpeg", "Gyan", Proof::Package), None);
        // A vendor's folder in Common Files, and the app's own inside it.
        let shared = r"C:\Program Files\Common Files\Apple";
        assert_eq!(check(&format!(r"{shared}\Mobile Device Support"), "Apple Mobile Device Support", "Apple Inc.", Proof::Installer), Some(Trust::ProgramRoot));
        assert_eq!(check(shared, "Apple Mobile Device Support", "Apple Inc.", Proof::Installer), None);
    }

    #[test]
    fn installer_files_come_as_the_folders_they_fill() {
        let tmp = temp("files-msi-folders");
        let shared = tmp.join("shared");
        let plugin = shared.join("Vendor").join("Plugin");
        std::fs::create_dir_all(plugin.join("locale")).unwrap();
        let mut files = Vec::new();
        for n in 0..14 {
            files.push(plugin.join("locale").join(format!("{n}.ini")));
        }
        files.extend([plugin.join("plugin.dll"), shared.join("own.dll")]);
        for file in &files {
            std::fs::write(file, b"x").unwrap();
        }
        std::fs::write(shared.join("theirs.dll"), b"x").unwrap();
        let mut e = evidence("Deck", "Acme");
        e.msi_files = files;
        let found = run(&e, &[], &Roots::default());
        let mut shown = paths(&found);
        shown.sort();
        // One folder for the fifteen files it holds, and the file that sits beside another's.
        assert_eq!(shown, [shared.join("Vendor"), shared.join("own.dll")]);
        assert!(found.iter().all(|c| c.view.level == Level::Good), "never automatic");

        // A file that is not the installer's keeps its folder, not the others, from going whole.
        std::fs::write(plugin.join("settings.ini"), b"x").unwrap();
        let found = run(&e, &[], &Roots::default());
        let _ = std::fs::remove_dir_all(&tmp);
        let mut shown = paths(&found);
        shown.sort();
        assert_eq!(shown, [plugin.join("locale"), plugin.join("plugin.dll"), shared.join("own.dll")]);
    }

    #[test]
    fn an_app_called_like_its_publisher_owns_the_folder_unless_the_publisher_has_others() {
        let tmp = temp("files-publisher-app");
        let data = tmp.join("data");
        std::fs::create_dir_all(data.join("Dropbox")).unwrap();
        std::fs::write(data.join("Dropbox").join("a.cfg"), b"x").unwrap();
        let roots = Roots { data: vec![data.clone()], ..Default::default() };
        let app = evidence("Dropbox", "Dropbox, Inc.");
        let alone = run(&app, &[], &roots);
        let others = [record("Paper", "Dropbox Inc", Path::new(r"C:\Nowhere\Paper"))];
        let shared = run(&app, &others, &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&alone, &data.join("Dropbox")), Some(Level::VeryGood));
        assert_eq!(level_of(&shared, &data.join("Dropbox")), Some(Level::Good));
    }

    #[test]
    fn a_folder_named_like_another_installed_app_is_left_alone() {
        let tmp = temp("files-other-app");
        let data = tmp.join("data");
        for folder in [r"Wandering\Wand Data", "WandPlus", r"BlueStacks_nxt\Engine"] {
            std::fs::create_dir_all(data.join(folder)).unwrap();
            std::fs::write(data.join(folder).join("a.cfg"), b"x").unwrap();
        }
        let roots = Roots { data: vec![data.clone()], ..Default::default() };
        let others = [record("Wandering", "Other", Path::new(r"C:\Nowhere\Wandering"))];
        let found = run(&evidence("Wand Data", "Acme"), &others, &roots);
        assert!(at(&found, &data.join(r"Wandering\Wand Data")).is_none(), "inside another app's folder");
        // What is left of "Wallpaper Engine" without its publisher names nothing.
        let found = run(&evidence("Wallpaper Engine", "Wallpaper Engine Team"), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(found.is_empty(), "{:?}", found.iter().map(|c| &c.view.label).collect::<Vec<_>>());
    }

    // V4: the K1 clause still refuses a folder that only matches once the publisher is
    // stripped from the name and is just the publisher's first word.
    #[test]
    fn a_folder_that_is_only_the_publishers_first_word_is_never_trusted_by_a_stripped_name() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &real);
        // "Acme Acme" by "Acme Corp" is "acme" once the publisher's first word goes.
        for root in [r"C:\Program Files\Acme", r"C:\Apps\Acme", r"C:\Users\Someone\AppData\Local\Acme"] {
            assert_eq!(check(root, "Acme Acme", "Acme Corp"), None, "{root}");
        }
        // The same stripped match is trusted when the folder is not the publisher's first word.
        assert_eq!(check(r"C:\Program Files\Widgets", "Acme Widgets", "Acme Corp"), Some(Trust::ProgramRoot));
        // Any app could have made a folder called Tools.
        assert_eq!(check(r"C:\Program Files\Tools", "Acme Tools", "Acme Corp"), None);
        assert_eq!(check(r"C:\Program Files\Acme Acme", "Acme Acme", "Acme Corp"), Some(Trust::ProgramRoot));
    }

    // T3
    #[test]
    fn a_shared_folder_is_told_by_the_path_shape_on_any_drive_and_profile() {
        let shared = |p: &str| directly_in_a_shared_folder(Path::new(p));
        assert!(shared(r"D:\Program Files\Zzzzz"));
        assert!(shared(r"E:\Program Files (x86)\Zzzzz"));
        assert!(shared(r"C:\ProgramData\Zzzzz"));
        assert!(shared(r"C:\Users\Other\AppData\Roaming\Zzzzz"));
        assert!(shared(r"C:\Users\Other\AppData\Local\Zzzzz"));
        assert!(shared(r"C:\Users\Other\AppData\LocalLow\Zzzzz"));
        assert!(shared(r"C:\Users\Other\AppData\Local\Programs\Zzzzz"));
        assert!(!shared(r"D:\Program Files\Adobe\Zzzzz"));
        assert!(!shared(r"C:\Users\Other\AppData\Roaming\Adobe\Zzzzz"));
        assert!(!shared(r"C:\Games\Zzzzz"));
        let places = places();
        let yes = Rules::new(&|_| true, &|_| false);
        for root in [r"C:\Program Files (x86)\Zzzzz", r"C:\Users\Other\AppData\Roaming\Zzzzz", r"C:\Users\Other\AppData\Local\Programs\Zzzzz"] {
            assert_eq!(root_acceptable(Path::new(root), "Wand", "Acme", &places, &yes), None, "{root}");
        }
        assert_eq!(
            root_acceptable(Path::new(r"C:\Users\Other\AppData\Roaming\Wand"), "Wand", "Acme", &places, &yes),
            Some(Trust::ProgramRoot)
        );
    }

    // S8
    #[test]
    fn a_trusted_root_outside_program_files_gets_the_install_folder_finding_and_its_media_count() {
        let tmp = temp("files-s8");
        let root = tmp.join("Games").join("Wand");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.dll"), b"x").unwrap();
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        // Neither an app folder nor in an excluded tree: the name rule vouches for it.
        let rules = Rules::new(&|_| false, &|_| false);
        let mut found = Vec::new();
        scan_with(&e, &[], &Roots::default(), &places(), &mut found, &rules);
        assert_eq!(level_of(&found, &root), Some(Level::VeryGood));
        // T2: trusted by its name alone, so pictures in it may be the user's.
        std::fs::write(root.join("render.png"), b"x").unwrap();
        let mut found = Vec::new();
        scan_with(&e, &[], &Roots::default(), &places(), &mut found, &rules);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &root), Some(Level::Questionable));
    }

    // F3
    #[test]
    fn a_similar_app_is_recognised_whichever_way_the_publisher_is_written() {
        let tmp = temp("files-similar");
        std::fs::create_dir_all(tmp.join("data").join("Acme Wand")).unwrap();
        std::fs::write(tmp.join("data").join("Acme Wand").join("a.cfg"), b"x").unwrap();
        let other = record("Acme Wand Pro", "Acme", &tmp.join("elsewhere"));
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[other], &roots);
        let folder = tmp.join("data").join("Acme Wand");
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(has(&found, &folder, Reason::SimilarApp));
        assert_eq!(level_of(&found, &folder), Some(Level::Good));
    }

    // S3
    #[test]
    fn a_walk_that_ran_out_of_budget_is_incomplete_capped_and_never_empty_or_all_matched() {
        let tmp = temp("files-budget");
        let wand = tmp.join("data").join("Wand");
        std::fs::create_dir_all(wand.join("Wand")).unwrap();
        std::fs::write(wand.join("Wand").join("x.txt"), b"x").unwrap();
        std::fs::write(wand.join("Wand").join("y.txt"), b"x").unwrap();
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let mut found = Vec::new();
        scan_with(&evidence("Wand", "Acme"), &[], &roots, &places(), &mut found, &Rules { budget: 2, ..Rules::new(&|_| true, &|_| false) });
        let mut whole = Vec::new();
        scan_with(&evidence("Wand", "Acme"), &[], &roots, &places(), &mut whole, &Rules::new(&|_| true, &|_| false));
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(has(&found, &wand, Reason::Incomplete));
        assert!(!has(&found, &wand, Reason::EmptyOrAllMatched));
        assert_eq!(level_of(&found, &wand), Some(Level::Good));
        assert!(has(&whole, &wand, Reason::EmptyOrAllMatched));
        assert!(!has(&whole, &wand, Reason::Incomplete));
    }

    // S3
    #[test]
    fn a_walk_that_ran_out_of_time_is_incomplete() {
        let tmp = temp("files-deadline");
        let wand = tmp.join("data").join("Wand");
        std::fs::create_dir_all(&wand).unwrap();
        std::fs::write(wand.join("a.txt"), b"x").unwrap();
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let late = Rules { walk_time: Duration::ZERO, ..Rules::new(&|_| true, &|_| false) };
        let mut found = Vec::new();
        scan_with(&evidence("Wand", "Acme"), &[], &roots, &places(), &mut found, &late);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(has(&found, &wand, Reason::Incomplete));
        assert_eq!(level_of(&found, &wand), Some(Level::Good));
    }

    /// Gives a folder its permissions back and removes the fixture, even when an assert fails.
    struct Unlock {
        locked: PathBuf,
        tmp: PathBuf,
    }

    impl Drop for Unlock {
        fn drop(&mut self) {
            let _ = Command::new(crate::apps::process::system32("icacls.exe")).arg(&self.locked).args(["/remove:d", "*S-1-1-0"]).output();
            let _ = std::fs::remove_dir_all(&self.tmp);
        }
    }

    // S3, K4
    #[test]
    fn an_unreadable_folder_makes_the_walk_incomplete() {
        let tmp = temp("files-unreadable");
        let wand = tmp.join("data").join("Wand");
        let locked = wand.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        let _unlock = Unlock { locked: locked.clone(), tmp: tmp.clone() };
        let denied = Command::new(crate::apps::process::system32("icacls.exe")).arg(&locked).args(["/deny", "*S-1-1-0:(RD)"]).output().is_ok_and(|o| o.status.success());
        if !denied || std::fs::read_dir(&locked).is_ok() {
            return; // this machine does not let a folder be made unreadable
        }
        let roots = Roots { data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        assert!(has(&found, &wand, Reason::Incomplete));
        assert_eq!(level_of(&found, &wand), Some(Level::Good));
    }

    // K1
    #[test]
    fn an_install_folder_is_trusted_only_by_a_close_name_or_the_whole_publisher() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &real);
        let photoshop = |root: &str| check(root, "Adobe Photoshop 2024", "Adobe Inc.");
        assert_eq!(photoshop(r"C:\Program Files\Adobe"), None, "the publisher's first word only partly names the app");
        assert_eq!(photoshop(r"C:\Apps\Adobe"), None, "outside Program Files too");
        assert_eq!(photoshop(r"C:\Apps\Adobe Photoshop 2024"), Some(Trust::ByName));
        assert_eq!(photoshop(r"C:\Program Files\Adobe Photoshop 2024"), Some(Trust::ProgramRoot));
        assert_eq!(photoshop(r"C:\Apps\Adobe Inc"), Some(Trust::ByName), "the whole publisher");
        // A partial name never vouches; a close one does.
        assert_eq!(check(r"C:\Apps\Wandering", "Wandering Tools", "X"), None);
        assert_eq!(check(r"C:\Apps\Wanderinx", "Wandering", "X"), Some(Trust::ByName));
        // U8: the app's full name vouches even when it is also the publisher's first word.
        assert_eq!(check(r"C:\Apps\Adobe", "Adobe", "Adobe Systems"), Some(Trust::ByName));
        assert_eq!(check(r"C:\Apps\Adobe Systems", "Adobe", "Adobe Systems"), Some(Trust::ByName));
        assert_eq!(check(r"C:\Apps\Wand", "Wand", "Wand"), Some(Trust::ByName));
    }

    // U8: apps named like their publisher are trusted by their full name, in the
    // shapes Windows installs them in; "Adobe Photoshop 2024" never trusts `…\Adobe`.
    #[test]
    fn an_app_named_like_its_publisher_is_trusted_by_its_full_name() {
        let places = places();
        let real = Rules::real();
        let check = |root: &str, name: &str, publisher: &str| root_acceptable(Path::new(root), name, publisher, &places, &real);
        let appdata = r"C:\Users\Someone\AppData\Local";
        assert_eq!(check(r"C:\Program Files\Dropbox", "Dropbox", "Dropbox, Inc."), Some(Trust::ProgramRoot));
        assert_eq!(check(&format!(r"{appdata}\Discord"), "Discord", "Discord Inc."), Some(Trust::ProgramRoot));
        assert_eq!(check(&format!(r"{appdata}\Wand"), "Wand", "Wand"), Some(Trust::ProgramRoot));
        assert_eq!(check(r"C:\Program Files\Spotify", "Spotify 1.2.3", "Spotify AB"), Some(Trust::ProgramRoot));
        let local_adobe = format!(r"{appdata}\Adobe");
        for root in [r"C:\Program Files\Adobe", r"C:\Program Files (x86)\Adobe", local_adobe.as_str(), r"C:\Apps\Adobe"] {
            assert_eq!(check(root, "Adobe Photoshop 2024", "Adobe Inc."), None, "{root}");
        }
        // The vetted folder is kept as the evidence's install folder.
        let e = Evidence {
            name: "Dropbox".into(),
            publisher: "Dropbox, Inc.".into(),
            root: Some(PathBuf::from(r"C:\Program Files\Dropbox")),
            ..Default::default()
        };
        assert_eq!(e.filtered_with(&[], &places, &real).root, e.root);
    }

    // K3
    #[test]
    fn generic_and_shared_executables_do_not_claim_windows_traces() {
        let tmp = temp("files-generic");
        let prefetch = tmp.join("prefetch");
        let dumps = tmp.join("dumps");
        std::fs::create_dir_all(&prefetch).unwrap();
        std::fs::create_dir_all(&dumps).unwrap();
        for name in ["UPDATE.EXE-1A2B3C4D.pf", "UNINS000.EXE-1A2B3C4D.pf", "WAND.EXE-1A2B3C4D.pf"] {
            std::fs::write(prefetch.join(name), b"x").unwrap();
        }
        for name in ["Update.exe.123.dmp", "unins000.exe.7.dmp", "wand.exe.123.dmp"] {
            std::fs::write(dumps.join(name), b"x").unwrap();
        }
        // The programs sit in the app's own (removed) folder, so they are the app's by their full path (U1).
        let gone = tmp.join("gone");
        let mut e = evidence("Wand", "Acme");
        e.root = Some(gone.clone());
        e.executables = vec![gone.join("Update.exe"), gone.join("unins000.exe"), gone.join("wand.exe")];
        let roots = Roots { prefetch: Some(prefetch.clone()), crash_dumps: vec![dumps.clone()], ..Default::default() };
        let found = run(&e, &[], &roots);
        let other_folder = tmp.join("Other App");
        let mut other = record("Other App", "Other", &other_folder);
        other.icon = Some(other_folder.join("Wand.exe"));
        assert!(run(&e, &[other], &roots).is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
        let got = paths(&found);
        assert_eq!(got.len(), 2, "{got:?}");
        for path in [prefetch.join("WAND.EXE-1A2B3C4D.pf"), dumps.join("wand.exe.123.dmp")] {
            let item = at(&found, &path).expect("possible Windows cache leftover");
            assert_eq!(item.view.group, Group::Cache);
            assert_eq!(item.view.level, Level::Good);
        }
    }

    // K4: the vetting's "inside another app's folder" rule is what keeps this shortcut out
    #[test]
    fn a_root_inside_another_apps_folder_gives_its_shortcuts_no_explicit_link() {
        let tmp = temp("files-nested-root");
        let menu = tmp.join("menu");
        let outer = tmp.join("pf").join("Suite");
        let root = outer.join("Wand");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&menu).unwrap();
        make_shortcut(&menu.join("Wand Tool.lnk"), &root.join("tool.exe"));
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        let roots = Roots { start_menu: vec![menu.clone()], ..Default::default() };
        let nested = run(&e, &[record("Suite", "Acme", &outer)], &roots);
        let alone = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(nested.is_empty(), "{:?}", nested.iter().map(|c| &c.view.label).collect::<Vec<_>>());
        assert_eq!(level_of(&alone, &menu.join("Wand Tool.lnk")), Some(Level::VeryGood), "the same shortcut counts for the app's own folder");
    }

    // S4
    #[test]
    fn a_folder_is_no_surer_than_the_least_sure_finding_inside_it() {
        let tmp = temp("files-nested");
        let wand = tmp.join("data").join("Wand");
        std::fs::create_dir_all(&wand).unwrap();
        std::fs::write(wand.join("lib.dll"), b"x").unwrap();
        let mut e = evidence("Wand", "Acme");
        e.msi_files = vec![wand.join("lib.dll")];
        let found = run(&e, &[], &Roots { data: vec![tmp.join("data")], ..Default::default() });
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &wand.join("lib.dll")), Some(Level::Good));
        assert_eq!(level_of(&found, &wand), Some(Level::Good));
        assert!(has(&found, &wand, Reason::ContainsCautiousItem));
    }

    // S5
    #[test]
    fn the_same_path_found_twice_keeps_the_more_cautious_level() {
        let tmp = temp("files-dedupe");
        let family = tmp.join("packages").join("Wandering.App_abc");
        std::fs::create_dir_all(&family).unwrap();
        std::fs::write(family.join("a.txt"), b"x").unwrap();
        let mut e = evidence("Wandering", "Acme");
        e.store_family = Some("Wandering.App_abc".into());
        // Found as a Store package (Very good) and as a dodgy name match (Questionable).
        let roots = Roots { data: vec![tmp.join("packages")], packages: Some(tmp.join("packages")), ..Default::default() };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(found.len(), 1);
        assert_eq!(level_of(&found, &family), Some(Level::Questionable));
    }

    // S6
    #[test]
    fn public_desktop_and_the_common_start_menu_need_administrator_rights() {
        use crate::storage::known_folder;
        use windows_sys::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_PublicDesktop};
        let admin = admin_places(&Roots::default());
        for id in [&FOLDERID_PublicDesktop, &FOLDERID_CommonPrograms] {
            let folder = known_folder(id).expect("a known folder");
            assert!(admin.iter().any(|p| inventory::same_path(p, &folder)), "{folder:?}");
        }
    }

    #[test]
    fn needs_admin_is_set_under_program_data() {
        use windows_sys::Win32::UI::Shell::FOLDERID_ProgramData;
        let Some(data) = crate::storage::known_folder(&FOLDERID_ProgramData) else { return };
        let base = data.join(format!("myle-admin-{}", uuid::Uuid::new_v4()));
        if std::fs::create_dir_all(base.join("Wand")).is_err() {
            return;
        }
        let found = run(&evidence("Wand", "Acme"), &[], &Roots { data: vec![base.clone()], ..Default::default() });
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(found.len(), 1);
        assert!(found[0].view.needs_admin);
    }

    // S7
    #[test]
    fn media_files_count_as_personal_outside_the_install_folder_only() {
        let tmp = temp("files-media");
        let root = tmp.join("pf").join("Wand");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("logo.png"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("data").join("Wanderer")).unwrap();
        std::fs::write(tmp.join("data").join("Wanderer").join("holiday.jpg"), b"x").unwrap();
        std::fs::create_dir_all(tmp.join("data").join("Wand")).unwrap();
        std::fs::write(tmp.join("data").join("Wand").join("render.png"), b"x").unwrap();
        let mut e = evidence("Wand", "Acme");
        e.root = Some(root.clone());
        let roots = Roots { program_files: vec![tmp.join("pf")], data: vec![tmp.join("data")], ..Default::default() };
        let found = run(&e, &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(level_of(&found, &root), Some(Level::VeryGood), "shipped images do not make the install folder personal");
        assert_eq!(level_of(&found, &tmp.join("data").join("Wand")), Some(Level::Questionable), "pictures count outside the install folder");
    }

    // F5
    #[test]
    fn each_reason_shows_up_where_it_belongs() {
        let tmp = temp("files-reasons");
        let data = tmp.join("data");
        std::fs::create_dir_all(data.join("Acme").join("Wand")).unwrap();
        std::fs::write(data.join("Acme").join("Wand").join("a.txt"), b"x").unwrap();
        let deep = data.join("one").join("two").join("Wandx");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("a.txt"), b"x").unwrap();
        std::fs::create_dir_all(data.join("Wandaa")).unwrap();
        std::fs::write(data.join("Wandaa").join("tool.exe"), b"x").unwrap();
        std::fs::create_dir_all(data.join("Wandbb")).unwrap();
        for i in 0..201 {
            std::fs::write(data.join("Wandbb").join(format!("f{i}.txt")), b"x").unwrap();
        }
        std::fs::create_dir_all(data.join("Data")).unwrap();
        std::fs::write(data.join("Data").join("a.txt"), b"x").unwrap();
        let roots = Roots { data: vec![data.clone()], ..Default::default() };

        let found = run(&evidence("Wand", "Acme"), &[], &roots);
        assert!(has(&found, &data.join("Acme").join("Wand"), Reason::PublisherParent));
        assert_eq!(level_of(&found, &data.join("Acme").join("Wand")), Some(Level::VeryGood));
        // Depth(2): +3 -2 = 1
        let found = run(&evidence("Wandx", "Other"), &[], &roots);
        assert_eq!(level_of(&found, &deep), Some(Level::Questionable));
        let found = run(&evidence("Wandaa", "Acme"), &[], &roots);
        // The app's name on it: the program in it is most likely the app's, and asked about.
        assert!(has(&found, &data.join("Wandaa"), Reason::ProgramsInside));
        assert_eq!(level_of(&found, &data.join("Wandaa")), Some(Level::Good));
        // However many files: the folder has the app's name.
        let found = run(&evidence("Wandbb", "Acme"), &[], &roots);
        assert_eq!(level_of(&found, &data.join("Wandbb")), Some(Level::VeryGood));
        let found = run(&evidence("Data", "Acme"), &[], &roots);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(has(&found, &data.join("Data"), Reason::Generic));
        assert_eq!(level_of(&found, &data.join("Data")), Some(Level::Good));
    }

    #[test]
    fn a_leftover_still_used_by_another_app_is_not_offered() {
        let tmp = temp("files-used");
        let data = tmp.join("data");
        std::fs::create_dir_all(data.join("Wandering")).unwrap();
        std::fs::write(data.join("Wandering").join("a.cfg"), b"x").unwrap();
        std::fs::create_dir_all(data.join("Wanderinx")).unwrap();
        std::fs::write(data.join("Wanderinx").join("a.cfg"), b"x").unwrap();
        let other = record("Wandering Pro", "Acme", &data.join("Wandering"));
        let found = run(&evidence("Wandering", "Acme"), &[other], &Roots { data: vec![data.clone()], ..Default::default() });
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(at(&found, &data.join("Wandering")).is_none());
        assert_eq!(level_of(&found, &data.join("Wanderinx")), Some(Level::Good));
    }

    #[test]
    fn findings_that_the_guard_refuses_are_skipped() {
        let tmp = temp("files-guard");
        let data = tmp.join("data");
        std::fs::create_dir_all(data.join("Wandering")).unwrap();
        std::fs::create_dir_all(data.join("Wanderinx")).unwrap();
        std::fs::write(data.join("Wanderinx").join("a.cfg"), b"x").unwrap();
        let mut protected = places();
        protected.protected_roots = vec![data.join("Wandering")];
        let roots = Roots { data: vec![data.clone()], ..Default::default() };
        let mut out = Vec::new();
        scan_with(&evidence("Wandering", "Acme"), &[], &roots, &protected, &mut out, &Rules::new(&|_| true, &|_| false));
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(out.len(), 1);
        assert!(at(&out, &data.join("Wanderinx")).is_some());
    }

    fn code_evidence() -> Evidence {
        Evidence { vscode_user: true, ..evidence("Microsoft Visual Studio Code (User)", "Microsoft Corporation") }
    }

    fn code_fixture(topic: &str) -> (PathBuf, Roots) {
        let tmp = temp(topic);
        for name in ["Cache", "CachedData", "GPUCache", "Code Cache", "User"] {
            std::fs::create_dir_all(tmp.join("Code").join(name)).unwrap();
            std::fs::write(tmp.join("Code").join(name).join("data"), b"data").unwrap();
        }
        let roots = Roots { roaming: Some(tmp.clone()), ..Default::default() };
        (tmp, roots)
    }

    fn scan_code(e: &Evidence, others: &[Record], roots: &Roots, running: bool) -> Vec<Candidate> {
        let mut out = Vec::new();
        let rules = Rules { code_running: &move || running, ..Rules::new(&|_| true, &|_| false) };
        scan_with(e, others, roots, &places(), &mut out, &rules);
        out
    }

    #[test]
    fn visual_studio_codes_caches_are_explicit_findings_but_never_its_settings() {
        let (tmp, roots) = code_fixture("code-caches");
        let found = scan_code(&code_evidence(), &[], &roots, false);
        let _ = std::fs::remove_dir_all(&tmp);
        for name in ["Cache", "CachedData", "GPUCache", "Code Cache"] {
            let finding = at(&found, &tmp.join("Code").join(name)).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(finding.view.level, Level::VeryGood, "{name}");
            assert_eq!(finding.view.group, Group::Cache, "{name}");
            assert!(finding.view.eligible);
            assert_eq!(finding.view.size_bytes, Some(4));
        }
        assert!(at(&found, &tmp.join("Code").join("User")).is_none());
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn visual_studio_codes_caches_wait_while_code_runs_or_another_code_is_installed() {
        let (tmp, roots) = code_fixture("code-guards");
        let running = scan_code(&code_evidence(), &[], &roots, true);
        let other = Record { name: "Microsoft Visual Studio Code".into(), publisher: "Microsoft Corporation".into(), ..record("Code", "", &tmp) };
        let shared = scan_code(&code_evidence(), &[other], &roots, false);
        let not_the_user_entry = scan_code(&evidence("Microsoft Visual Studio Code", "Microsoft Corporation"), &[], &roots, false);
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(running.is_empty());
        assert!(shared.is_empty());
        assert!(not_the_user_entry.is_empty());
    }

    fn steam_fixture(topic: &str) -> (PathBuf, Evidence) {
        let tmp = temp(topic);
        let folder = tmp.join("steamapps").join("shadercache").join("730");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("cache.bin"), b"data").unwrap();
        let e = Evidence { steam_cache: Some(super::super::SteamCache { app_id: 730, folder }), ..evidence("Wand Game", "Acme") };
        (tmp, e)
    }

    #[test]
    fn a_steam_games_shader_cache_is_an_explicit_finding() {
        let (tmp, e) = steam_fixture("steam-cache");
        let found = run(&e, &[], &Roots::default());
        let _ = std::fs::remove_dir_all(&tmp);
        let folder = tmp.join("steamapps").join("shadercache").join("730");
        let finding = at(&found, &folder).expect("shader cache");
        assert_eq!(finding.view.level, Level::VeryGood);
        assert_eq!(finding.view.group, Group::Cache);
        assert!(finding.view.detail.contains("App ID 730"));
        assert_eq!(finding.view.size_bytes, Some(4));
    }

    #[test]
    fn a_shader_cache_stays_while_another_installed_record_has_the_app_id() {
        use crate::uninstall::inventory::Identity;
        let (tmp, e) = steam_fixture("steam-shared");
        let other = Record { identity: Identity::Steam { app_id: 730, library: tmp.clone() }, ..record("Wand Game", "Acme", &tmp) };
        let kept = run(&e, &[other], &Roots::default());
        let unrelated = Record { identity: Identity::Steam { app_id: 440, library: tmp.clone() }, ..record("Other Game", "Acme", &tmp.join(r"steamapps\common\Other Game")) };
        let removed = run(&e, &[unrelated], &Roots::default());
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(kept.is_empty());
        assert_eq!(removed.len(), 1);
    }
}
