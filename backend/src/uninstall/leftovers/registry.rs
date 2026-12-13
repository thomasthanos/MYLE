//! The Registry part of the leftover scan: keys and values an app's own
//! uninstaller left behind, each rated by `score`. Nothing is offered that the
//! deny list (`guard::check_key` / `guard::check_value`) refuses.
use super::files::{self, Rules};
use super::guard::{self, Places};
use super::reg_guard::{braced, named_file};
use super::score::{AppName, Level, NameMatch, Reason, Score, is_generic, name_match, normalize};
use super::{Evidence, Group};
use crate::uninstall::cleanup::{Candidate, StoredValue, Target};
use crate::uninstall::inventory::{self, Identity, Record, Scope, View};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use winreg::enums::{KEY_READ, RegType};
use winreg::{RegKey, RegValue};

/// The `Software` keys searched by name; tests build their own.
#[derive(Clone, Debug, Default)]
pub struct RegRoots {
    pub software: Vec<(Scope, View, String)>,
}

impl RegRoots {
    pub fn of_this_pc() -> Self {
        let store = r"Software\Classes\VirtualStore\MACHINE\SOFTWARE";
        RegRoots {
            software: vec![
                (Scope::User, View::Registry64, "Software".into()),
                (Scope::Machine, View::Registry64, "SOFTWARE".into()),
                (Scope::Machine, View::Registry32, "SOFTWARE".into()),
                (Scope::User, View::Registry64, store.into()),
                (Scope::Machine, View::Registry64, store.into()),
            ],
        }
    }
}

/// Where Windows keeps the lists that name programs one entry each; tests point
/// them at a fixture.
pub(super) struct Branches {
    /// Keys that stand for `Software`; the per-app lists sit below each.
    pub software: Vec<(Scope, View, String)>,
    /// Keys that stand for `SYSTEM\CurrentControlSet\Services\EventLog`.
    pub event_log: Vec<(Scope, View, String)>,
}

impl Branches {
    fn of_this_pc() -> Self {
        Branches {
            software: vec![
                (Scope::User, View::Registry64, "Software".into()),
                (Scope::Machine, View::Registry64, "SOFTWARE".into()),
                (Scope::Machine, View::Registry32, "SOFTWARE".into()),
            ],
            event_log: vec![(Scope::Machine, View::Registry64, r"SYSTEM\CurrentControlSet\Services\EventLog".into())],
        }
    }
}

/// The deny list's verdicts; tests judge fixture keys as the keys they stand for.
pub(super) trait Deny {
    fn key(&self, hive: Scope, key: &str) -> Result<(), String>;
    fn value(&self, hive: Scope, key: &str, name: &str) -> Result<(), String>;
}

/// `guard::check_key` and `guard::check_value` on the live Registry.
struct Live<'a>(&'a Places);

impl Deny for Live<'_> {
    fn key(&self, hive: Scope, key: &str) -> Result<(), String> {
        guard::check_key(hive, key, self.0)
    }
    fn value(&self, hive: Scope, key: &str, name: &str) -> Result<(), String> {
        guard::check_value(hive, key, name, self.0)
    }
}

/// What a scan is judged with.
pub(super) struct Context<'a> {
    pub places: &'a Places,
    pub deny: &'a dyn Deny,
    /// How the install folder is vetted (`Evidence::filtered`).
    pub rules: &'a Rules<'a>,
}

/// Keys this many levels below a `Software` root are looked at (0 = directly inside).
const MAX_DEPTH: u8 = 2;
/// How far below a finding its subkeys are read for ties to other apps.
const WALK_DEPTH: u8 = 8;
/// Entries all the walks of one scan may read together.
const SCAN_BUDGET: usize = 200_000;
/// Entries one finding's walk may read.
const WALK_BUDGET: usize = 5_000;
/// Branches below a `Software` root that are never one app's.
const SKIPPED: &[&str] =
    &["microsoft", "windows", "classes", "clients", "policies", "registeredapplications", "wow6432node"];
/// Values that say where an app is or what it runs; `""` is the default value.
const INSTALL_VALUES: &[&str] = &[
    "",
    "installdir",
    "install_dir",
    "install directory",
    "instdir",
    "applicationpath",
    "install folder",
    "targetdir",
    "path",
    "path64",
    "apppath",
    "exepath",
    "executable",
];
/// The roots every file type shares, whose shell extensions name their class.
const SHARED_ROOTS: &[&str] = &["*", "Directory", r"Directory\Background", "Folder", "Drive", "AllFilesystemObjects"];

fn open(hive: Scope, view: View, key: &str) -> Option<RegKey> {
    hive.key().open_subkey_with_flags(key, KEY_READ | view.flag()).ok()
}

fn child(key: &RegKey, view: View, name: &str) -> Option<RegKey> {
    key.open_subkey_with_flags(name, KEY_READ | view.flag()).ok()
}

/// A value's type and bytes as they are now; `None` when it cannot be read.
fn value_data(hive: Scope, view: View, key: &str, name: &str) -> Option<StoredValue> {
    open(hive, view, key)?.get_raw_value(name).ok().map(StoredValue::from)
}

/// Whether two handles are one key: a list Windows shares between the 64-bit
/// and 32-bit views opens as the same key in both (same counts, same last write).
fn same_key(a: &RegKey, b: &RegKey) -> bool {
    match (a.query_info(), b.query_info()) {
        (Ok(a), Ok(b)) => {
            a.sub_keys == b.sub_keys
                && a.values == b.values
                && a.last_write_time.dwLowDateTime == b.last_write_time.dwLowDateTime
                && a.last_write_time.dwHighDateTime == b.last_write_time.dwHighDateTime
        }
        _ => false,
    }
}

/// A per-app list, read once: in the 32-bit view only when it is not the
/// 64-bit view's own list.
fn open_list(hive: Scope, view: View, key: &str) -> Option<RegKey> {
    let list = open(hive, view, key)?;
    if view == View::Registry32 && open(hive, View::Registry64, key).is_some_and(|native| same_key(&native, &list)) {
        return None;
    }
    Some(list)
}

/// A value's text, when it is text. Read byte by byte: winreg's own conversion
/// takes the bytes for an aligned `u16` slice, which an empty value's are not,
/// and Rust then ends the whole program where it checks for that.
fn text(value: &RegValue) -> Option<String> {
    if !matches!(value.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) {
        return None;
    }
    let units: Vec<u16> = value.bytes.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect();
    Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned())
}

pub(in crate::uninstall) fn string_value(key: &RegKey, name: &str) -> Option<String> {
    key.get_raw_value(name).ok().as_ref().and_then(text)
}

/// The file or folder a value names once Windows expands it; never one whose
/// path keeps a variable or takes a `..` step.
pub(in crate::uninstall) fn file_named(text: &str) -> Option<PathBuf> {
    let file = if text.contains('%') { named_file(&guard::expand_windows(text)?)? } else { named_file(text)? };
    (!file.to_string_lossy().contains('%')).then_some(file)
}

/// What an app's own entry in Windows' installed list is called, here and in
/// a force uninstall (`cleanup_flow::entry_finding`).
pub(in crate::uninstall) const ENTRY_DETAIL: &str = "The app's entry in Windows' installed apps list";

/// `HKEY_…\key`, marked when it is read through the 32-bit view.
pub(in crate::uninstall) fn place(hive: Scope, view: View, key: &str) -> String {
    let hive = match hive {
        Scope::User => "HKEY_CURRENT_USER",
        Scope::Machine => "HKEY_LOCAL_MACHINE",
    };
    let bits = if view == View::Registry32 { " (32-bit)" } else { "" };
    format!(r"{hive}\{key}{bits}")
}

/// Letters rotated by 13, as Windows stores UserAssist names.
fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'a'..='z' => char::from((c as u8 - b'a' + 13) % 26 + b'a'),
            'A'..='Z' => char::from((c as u8 - b'A' + 13) % 26 + b'A'),
            _ => c,
        })
        .collect()
}

/// A leading `{known folder id}\` replaced by the folder's path on this PC.
fn with_known_folder(text: &str) -> String {
    if text.starts_with('{')
        && let Some(rest) = text.get(38..).filter(|rest| rest.starts_with('\\'))
        && let Some(folder) = crate::cleaner::health::sys::known_folder(&text[..38])
    {
        return format!("{}{rest}", folder.display());
    }
    text.to_string()
}

/// `needle` inside `text`, not followed by a letter or digit (`wand.exe`, not `wand.exe2`).
fn contains_whole(text: &str, needle: &str) -> bool {
    !needle.is_empty()
        && text
            .match_indices(needle)
            .any(|(at, _)| text[at + needle.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric()))
}

/// `name` is `exe` followed by nothing or a `.suffix` (`…\wand.exe.FriendlyAppName`).
fn starts_with_program(name: &str, exe: &Path) -> bool {
    let exe = exe.to_string_lossy();
    name.get(..exe.len()).is_some_and(|head| head.eq_ignore_ascii_case(&exe))
        && name[exe.len()..].chars().next().is_none_or(|c| c == '.')
}

/// A separate installer needs both the complete app name and an explicit version in its file name.
fn versioned_installer(path: &Path, app: &str) -> bool {
    if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
        return false;
    }
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else { return false };
    let separators = [' ', '.', '_', '-'];
    let installer = stem.to_ascii_lowercase();
    let app = app.to_ascii_lowercase();
    let parts: Vec<_> = installer.split(separators).filter(|part| !part.is_empty()).collect();
    let name: Vec<_> = app.split(separators).filter(|part| !part.is_empty()).collect();
    if name.iter().map(|part| part.len()).sum::<usize>() < 4 || !parts.starts_with(&name) {
        return false;
    }
    let Some((kind, version)) = parts[name.len()..].split_last() else { return false };
    let version = match version.split_last() {
        Some((&("x64" | "x86" | "arm64"), numbers)) => numbers,
        _ => version,
    };
    matches!(*kind, "setup" | "installer")
        && version.len() >= 2
        && version.iter().all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Which Registry an MSI key path names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MsiRoot {
    /// `HKCR`: the `Software\Classes` of the hive the product was registered in (U5);
    /// the key is the part below `Classes`.
    Classes,
    Hive(Scope),
}

/// R31: a key path Windows Installer reports (`NN:\…`, a trailing `\` for a key,
/// otherwise the last part is a value) as root, view, key and value. `00`/`20`
/// are `HKCR`; `03`/`23` (other accounts) are never touched. `0x` roots are
/// 32-bit components, `2x` 64-bit ones (R35); outside `Software\Classes` the
/// current user's keys are the same in both views.
fn msi_key(text: &str) -> Option<(MsiRoot, View, String, Option<String>)> {
    let (root, rest) = text.split_once(":\\")?;
    let (root, mut view) = match root {
        "00" => (MsiRoot::Classes, View::Registry32),
        "01" => (MsiRoot::Hive(Scope::User), View::Registry32),
        "02" => (MsiRoot::Hive(Scope::Machine), View::Registry32),
        "20" => (MsiRoot::Classes, View::Registry64),
        "21" => (MsiRoot::Hive(Scope::User), View::Registry64),
        "22" => (MsiRoot::Hive(Scope::Machine), View::Registry64),
        _ => return None,
    };
    if rest.contains('\0') {
        return None;
    }
    let (key, name) = match rest.strip_suffix('\\') {
        Some(key) => (key.to_string(), None),
        None => {
            let (key, name) = rest.rsplit_once('\\')?;
            (key.to_string(), Some(name.to_string()))
        }
    };
    if key.split('\\').any(str::is_empty) || name.as_deref().is_some_and(str::is_empty) {
        return None;
    }
    let classes = key.get(..16).is_some_and(|head| head.eq_ignore_ascii_case(r"Software\Classes"))
        && key[16..].chars().next().is_none_or(|c| c == '\\');
    if root == MsiRoot::Hive(Scope::User) && !classes {
        view = View::Registry64;
    }
    Some((root, view, key, name))
}

/// One entry a per-app list holds for the app.
pub(crate) struct Hit {
    pub view: View,
    /// The entry itself (an `App Paths` key) or the list holding the value.
    pub key: String,
    /// The value, when the entry is one.
    pub name: Option<String>,
    /// What to show for it.
    pub shown: String,
}

/// `App Paths\<exe>` entries whose program `owns` claims.
pub(crate) fn app_path_hits(hive: Scope, view: View, list: &str, owns: &dyn Fn(&Path) -> bool) -> Vec<Hit> {
    let Some(paths) = open_list(hive, view, list) else { return Vec::new() };
    super::readable_keys(&paths)
        .filter(|name| {
            child(&paths, view, name)
                .and_then(|entry| string_value(&entry, ""))
                .and_then(|program| file_named(&program))
                .is_some_and(|program| owns(&program))
        })
        .map(|name| Hit { view, key: format!(r"{list}\{name}"), name: None, shown: name })
        .collect()
}

/// Values of a startup list (`Run`, `RunOnce`) whose program `owns` claims.
pub(crate) fn startup_hits(hive: Scope, view: View, list: &str, owns: &dyn Fn(&Path) -> bool) -> Vec<Hit> {
    let Some(values) = open_list(hive, view, list) else { return Vec::new() };
    super::readable_values(&values)
        .filter(|(name, value)| {
            !name.is_empty() && text(value).and_then(|command| file_named(&command)).is_some_and(|program| owns(&program))
        })
        .map(|(name, _)| Hit { view, key: list.to_string(), shown: name.clone(), name: Some(name) })
        .collect()
}

/// Values named by a path (AppCompatFlags, `Installer\Folders`, `SharedDLLs`)
/// whose path `owns` claims.
pub(crate) fn path_name_hits(hive: Scope, view: View, list: &str, owns: &dyn Fn(&Path) -> bool) -> Vec<Hit> {
    let Some(values) = open_list(hive, view, list) else { return Vec::new() };
    super::readable_values(&values)
        .map(|(name, _)| name)
        .filter(|name| inventory::local_path(Path::new(name)).is_some_and(|path| owns(&path)))
        .map(|name| Hit { view, key: list.to_string(), shown: name.clone(), name: Some(name) })
        .collect()
}

/// What a walk below a finding saw.
#[derive(Default)]
struct Walk {
    /// A value names a file in another installed app's folder, or a subkey is named like another app.
    used_by_other: bool,
    /// Something was not read: an unreadable key, or a limit was hit.
    incomplete: bool,
}

/// A key met under a `Software` root, and how its name relates to the app.
struct Seen<'a> {
    hive: Scope,
    view: View,
    path: String,
    name: &'a str,
    depth: u8,
    under_publisher: bool,
    matched: Option<NameMatch>,
    publisher_named: bool,
    /// One of its install-location values names the install folder or a captured program.
    explicit: bool,
}

type Id = (Scope, View, String, Option<String>);

/// Where a finding is: the hive, the view and the key.
#[derive(Clone, Copy)]
struct At<'a> {
    hive: Scope,
    view: View,
    key: &'a str,
}

impl At<'_> {
    fn place(&self) -> String {
        place(self.hive, self.view, self.key)
    }
}

struct Scanner<'a> {
    e: &'a Evidence,
    name: AppName,
    deny: &'a dyn Deny,
    /// Other installed apps' folders, as written and as resolved.
    claims: Vec<crate::uninstall::cleanup::Claim>,
    /// What the publisher's own key can be called, without spaces.
    publisher_folders: Vec<String>,
    /// Normalized names of the other installed apps, with and without their publisher.
    other_names: Vec<String>,
    /// File names of the app's programs that no other installed app has.
    exe_names: HashSet<String>,
    /// The app's publisher made another app that is installed.
    publisher_has_others: bool,
    /// The same without spaces, to recognize a key that is another app's.
    other_apps: std::collections::HashSet<String>,
    /// The app's COM classes accepted so far (offered, so past the deny list), braced and lowercase.
    classes: Vec<String>,
    /// Each hive's `Software\Classes`, where an MSI `HKCR` key path is looked for.
    classes_roots: Vec<(Scope, String)>,
    /// Opens a subkey during a walk; tests make some fail.
    open_child: fn(&RegKey, View, &str) -> Option<RegKey>,
    /// Reads a value's data for its finding (`value_data`); bookkeeping tests stand one in.
    read_value: fn(Scope, View, &str, &str) -> Option<StoredValue>,
    budget: usize,
    /// One finding per key or value: its points and the finding itself.
    found: Vec<(Id, i32, Candidate)>,
    observe: &'a dyn Fn(&Candidate),
}

impl Scanner<'_> {
    fn in_root(&self, path: &Path) -> bool {
        self.e.root.as_ref().is_some_and(|root| inventory::within(path, root))
    }

    /// Inside the install folder, or one of the captured programs.
    fn owns(&self, path: &Path) -> bool {
        self.in_root(path) || self.e.executables.iter().any(|exe| inventory::same_path(exe, path))
    }

    fn names_own(&self, text: &str) -> bool {
        file_named(text).is_some_and(|path| self.owns(&path))
    }

    fn in_other_app(&self, path: &Path) -> bool {
        crate::uninstall::cleanup::Claim::any_holds(&self.claims, path)
    }

    fn publisher_named(&self, name: &str) -> bool {
        self.publisher_folders.contains(&normalize(name, "").replace(' ', ""))
    }

    fn similar_app(&self, name: &str) -> bool {
        [normalize(name, ""), normalize(name, &self.e.publisher)]
            .iter()
            .any(|form| !form.is_empty() && self.other_names.iter().any(|other| other.contains(form.as_str())))
    }

    /// Named exactly like another installed app.
    fn names_other_app(&self, name: &str) -> bool {
        let name = normalize(name, "").replace(' ', "");
        name.chars().count() >= 4 && self.other_apps.contains(&name)
    }

    /// Rates and records one key or value, and says whether it was. Anything the
    /// deny list refuses or that scores Bad is dropped; the same one twice keeps the
    /// more cautious level (ties: the higher score). `needs_admin` is set for HKLM.
    /// A value keeps the data read here, so removal can tell it changed (R37);
    /// one that cannot be read is not offered.
    fn add(&mut self, at: At, name: Option<&str>, shown: String, reasons: Vec<Reason>, detail: &str) -> bool {
        let At { hive, view, key } = at;
        let score = Score { reasons };
        if score.level() == Level::Bad {
            return false;
        }
        let allowed = match name {
            Some(name) => self.deny.value(hive, key, name),
            None => self.deny.key(hive, key),
        };
        if allowed.is_err() {
            return false;
        }
        let target = match name {
            Some(name) => {
                let Some(data) = (self.read_value)(hive, view, key, name) else { return false };
                Target::Value { hive, view, key: key.into(), name: name.into(), data }
            }
            None => Target::Key { hive, view, key: key.into() },
        };
        let candidate =
            Candidate::scored(shown, detail.into(), Group::Registry, &score, Some(target), None, hive == Scope::Machine);
        let id = (hive, view, key.to_lowercase(), name.map(str::to_lowercase));
        let points = score.points();
        match self.found.iter_mut().find(|(known, ..)| *known == id) {
            Some(known) => {
                let (old_level, old_points) = (known.2.view.level, known.1);
                if candidate.view.level < old_level || (candidate.view.level == old_level && points > old_points) {
                    *known = (id, points, candidate);
                }
            }
            None => {
                (self.observe)(&candidate);
                self.found.push((id, points, candidate));
            }
        }
        true
    }

    fn add_key(&mut self, at: At, reasons: Vec<Reason>, detail: &str) -> bool {
        self.add(at, None, at.place(), reasons, detail)
    }

    fn add_value(&mut self, at: At, name: &str, shown: &str, reasons: Vec<Reason>, detail: &str) -> bool {
        let label = format!("{} · {shown}", at.place());
        self.add(at, Some(name), label, reasons, detail)
    }

    /// Reads a finding's values and subkeys for ties to other installed apps.
    fn walk(&mut self, view: View, key: &RegKey) -> Walk {
        let mut walk = Walk::default();
        let allowance = WALK_BUDGET.min(self.budget);
        let mut left = allowance;
        for name in super::readable_keys(key) {
            walk.used_by_other |= self.names_other_app(&name);
        }
        self.walk_into(view, key, 0, &mut left, &mut walk);
        self.budget -= allowance - left;
        walk
    }

    fn walk_into(&self, view: View, key: &RegKey, depth: u8, left: &mut usize, walk: &mut Walk) {
        let Ok(values) = super::safe_values(key) else {
            walk.incomplete = true;
            return;
        };
        for value in values {
            if *left == 0 {
                walk.incomplete = true;
                return;
            }
            *left -= 1;
            match value {
                Ok((_, value)) => {
                    walk.used_by_other |=
                        text(&value).and_then(|text| file_named(&text)).is_some_and(|path| self.in_other_app(&path));
                }
                Err(_) => walk.incomplete = true,
            }
        }
        for name in key.enum_keys() {
            if *left == 0 || depth >= WALK_DEPTH {
                walk.incomplete = true;
                return;
            }
            *left -= 1;
            match name.ok().and_then(|name| (self.open_child)(key, view, &name)) {
                Some(sub) => self.walk_into(view, &sub, depth + 1, left, walk),
                None => walk.incomplete = true,
            }
        }
    }

    /// Whether one of the key's install-location values names the install folder or a captured program.
    fn records_app(&self, key: &RegKey) -> bool {
        super::readable_values(key).any(|(name, value)| {
            INSTALL_VALUES.contains(&name.to_lowercase().as_str()) && text(&value).is_some_and(|text| self.names_own(&text))
        })
    }

    fn software(&mut self, hive: Scope, view: View, root: &str) {
        let Some(key) = open(hive, view, root) else { return };
        self.visit(hive, view, root, &key, 0, false);
    }

    fn visit(&mut self, hive: Scope, view: View, path: &str, key: &RegKey, depth: u8, under_publisher: bool) {
        let names: Vec<String> = super::readable_keys(key).collect();
        for name in &names {
            // A key named like another installed app is that app's, with everything in it,
            // whatever its values point to (a mod manager's record of a game, say).
            if SKIPPED.contains(&name.to_lowercase().as_str()) || self.names_other_app(name) {
                continue;
            }
            let Some(sub) = child(key, view, name) else { continue };
            let seen = Seen {
                hive,
                view,
                path: format!(r"{path}\{name}"),
                name,
                depth,
                under_publisher,
                matched: self.name.find(name).and_then(|found| found.here(under_publisher)),
                publisher_named: self.publisher_named(name),
                explicit: self.records_app(&sub),
            };
            if seen.matched.is_some() || seen.publisher_named || seen.explicit {
                self.rate_key(&seen, &sub);
            }
            if seen.matched.is_none() && !seen.explicit && depth < MAX_DEPTH {
                self.visit(hive, view, &seen.path, &sub, depth + 1, seen.publisher_named);
            }
        }
    }

    fn rate_key(&mut self, seen: &Seen, key: &RegKey) {
        let subkeys: Vec<String> = super::readable_keys(key).collect();
        let values = key.query_info().map_or(1, |info| info.values);
        let names_match = values == 0 && subkeys.iter().all(|sub| self.name.find(sub).is_some());
        // A publisher's key goes only when the app's keys are all it holds.
        let named = seen.matched.is_some() || seen.explicit;
        if !named && !(seen.publisher_named && !subkeys.is_empty() && names_match) {
            return;
        }
        let walk = self.walk(seen.view, key);
        let all_matched = names_match && !walk.incomplete;
        if !named && !all_matched {
            return;
        }
        let mut reasons = Vec::new();
        if seen.explicit {
            reasons.push(Reason::Explicit);
        }
        reasons.extend(match seen.matched {
            Some(NameMatch::Exact | NameMatch::UnderPublisher) => Some(Reason::Exact),
            Some(NameMatch::Close) => Some(Reason::Close),
            Some(NameMatch::Short) => Some(Reason::ShortName),
            Some(NameMatch::Dodgy) => Some(Reason::Dodgy),
            None => None,
        });
        // An app called like its maker (Dropbox, Spotify) is meant, unless the maker has others here.
        if seen.publisher_named && !(self.name.is_whole(seen.name) && !self.publisher_has_others) {
            reasons.push(Reason::NameIsPublisher);
        }
        // Found by its name: how deep it sits and what holds it count too.
        if !seen.explicit {
            reasons.push(Reason::Depth(seen.depth));
            if seen.under_publisher {
                reasons.push(Reason::PublisherParent);
            }
            if all_matched {
                reasons.push(Reason::EmptyOrAllMatched);
            }
        }
        if walk.incomplete {
            reasons.push(Reason::Incomplete);
        }
        if walk.used_by_other {
            reasons.push(Reason::StillUsed);
        }
        if is_generic(seen.name) {
            reasons.push(Reason::Generic);
        }
        if self.similar_app(seen.name) {
            reasons.push(Reason::SimilarApp);
        }
        // U4, V3: a top-level key that records the app but is not named after it, and
        // holds keys that neither name the app (a partial match does not) nor record it,
        // is a vendor's key: never automatic. The app's own key keeps its settings.
        let close = |found: Option<NameMatch>| found.is_some_and(NameMatch::is_sure);
        let foreign = |sub: &String| {
            !close(self.name.find(sub).and_then(|found| found.here(seen.publisher_named)))
                && !child(key, seen.view, sub).is_some_and(|sub| self.records_app(&sub))
        };
        let named_after_app = close(name_match(&self.e.name, "", seen.name));
        if seen.depth == 0 && seen.explicit && !named_after_app && subkeys.iter().any(foreign) {
            reasons.push(Reason::VendorKey);
        }
        let detail = if seen.explicit {
            "A Registry key that records where the app was installed"
        } else {
            "A Registry key named after the app"
        };
        self.add_key(At { hive: seen.hive, view: seen.view, key: &seen.path }, reasons, detail);
    }

    fn uninstall_entry(&mut self) {
        let Some(Identity::Desktop { scope, view, key }) = self.e.entry.clone() else { return };
        if open(scope, view, &key).is_some() {
            let at = At { hive: scope, view, key: &key };
            self.add_key(at, vec![Reason::Explicit], ENTRY_DETAIL);
        }
    }

    /// R34: an MSI component's key or value that outlived the uninstall is the app's,
    /// but most likely another product still uses the component: never automatic.
    /// U5: an `HKCR` key path is looked for in the `Software\Classes` of the hive the
    /// product was registered in, or of both hives when that is not known.
    fn msi_keys(&mut self) {
        for text in self.e.msi_keys.clone() {
            let Some((root, view, key, name)) = msi_key(&text) else { continue };
            let places: Vec<(Scope, String)> = match root {
                MsiRoot::Hive(hive) => vec![(hive, key)],
                MsiRoot::Classes => self
                    .classes_roots
                    .iter()
                    .filter(|(hive, _)| self.e.msi_scope.is_none_or(|scope| scope == *hive))
                    .map(|(hive, classes)| (*hive, format!(r"{classes}\{key}")))
                    .collect(),
            };
            for (hive, key) in places {
                self.msi_entry(At { hive, view, key: &key }, name.as_deref());
            }
        }
    }

    fn msi_entry(&mut self, at: At, name: Option<&str>) {
        let Some(opened) = open(at.hive, at.view, at.key) else { return };
        let mut reasons = vec![Reason::Explicit, Reason::SharedMsiKey];
        match name {
            None => {
                let walk = self.walk(at.view, &opened);
                if walk.incomplete {
                    reasons.push(Reason::Incomplete);
                }
                if walk.used_by_other {
                    reasons.push(Reason::StillUsed);
                }
                self.add_key(at, reasons, "A Registry key the app's installer created");
            }
            Some(name) => {
                if opened.get_raw_value(name).is_err() {
                    return;
                }
                let named = string_value(&opened, name).and_then(|text| file_named(&text));
                if named.is_some_and(|path| self.in_other_app(&path)) {
                    reasons.push(Reason::StillUsed);
                }
                self.add_value(at, name, name, reasons, "A Registry value the app's installer created");
            }
        }
    }

    fn add_hits(&mut self, hive: Scope, hits: Vec<Hit>, detail: &str) {
        for hit in hits {
            let at = At { hive, view: hit.view, key: &hit.key };
            match &hit.name {
                Some(name) => self.add_value(at, name, &hit.shown, vec![Reason::Explicit], detail),
                None => self.add_key(at, vec![Reason::Explicit], detail),
            };
        }
    }

    /// The per-app lists below one key that stands for `Software`.
    fn lists(&mut self, hive: Scope, view: View, software: &str) {
        let at = |rest: &str| format!(r"{software}\{rest}");
        let installers = self.mui_cache(hive, view, &at(r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache"));
        let owns = |path: &Path| self.owns(path);
        let in_root = |path: &Path| self.in_root(path);
        let gone = |path: &Path| self.in_root(path) && inventory::missing_on_local_drive(path);
        let current = r"Microsoft\Windows\CurrentVersion";
        let compat = r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags";
        let app_paths = app_path_hits(hive, view, &at(&format!(r"{current}\App Paths")), &owns);
        let mut startup = startup_hits(hive, view, &at(&format!(r"{current}\Run")), &owns);
        startup.extend(startup_hits(hive, view, &at(&format!(r"{current}\RunOnce")), &owns));
        let mut compatibility = Vec::new();
        for list in [r"Layers", r"Compatibility Assistant\Store", r"Compatibility Assistant\Persisted"] {
            compatibility.extend(path_name_hits(hive, view, &at(&format!(r"{compat}\{list}")), &|path| {
                owns(path) || (list == r"Compatibility Assistant\Store"
                    && installers.iter().any(|installer| inventory::same_path(path, installer)))
            }));
        }
        let folders = path_name_hits(hive, view, &at(&format!(r"{current}\Installer\Folders")), &in_root);
        let shared = path_name_hits(hive, view, &at(&format!(r"{current}\SharedDLLs")), &gone);
        self.add_hits(hive, app_paths, "The app's entry in Windows' program paths");
        let started: Vec<String> = startup.iter().filter_map(|hit| hit.name.clone()).collect();
        self.add_hits(hive, startup, "A startup entry of the removed app");
        self.startup_approvals(hive, view, &at(current), &started);
        self.add_hits(hive, compatibility, "Compatibility settings Windows kept for the removed app");
        self.add_hits(hive, folders, "A folder Windows Installer recorded for the app");
        self.add_hits(hive, shared, "A shared-file count for a file the app removed");
        self.user_assist(hive, view, &at(&format!(r"{current}\Explorer\UserAssist")));
        self.tracing(hive, view, &at(r"Microsoft\Tracing"));
    }

    /// The log settings Windows' networking keeps for each program that used it.
    fn tracing(&mut self, hive: Scope, view: View, list: &str) {
        if self.exe_names.is_empty() {
            return;
        }
        let Some(keys) = open_list(hive, view, list) else { return };
        for name in super::readable_keys(&keys) {
            let lower = name.to_lowercase();
            if super::reg_guard::tracing_program(&lower).is_some_and(|program| self.exe_names.contains(&format!("{program}.exe"))) {
                let key = format!(r"{list}\{name}");
                self.add_key(At { hive, view, key: &key }, vec![Reason::TraceExecutableName], "Windows' network log settings for the app's program");
            }
        }
    }

    /// Whether Windows may start each entry of `Run` and of the Startup folder. The
    /// uninstaller removes the entry and forgets this: what is left has the name
    /// of an entry that is the app's, or of the app itself.
    fn startup_approvals(&mut self, hive: Scope, view: View, current: &str, started: &[String]) {
        for kind in ["Run", "Run32", "StartupFolder"] {
            let key = format!(r"{current}\Explorer\StartupApproved\{kind}");
            let Some(values) = open_list(hive, view, &key) else { continue };
            let names: Vec<String> = super::readable_values(&values).map(|(name, _)| name).collect();
            for name in names {
                let entry = name.strip_suffix(".lnk").unwrap_or(&name);
                let reasons = if started.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
                    vec![Reason::Explicit]
                } else if self.name.is_whole(entry) && !self.names_other_app(entry) && !still_started(hive, current, &name) {
                    vec![Reason::Exact, Reason::Depth(0)]
                } else {
                    continue;
                };
                self.add_value(At { hive, view, key: &key }, &name, &name, reasons, "Windows' startup setting for the removed app");
            }
        }
    }

    fn mui_names_app(&self, name: &str) -> bool {
        self.e.executables.iter().any(|exe| starts_with_program(name, exe))
            || inventory::local_path(Path::new(name)).is_some_and(|path| self.in_root(&path))
    }

    fn mui_cache(&mut self, hive: Scope, view: View, list: &str) -> Vec<PathBuf> {
        let Some(values) = open_list(hive, view, list) else { return Vec::new() };
        let entries: Vec<_> = super::readable_values(&values).collect();
        let mut installers = Vec::new();
        if hive == Scope::User && !self.names_other_app(&self.e.name) {
            for (name, value) in &entries {
                let Some((path, property)) = name.rsplit_once('.') else { continue };
                let path = Path::new(path);
                if property.eq_ignore_ascii_case("FriendlyAppName")
                    && text(value).is_some_and(|title| title.trim().eq_ignore_ascii_case(&self.e.name))
                    && versioned_installer(path, &self.e.name)
                    && !self.in_other_app(path)
                    && inventory::missing_on_local_drive(path)
                {
                    installers.push(path.to_owned());
                }
            }
        }
        for (name, _) in entries {
            if !self.mui_names_app(&name) && !installers.iter().any(|exe| starts_with_program(&name, exe)) {
                continue;
            }
            let at = At { hive, view, key: list };
            self.add_value(at, &name, &name, vec![Reason::Explicit], "A program name Windows remembered for the removed app");
        }
        installers
    }

    fn mentions_app(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.e.executables.iter().any(|exe| contains_whole(&text, &exe.to_string_lossy().to_lowercase()))
            || self.e.root.as_ref().is_some_and(|root| {
                text.contains(&format!(r"{}\", root.to_string_lossy().trim_end_matches('\\').to_lowercase()))
            })
    }

    fn user_assist(&mut self, hive: Scope, view: View, list: &str) {
        let Some(lists) = open_list(hive, view, list) else { return };
        let ids: Vec<String> = super::readable_keys(&lists).filter(|id| braced(id)).collect();
        for id in ids {
            let count = format!(r"{list}\{id}\Count");
            let Some(values) = open(hive, view, &count) else { continue };
            let hits: Vec<(String, String)> = super::readable_values(&values)
                .filter_map(|(name, _)| {
                    let decoded = with_known_folder(&rot13(&name));
                    self.mentions_app(&decoded).then_some((name, decoded))
                })
                .collect();
            for (name, decoded) in hits {
                let at = At { hive, view, key: &count };
                self.add_value(at, &name, &decoded, vec![Reason::Explicit], "Windows' record of starting the removed app");
            }
        }
    }

    fn event_log(&mut self, hive: Scope, view: View, list: &str) {
        let Some(logs) = open(hive, view, list) else { return };
        for log in super::readable_keys(&logs) {
            let Some(sources) = child(&logs, view, &log) else { continue };
            for source in super::readable_keys(&sources) {
                let Some(files) = child(&sources, view, &source).and_then(|key| string_value(&key, "EventMessageFile")) else {
                    continue;
                };
                // Every message file it names is in the install folder, and it names one.
                let named: Vec<Option<PathBuf>> =
                    files.split(';').map(str::trim).filter(|file| !file.is_empty()).map(file_named).collect();
                if !named.is_empty() && named.iter().all(|file| file.as_deref().is_some_and(|file| self.in_root(file))) {
                    let key = format!(r"{list}\{log}\{source}");
                    let at = At { hive, view, key: &key };
                    self.add_key(at, vec![Reason::Explicit], "An event log source of the removed app");
                }
            }
        }
    }

    /// Classes whose every server is the app's, and their type libraries. R36: their
    /// `AppID` settings are never offered (the deny list keeps every `AppID` key).
    fn com_classes(&mut self, hive: Scope, view: View, classes: &str) {
        for kind in ["CLSID", r"WOW6432Node\CLSID"] {
            let list_path = format!(r"{classes}\{kind}");
            let Some(list) = open(hive, view, &list_path) else { continue };
            let ids: Vec<String> = super::readable_keys(&list).filter(|id| braced(id)).collect();
            for id in ids {
                let Some(class) = child(&list, view, &id) else { continue };
                let servers: Vec<String> = ["InprocServer32", "LocalServer32"]
                    .iter()
                    .filter_map(|server| child(&class, view, server))
                    .filter_map(|server| string_value(&server, ""))
                    .collect();
                if servers.is_empty() || !servers.iter().all(|server| self.names_own(server)) {
                    continue;
                }
                let key = format!(r"{list_path}\{id}");
                // U3: only a class the deny list lets go counts for its shell extensions and approvals.
                let accepted = self.add_key(At { hive, view, key: &key }, vec![Reason::Explicit], "A COM class of the removed app");
                if accepted && !self.classes.contains(&id.to_lowercase()) {
                    self.classes.push(id.to_lowercase());
                }
                let library = child(&class, view, "TypeLib").and_then(|key| string_value(&key, ""));
                if let Some(library) = library.map(|l| l.trim().to_string()).filter(|l| braced(l)) {
                    self.type_library(hive, view, classes, &library);
                }
            }
        }
    }

    /// A type library whose every file (`<version>\<lcid>\<platform>`) is the app's.
    fn type_library(&mut self, hive: Scope, view: View, classes: &str, id: &str) {
        for kind in ["TypeLib", r"WOW6432Node\TypeLib"] {
            let key = format!(r"{classes}\{kind}\{id}");
            let Some(library) = open(hive, view, &key) else { continue };
            let Some(files) = library_files(&library, view) else { continue };
            if !files.is_empty() && files.iter().all(|file| self.names_own(file)) {
                self.add_key(At { hive, view, key: &key }, vec![Reason::Explicit], "A type library of the removed app");
            }
        }
    }

    /// Shell extensions of the shared file-type roots that name only the app's classes.
    fn handlers(&mut self, hive: Scope, view: View, classes: &str) {
        if self.classes.is_empty() {
            return;
        }
        let mut roots: Vec<String> = SHARED_ROOTS.iter().map(|root| root.to_string()).collect();
        if let Some(types) = open(hive, view, &format!(r"{classes}\SystemFileAssociations")) {
            roots.extend(super::readable_keys(&types).map(|name| format!(r"SystemFileAssociations\{name}")));
        }
        for root in roots {
            let shellex = format!(r"{classes}\{root}\shellex");
            let Some(extensions) = open(hive, view, &shellex) else { continue };
            for kind in super::readable_keys(&extensions).filter(|kind| kind.to_lowercase().ends_with("handlers")) {
                let Some(handlers) = child(&extensions, view, &kind) else { continue };
                for name in super::readable_keys(&handlers) {
                    let value = child(&handlers, view, &name).and_then(|handler| string_value(&handler, ""));
                    let named: Vec<String> = [Some(name.clone()), value]
                        .into_iter()
                        .flatten()
                        .map(|class| class.trim().to_lowercase())
                        .filter(|class| braced(class))
                        .collect();
                    if !named.is_empty() && named.iter().all(|class| self.classes.contains(class)) {
                        let key = format!(r"{shellex}\{kind}\{name}");
                        self.add_key(At { hive, view, key: &key }, vec![Reason::Explicit], "A shell extension of the removed app");
                    }
                }
            }
        }
    }

    fn approved(&mut self, hive: Scope, view: View, list: &str) {
        if self.classes.is_empty() {
            return;
        }
        let Some(values) = open_list(hive, view, list) else { return };
        let hits: Vec<String> = super::readable_values(&values)
            .map(|(name, _)| name)
            .filter(|name| braced(name.trim()) && self.classes.contains(&name.trim().to_lowercase()))
            .collect();
        for name in hits {
            let at = At { hive, view, key: list };
            self.add_value(at, &name, &name, vec![Reason::Explicit], "Windows' approval of the app's shell extension");
        }
    }

    /// ProgIDs whose every verb is the app's (U2), with at least one verb, and the
    /// programs Windows offers under "Open with" (`Applications\<exe>`) likewise.
    fn progids(&mut self, hive: Scope, view: View, classes: &str) {
        self.handlers_in(hive, view, classes, "A file type or link handler of the removed app");
        self.handlers_in(hive, view, &format!(r"{classes}\Applications"), "The removed app under Open with");
    }

    fn handlers_in(&mut self, hive: Scope, view: View, classes: &str, detail: &str) {
        let Some(list) = open(hive, view, classes) else { return };
        let names: Vec<String> = super::readable_keys(&list).filter(|name| !name.starts_with('.') && name != "*").collect();
        for name in names {
            let Some(shell) = child(&list, view, &format!(r"{name}\shell")) else { continue };
            let verbs: Vec<String> = super::readable_keys(&shell).collect();
            let own = !verbs.is_empty()
                && verbs.iter().all(|verb| child(&shell, view, verb).is_some_and(|verb| self.verb_is_own(&verb, view)));
            if own {
                let key = format!(r"{classes}\{name}");
                let at = At { hive, view, key: &key };
                self.add_key(at, vec![Reason::Explicit], detail);
            }
        }
    }

    /// The keys offered so far directly below `parent`, by name.
    fn found_below(&self, hive: Scope, parent: &str) -> Vec<String> {
        let parent = format!(r"{}\", parent.to_lowercase());
        self.found
            .iter()
            .filter(|((known, _, _, value), ..)| *known == hive && value.is_none())
            .filter_map(|((_, _, key, _), ..)| key.strip_prefix(&parent))
            .filter(|name| !name.contains('\\'))
            .map(str::to_owned)
            .collect()
    }

    /// File types that still offer one of the app's handlers (`.mp3\OpenWithProgids`).
    fn open_with(&mut self, hive: Scope, view: View, classes: &str) {
        let handlers = self.found_below(hive, classes);
        if handlers.is_empty() {
            return;
        }
        let Some(list) = open(hive, view, classes) else { return };
        for extension in super::readable_keys(&list).filter(|name| name.starts_with('.')) {
            let key = format!(r"{classes}\{extension}\OpenWithProgids");
            let Some(values) = open(hive, view, &key) else { continue };
            let names: Vec<String> = super::readable_values(&values)
                .map(|(name, _)| name)
                .filter(|name| handlers.contains(&name.to_lowercase()))
                .collect();
            for name in names {
                let shown = format!("{extension} · {name}");
                self.add_value(At { hive, view, key: &key }, &name, &shown, vec![Reason::Explicit], "A file type that still offers the removed app");
            }
        }
    }

    /// Windows' list of apps that can be defaults names, for each, the key with
    /// what it can do: the app's when that key is offered here, or is gone and the
    /// entry has the app's name.
    fn registered_applications(&mut self, hive: Scope, view: View, software: &str) {
        let key = format!(r"{software}\RegisteredApplications");
        let Some(values) = open_list(hive, view, &key) else { return };
        let entries: Vec<(String, String)> =
            super::readable_values(&values).filter_map(|(name, value)| Some((name, text(&value)?.to_lowercase()))).collect();
        for (name, capabilities) in entries {
            let offered = self.found.iter().any(|((known, _, found, value), ..)| {
                *known == hive && value.is_none() && capabilities.starts_with(&format!(r"{found}\"))
            });
            let orphaned = || self.name.is_whole(&name) && !self.names_other_app(&name) && is_gone(hive, &capabilities);
            if offered || orphaned() {
                self.add_value(At { hive, view, key: &key }, &name, &name, vec![Reason::Explicit], "The removed app among the default apps");
            }
        }
    }

    /// U2: a verb is the app's when everything there that runs it (the command line,
    /// `DelegateExecute`, `ExplorerCommandHandler`) is the app's — a program it owns
    /// or one of its accepted classes — and something does. A verb with no command,
    /// a blank one, or a class that is not the app's is not.
    fn verb_is_own(&self, verb: &RegKey, view: View) -> bool {
        let command = child(verb, view, "command");
        let line = command.as_ref().and_then(|key| string_value(key, "")).filter(|line| !line.trim().is_empty());
        let runners = [
            line.as_deref().map(|line| self.names_own(line)),
            command.as_ref().and_then(|key| self.runs_own_class(key, "DelegateExecute")),
            self.runs_own_class(verb, "ExplorerCommandHandler"),
        ];
        runners.iter().any(Option::is_some) && runners.iter().flatten().all(|own| *own)
    }

    /// A value naming a class: `None` when it is not there, otherwise whether it
    /// names one of the app's accepted classes.
    fn runs_own_class(&self, key: &RegKey, name: &str) -> Option<bool> {
        let value = key.get_raw_value(name).ok()?;
        Some(text(&value).is_some_and(|class| self.classes.contains(&class.trim().to_lowercase())))
    }

    /// A finding that holds other findings is no surer than the least sure of them.
    fn reconcile(&mut self) {
        let items: Vec<(Id, Level)> = self.found.iter().map(|(id, _, c)| (id.clone(), c.view.level)).collect();
        for (id, _, candidate) in &mut self.found {
            if id.3.is_some() {
                continue;
            }
            let inside = format!(r"{}\", id.2);
            let lowest = items
                .iter()
                .filter(|(other, _)| {
                    other.0 == id.0 && other.1 == id.1 && *other != *id && (other.2 == id.2 || other.2.starts_with(&inside))
                })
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

/// Whether a key is in neither Registry view. One that cannot be opened is there.
fn is_gone(hive: Scope, path: &str) -> bool {
    [View::Registry64, View::Registry32].into_iter().all(|view| {
        hive.key().open_subkey_with_flags(path, KEY_READ | view.flag()).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    })
}

/// Whether an entry of this name still starts something: a value of `Run` in either
/// view, or a file in a Startup folder.
fn still_started(hive: Scope, current: &str, name: &str) -> bool {
    let listed = [View::Registry64, View::Registry32]
        .into_iter()
        .any(|view| open(hive, view, &format!(r"{current}\Run")).is_some_and(|run| run.get_raw_value(name).is_ok()));
    listed
        || ["APPDATA", "ProgramData"]
            .iter()
            .filter_map(std::env::var_os)
            .any(|data| Path::new(&data).join(r"Microsoft\Windows\Start Menu\Programs\Startup").join(name).exists())
}

/// Every file a type library names, or `None` when part of it cannot be read.
fn library_files(library: &RegKey, view: View) -> Option<Vec<String>> {
    let mut files = Vec::new();
    for version in library.enum_keys() {
        let version = child(library, view, &version.ok()?)?;
        for lcid in version.enum_keys() {
            let lcid = child(&version, view, &lcid.ok()?)?;
            for platform in lcid.enum_keys() {
                let platform = child(&lcid, view, &platform.ok()?)?;
                files.extend(string_value(&platform, ""));
            }
        }
    }
    Some(files)
}

/// Every Registry key and value that belongs to the app, rated. Works from the
/// filtered evidence (`Evidence::filtered`); findings the deny list refuses and
/// ones that score Bad are left out. `needs_admin` is set for HKLM.
#[cfg(test)]
pub fn scan(e: &Evidence, others: &[Record], roots: &RegRoots, out: &mut Vec<Candidate>) {
    scan_in(e, others, roots, &Places::of_this_pc(), out, &|_| {});
}

/// `scan` with the deny list's places the caller already gathered.
pub(in crate::uninstall) fn scan_in(e: &Evidence, others: &[Record], roots: &RegRoots, places: &Places, out: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    let rules = Rules::real();
    let context = Context { places, deny: &Live(places), rules: &rules };
    scan_observed(e, others, roots, &Branches::of_this_pc(), &context, out, observe);
}

#[cfg(test)]
pub(super) fn scan_with(e: &Evidence, others: &[Record], roots: &RegRoots, branches: &Branches, context: &Context, out: &mut Vec<Candidate>) {
    scan_observed(e, others, roots, branches, context, out, &|_| {});
}

fn scan_observed(e: &Evidence, others: &[Record], roots: &RegRoots, branches: &Branches, context: &Context, out: &mut Vec<Candidate>, observe: &dyn Fn(&Candidate)) {
    let claims = files::claimed_folders(others, context.places);
    let e = &e.filtered_claims(&claims, context.places, context.rules);
    // Classes are read through the 64-bit view, with their 32-bit halves by name.
    let classes: Vec<(Scope, View, String)> = branches
        .software
        .iter()
        .filter(|(_, view, _)| *view == View::Registry64)
        .map(|(hive, view, software)| (*hive, *view, format!(r"{software}\Classes")))
        .collect();
    let mut scanner = Scanner {
        e,
        name: AppName::new(&e.name, &e.publisher),
        deny: context.deny,
        claims,
        publisher_folders: files::publisher_folders(&e.publisher),
        publisher_has_others: files::publisher_has_others(&e.publisher, others),
        exe_names: files::trace_names(&e.executables, others),
        other_apps: others
            .iter()
            .flat_map(|r| [normalize(&r.name, ""), normalize(&r.name, &r.publisher)])
            .map(|name| name.replace(' ', ""))
            .collect(),
        other_names: others
            .iter()
            .flat_map(|r| [normalize(&r.name, ""), normalize(&r.name, &r.publisher)])
            .filter(|name| !name.is_empty())
            .collect(),
        classes: Vec::new(),
        classes_roots: classes.iter().map(|(hive, _, classes)| (*hive, classes.clone())).collect(),
        open_child: child,
        read_value: value_data,
        budget: SCAN_BUDGET,
        found: Vec::new(),
        observe,
    };
    for (hive, view, root) in &roots.software {
        scanner.software(*hive, *view, root);
    }
    scanner.uninstall_entry();
    scanner.msi_keys();
    for (hive, view, software) in &branches.software {
        scanner.lists(*hive, *view, software);
    }
    for (hive, view, list) in &branches.event_log {
        scanner.event_log(*hive, *view, list);
    }
    for (hive, view, classes) in &classes {
        scanner.com_classes(*hive, *view, classes);
    }
    for (hive, view, classes) in &classes {
        scanner.handlers(*hive, *view, classes);
        scanner.progids(*hive, *view, classes);
        scanner.open_with(*hive, *view, classes);
    }
    for (hive, view, software) in &branches.software {
        scanner.registered_applications(*hive, *view, software);
    }
    for (hive, view, software) in &branches.software {
        let list = format!(r"{software}\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved");
        scanner.approved(*hive, *view, &list);
    }
    scanner.reconcile();
    out.extend(scanner.found.into_iter().map(|(_, _, candidate)| candidate));
}

#[cfg(test)]
mod tests {
    use super::*;
    use guard::{ClassReader, LiveRegistry, Lookup, check_key_with, check_value_with};

    /// A test key `HKCU\Software\MYLE-test-<uuid>`, deleted when dropped (even after a failed assert).
    struct Fixture {
        base: String,
    }

    impl Fixture {
        fn new() -> Self {
            let base = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
            Scope::User.key().create_subkey(&base).unwrap();
            Fixture { base }
        }
        fn path(&self, rest: &str) -> String {
            if rest.is_empty() { self.base.clone() } else { format!(r"{}\{rest}", self.base) }
        }
        fn key(&self, rest: &str) -> RegKey {
            Scope::User.key().create_subkey(self.path(rest)).unwrap().0
        }
        fn set(&self, rest: &str, name: &str, value: &str) {
            self.key(rest).set_value(name, &value).unwrap();
        }
        fn number(&self, rest: &str, name: &str, value: u32) {
            self.key(rest).set_value(name, &value).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = Scope::User.key().delete_subkey_all(&self.base);
        }
    }

    /// Removes a fixture folder even after a failed assert.
    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// What follows `prefix` in `text`, case-insensitively and at a key boundary.
    fn strip_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
        let rest = text.get(prefix.len()..)?;
        (text[..prefix.len()].eq_ignore_ascii_case(prefix) && (rest.is_empty() || rest.starts_with('\\')))
            .then(|| rest.trim_start_matches('\\'))
    }

    /// The real deny list judging fixture keys as the keys they stand for:
    /// `<base>\…` is `Software\…` and `<base>\SYSTEM\…` is HKLM's `SYSTEM\…`. What
    /// the deny list reads back (class servers, verbs) comes from the fixture.
    struct Moved {
        base: String,
        places: Places,
    }

    impl Moved {
        fn real(&self, hive: Scope, key: &str) -> (Scope, String) {
            match strip_ci(key, &self.base) {
                Some(rest) if strip_ci(rest, "SYSTEM").is_some() => (Scope::Machine, rest.to_string()),
                Some("") => (hive, "Software".into()),
                Some(rest) => (hive, format!(r"Software\{rest}")),
                None => (hive, key.to_string()),
            }
        }
        fn fixture(&self, key: &str) -> String {
            match strip_ci(key, "Software") {
                Some("") => self.base.clone(),
                Some(rest) => format!(r"{}\{rest}", self.base),
                None => key.to_string(),
            }
        }
    }

    impl ClassReader for Moved {
        fn value(&self, _hive: Scope, key: &str, name: &str) -> Lookup<String> {
            LiveRegistry.value(Scope::User, &self.fixture(key), name)
        }
        fn subkeys(&self, _hive: Scope, key: &str) -> Lookup<Vec<String>> {
            LiveRegistry.subkeys(Scope::User, &self.fixture(key))
        }
    }

    impl Deny for Moved {
        fn key(&self, hive: Scope, key: &str) -> Result<(), String> {
            let (hive, key) = self.real(hive, key);
            check_key_with(hive, &key, &self.places, self)
        }
        fn value(&self, hive: Scope, key: &str, name: &str) -> Result<(), String> {
            let (hive, key) = self.real(hive, key);
            check_value_with(hive, &key, name, &self.places, self)
        }
    }

    /// Allows everything (for the bookkeeping test).
    struct Anything;
    impl Deny for Anything {
        fn key(&self, _: Scope, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn value(&self, _: Scope, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn places() -> Places {
        Places { windows: vec![PathBuf::from(r"C:\Windows")], ..Default::default() }
    }

    /// Scans the fixture: its key is the only `Software` root, and the per-app
    /// lists are read below it, laid out as Windows lays them out.
    fn run(fx: &Fixture, e: &Evidence, others: &[Record]) -> Vec<Candidate> {
        let moved = Moved { base: fx.base.clone(), places: places() };
        run_judged(fx, e, others, &moved)
    }

    /// `run`, with the install folder vetted by the rules the app uses.
    fn run_real(fx: &Fixture, e: &Evidence, others: &[Record]) -> Vec<Candidate> {
        let moved = Moved { base: fx.base.clone(), places: places() };
        run_with(fx, e, others, &moved, &Rules::real())
    }

    /// `run`, judged by `deny` instead of the real deny list.
    fn run_judged(fx: &Fixture, e: &Evidence, others: &[Record], deny: &dyn Deny) -> Vec<Candidate> {
        run_with(fx, e, others, deny, &Rules::new(&|_| true, &|_| false))
    }

    fn run_with(fx: &Fixture, e: &Evidence, others: &[Record], deny: &dyn Deny, rules: &Rules) -> Vec<Candidate> {
        let places = places();
        let roots = RegRoots { software: vec![(Scope::User, View::Registry64, fx.base.clone())] };
        let branches = Branches {
            software: vec![(Scope::User, View::Registry64, fx.base.clone())],
            event_log: vec![(Scope::User, View::Registry64, fx.path(r"SYSTEM\CurrentControlSet\Services\EventLog"))],
        };
        let mut out = Vec::new();
        scan_with(e, others, &roots, &branches, &Context { places: &places, deny, rules }, &mut out);
        out
    }

    /// An install folder in the temp folder (it need not exist).
    fn root() -> PathBuf {
        super::super::long_temp_dir().join(format!("myle-reg-{}", uuid::Uuid::new_v4())).join("Wand")
    }

    fn wand(root: &Path) -> Evidence {
        Evidence {
            name: "Wand".into(),
            publisher: "Acme".into(),
            root: Some(root.to_path_buf()),
            executables: vec![root.join("wand.exe")],
            ..Default::default()
        }
    }

    fn record(name: &str, publisher: &str, location: &Path) -> Record {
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

    fn key_at<'a>(found: &'a [Candidate], at: &str) -> Option<&'a Candidate> {
        found.iter().find(|c| matches!(&c.target, Some(Target::Key { key, .. }) if key.eq_ignore_ascii_case(at)))
    }

    fn value_at<'a>(found: &'a [Candidate], at: &str, value: &str) -> Option<&'a Candidate> {
        found.iter().find(|c| {
            matches!(&c.target, Some(Target::Value { key, name, .. }) if key.eq_ignore_ascii_case(at) && name.eq_ignore_ascii_case(value))
        })
    }

    fn labels(found: &[Candidate]) -> Vec<&str> {
        found.iter().map(|c| c.view.label.as_str()).collect()
    }

    fn has(candidate: &Candidate, reason: Reason) -> bool {
        candidate.view.reasons.contains(&reason.describe())
    }

    fn very_good(candidate: Option<&Candidate>) -> bool {
        candidate.is_some_and(|c| c.view.level == Level::VeryGood && c.view.eligible && c.view.group == Group::Registry)
    }

    // AB3: a value name too long for winreg's buffer is never enumerated; the
    // key is still found by its name, and its walk counts as incomplete.
    // An empty text value ended the whole program: its bytes are not aligned for u16.
    #[test]
    fn an_empty_or_odd_value_is_read_safely() {
        let value = |bytes: &[u8]| RegValue { bytes: bytes.to_vec().into(), vtype: RegType::REG_SZ };
        assert_eq!(text(&value(&[])).as_deref(), Some(""));
        assert_eq!(text(&value(&[65, 0, 0, 0])).as_deref(), Some("A"));
        assert_eq!(text(&value(&[65, 0, 66])).as_deref(), Some("A"));
        assert_eq!(text(&RegValue { bytes: vec![1, 0, 0, 0].into(), vtype: RegType::REG_DWORD }), None);
    }

    /// An uninstaller that still deletes its keys while they are read: the scan
    /// went on for hours, with one processor core at full load.
    #[test]
    fn listing_a_key_that_is_deleted_meanwhile_ends() {
        use super::super::{not_text, readable_keys};
        let fx = Fixture::new();
        let key = fx.key("Gone");
        fx.key(r"Gone\One");
        fx.key(r"Gone\Two");
        assert_eq!(readable_keys(&key).collect::<Vec<_>>(), ["One", "Two"]);
        Scope::User.key().delete_subkey_all(fx.path("Gone")).unwrap();
        // What winreg does by itself: the same error again and again.
        let errors: Vec<_> = key.enum_keys().take(1000).collect();
        assert!(errors.len() == 1000 && errors.iter().all(|one| one.as_ref().is_err_and(|e| !not_text(e))));
        assert_eq!(readable_keys(&key).count(), 0);
    }

    #[test]
    fn a_value_name_too_long_to_read_is_skipped_safely() {
        let fx = Fixture::new();
        fx.set("Wand", "Theme", "dark");
        fx.set("Wand", &"n".repeat(2048), "x");
        let found = run(&fx, &wand(&root()), &[]);
        let key = key_at(&found, &fx.path("Wand")).expect("the Wand key");
        assert!(has(key, Reason::Exact));
        assert!(has(key, Reason::Incomplete), "{:?}", key.view.reasons);
    }

    #[test]
    fn an_exact_software_key_is_very_good() {
        let fx = Fixture::new();
        fx.set("Wand", "Theme", "dark");
        fx.set("Other", "Theme", "dark");
        let found = run(&fx, &wand(&root()), &[]);
        let key = key_at(&found, &fx.path("Wand")).expect("the Wand key");
        assert!(very_good(Some(key)), "{:?}", key.view.reasons);
        assert!(has(key, Reason::Exact));
        assert!(!key.view.needs_admin);
        assert!(matches!(&key.target, Some(Target::Key { hive: Scope::User, view: View::Registry64, .. })));
        assert!(key.view.label.starts_with(r"HKEY_CURRENT_USER\Software\MYLE-test-"), "{}", key.view.label);
        assert_eq!(found.len(), 1, "{:?}", labels(&found));
    }

    #[test]
    fn a_publisher_key_with_an_install_dir_value_is_explicit() {
        let fx = Fixture::new();
        let root = root();
        fx.set(r"Vendor\App", "InstallDir", &format!(r"{}\", root.display()));
        fx.set(r"Vendor\Other", "InstallDir", r"C:\Elsewhere");
        let found = run(&fx, &Evidence { publisher: "Vendor".into(), ..wand(&root) }, &[]);
        let app = key_at(&found, &fx.path(r"Vendor\App"));
        assert!(app.is_some_and(|app| has(app, Reason::Explicit)), "{:?}", labels(&found));
        assert!(very_good(app));
        assert!(key_at(&found, &fx.path("Vendor")).is_none(), "the publisher's key also holds another app's key");
        assert_eq!(found.len(), 1, "{:?}", labels(&found));
    }

    #[test]
    fn the_microsoft_branch_is_skipped() {
        let fx = Fixture::new();
        let root = root();
        for branch in ["Microsoft", "Windows", "Classes", "Clients", "Policies", "RegisteredApplications", "WOW6432Node"] {
            fx.set(&format!(r"{branch}\Wand"), "InstallDir", &root.display().to_string());
        }
        let found = run(&fx, &wand(&root), &[]);
        assert!(found.is_empty(), "{:?}", labels(&found));
    }

    #[test]
    fn rot13_userassist_names_are_decoded() {
        assert_eq!(rot13("P:\\Cebtenz Svyrf\\Jnaq.rkr"), "C:\\Program Files\\Wand.exe");
        assert_eq!(rot13(&rot13("{6D809377}\\Ωmega\\x.EXE")), "{6D809377}\\Ωmega\\x.EXE");
    }

    #[test]
    fn keys_found_by_name_count_their_depth_and_never_below_two() {
        let fx = Fixture::new();
        let root = root();
        fx.set(r"One\Two\Wand", "x", "1");
        fx.set(r"One\Two\Three\Wand", "x", "1");
        fx.set(r"One\Two\Tool", "InstallDir", &root.display().to_string());
        // Three levels down is never read, even where a value would tie it to the app.
        fx.set(r"One\Two\Three\Tool", "InstallDir", &root.display().to_string());
        fx.set(r"Solo\Wand", "x", "1");
        let found = run(&fx, &wand(&root), &[]);
        // Exact +3, Depth(2) -2.
        assert_eq!(key_at(&found, &fx.path(r"One\Two\Wand")).map(|c| c.view.level), Some(Level::Questionable));
        // Exact +3, Depth(1) 0.
        assert_eq!(key_at(&found, &fx.path(r"Solo\Wand")).map(|c| c.view.level), Some(Level::Good));
        assert!(very_good(key_at(&found, &fx.path(r"One\Two\Tool"))));
        assert!(key_at(&found, &fx.path(r"One\Two\Three\Wand")).is_none());
        assert!(key_at(&found, &fx.path(r"One\Two\Three\Tool")).is_none());
        assert_eq!(found.len(), 3, "{:?}", labels(&found));
    }

    #[test]
    fn a_publisher_key_holding_only_the_app_is_good_and_the_app_key_under_it_very_good() {
        let fx = Fixture::new();
        fx.key(r"Acme\Wand");
        fx.set(r"Busy\Wand", "x", "1");
        fx.set(r"Busy\Other", "x", "1");
        let found = run(&fx, &wand(&root()), &[]);
        let publisher = key_at(&found, &fx.path("Acme")).expect("the publisher's key");
        assert_eq!(publisher.view.level, Level::Good);
        assert!(has(publisher, Reason::NameIsPublisher) && has(publisher, Reason::EmptyOrAllMatched));
        let app = key_at(&found, &fx.path(r"Acme\Wand")).expect("the app's key");
        assert!(very_good(Some(app)));
        assert!(has(app, Reason::PublisherParent) && has(app, Reason::EmptyOrAllMatched));
        // `Busy` is not the publisher: only the app's own key under it counts.
        assert!(key_at(&found, &fx.path("Busy")).is_none());
        assert!(key_at(&found, &fx.path(r"Busy\Wand")).is_some());
    }

    #[test]
    fn generic_and_similar_names_lower_the_level() {
        let fx = Fixture::new();
        fx.set("Data", "x", "1");
        fx.set("Wand Tools", "x", "1");
        let found = run(&fx, &Evidence { name: "Data".into(), ..wand(&root()) }, &[]);
        let key = key_at(&found, &fx.path("Data")).expect("the Data key");
        assert!(has(key, Reason::Generic));
        assert_eq!(key.view.level, Level::Good);
        let others = [record("Wand Tools Pro", "Acme", Path::new(r"C:\Elsewhere\Pro"))];
        let found = run(&fx, &Evidence { name: "Wand Tools".into(), ..wand(&root()) }, &others);
        let key = key_at(&found, &fx.path("Wand Tools")).expect("the Wand Tools key");
        assert!(has(key, Reason::SimilarApp));
        assert_eq!(key.view.level, Level::Good);
    }

    #[test]
    fn a_program_or_the_default_value_makes_a_key_explicit() {
        let fx = Fixture::new();
        let root = root();
        let helper = PathBuf::from(r"C:\Tools\wandhelper.exe");
        fx.set(r"Misc\Launcher", "ExePath", &format!(r#""{}" --start"#, helper.display()));
        fx.set(r"Misc\Shell", "", &root.join("bin").join("x.exe").display().to_string());
        fx.set(r"Misc\Unrelated", "Path", r"C:\Tools\other.exe");
        fx.set(r"Misc\NotAnInstallValue", "LastFile", &root.join("x.txt").display().to_string());
        let mut e = wand(&root);
        e.executables.push(helper);
        let found = run(&fx, &e, &[]);
        assert!(very_good(key_at(&found, &fx.path(r"Misc\Launcher"))));
        assert!(very_good(key_at(&found, &fx.path(r"Misc\Shell"))));
        assert_eq!(found.len(), 2, "{:?}", labels(&found));
    }

    #[test]
    fn a_key_tied_to_another_installed_app_is_not_offered() {
        let fx = Fixture::new();
        let root = root();
        let steam = PathBuf::from(r"C:\Games\Steam");
        fx.set("Wand", "Library", &steam.join("library.vdf").display().to_string());
        fx.set("Toolbox", "InstallDir", &root.display().to_string());
        fx.set(r"Toolbox\Wand Pro", "x", "1");
        fx.set(r"Plain\Wand", "x", "1");
        // A mod manager's record of the app is the manager's, whatever it points to.
        fx.set(r"Vortex\Games\Wand", "Path", &root.display().to_string());
        fx.set(r"Mods\Library", "InstallDir", &root.display().to_string());
        let others = [
            record("Steam", "Valve", &steam),
            record("Wand Pro", "Other", Path::new(r"C:\Elsewhere\Pro")),
            record("Vortex", "Nexus Mods", Path::new(r"C:\Elsewhere\Vortex")),
            record("Mods", "Nexus Mods", Path::new(r"C:\Elsewhere\Mods")),
        ];
        let found = run(&fx, &wand(&root), &others);
        assert!(key_at(&found, &fx.path("Wand")).is_none(), "a value names Steam's folder");
        assert!(key_at(&found, &fx.path("Toolbox")).is_none(), "it holds a key named like another installed app");
        assert!(key_at(&found, &fx.path(r"Vortex\Games\Wand")).is_none(), "it sits in another installed app's key");
        assert!(key_at(&found, &fx.path(r"Mods\Library")).is_none(), "it sits in another installed app's key");
        assert!(key_at(&found, &fx.path(r"Plain\Wand")).is_some());
        assert_eq!(found.len(), 1, "{:?}", labels(&found));
        // With neither manager installed, what they kept of the app is the app's.
        let found = run(&fx, &wand(&root), &others[..2]);
        assert!(very_good(key_at(&found, &fx.path(r"Mods\Library"))));
        assert!(key_at(&found, &fx.path(r"Vortex\Games\Wand")).is_some());
    }

    #[test]
    fn a_left_over_uninstall_entry_is_explicit() {
        let fx = Fixture::new();
        let entry = r"Microsoft\Windows\CurrentVersion\Uninstall\Wand";
        fx.set(entry, "DisplayName", "Wand");
        let at = |key: &str| Some(Identity::Desktop { scope: Scope::User, view: View::Registry64, key: fx.path(key) });
        let found = run(&fx, &Evidence { entry: at(entry), ..wand(&root()) }, &[]);
        let key = key_at(&found, &fx.path(entry));
        assert!(very_good(key) && key.is_some_and(|key| has(key, Reason::Explicit)), "{:?}", labels(&found));
        let gone = run(&fx, &Evidence { entry: at(r"Microsoft\Windows\CurrentVersion\Uninstall\Gone"), ..wand(&root()) }, &[]);
        assert!(gone.is_empty(), "{:?}", labels(&gone));
    }

    #[test]
    fn msi_key_paths_are_read_as_windows_installer_writes_them() {
        use MsiRoot::{Classes, Hive};
        use Scope::{Machine, User};
        use View::{Registry32, Registry64};
        let key = |root, view, key: &str, name: Option<&str>| Some((root, view, key.to_string(), name.map(str::to_string)));
        assert_eq!(msi_key(r"00:\CLSID\{X}\"), key(Classes, Registry32, r"CLSID\{X}", None));
        assert_eq!(msi_key(r"02:\Software\Acme\Wand\InstallDir"), key(Hive(Machine), Registry32, r"Software\Acme\Wand", Some("InstallDir")));
        assert_eq!(msi_key(r"01:\Software\Acme\Wand\"), key(Hive(User), Registry64, r"Software\Acme\Wand", None));
        assert_eq!(msi_key(r"01:\Software\Classes\CLSID\{X}\"), key(Hive(User), Registry32, r"Software\Classes\CLSID\{X}", None));
        assert_eq!(msi_key(r"01:\Software\ClassesX\Y\"), key(Hive(User), Registry64, r"Software\ClassesX\Y", None));
        assert_eq!(msi_key(r"20:\Wand.File\"), key(Classes, Registry64, "Wand.File", None));
        assert_eq!(msi_key(r"20:\Wand.File\shell\open\command\Path"), key(Classes, Registry64, r"Wand.File\shell\open\command", Some("Path")));
        assert_eq!(msi_key(r"21:\Software\Acme\"), key(Hive(User), Registry64, r"Software\Acme", None));
        assert_eq!(msi_key(r"22:\SOFTWARE\Acme\"), key(Hive(Machine), Registry64, r"SOFTWARE\Acme", None));
        for other in [
            r"03:\S-1-5-18\Software\Acme\",
            r"23:\S-1-5-18\Software\Acme\",
            r"02:\",
            r"02:\Software\\Acme\",
            r"02:\Software\Acme\\",
            r"C:\Program Files\Wand\wand.exe",
            r"04:\Software\Acme\",
        ] {
            assert_eq!(msi_key(other), None, "{other}");
        }
    }

    // R34
    #[test]
    fn msi_keys_and_values_that_remain_are_offered_at_good_never_automatic() {
        let fx = Fixture::new();
        fx.set(r"Zed\Installer", "Done", "1");
        fx.set(r"Zed\Values", "Setting", "x");
        let e = Evidence {
            msi_keys: vec![
                format!(r"01:\{}\", fx.path(r"Zed\Installer")),
                format!(r"01:\{}", fx.path(r"Zed\Values\Setting")),
                format!(r"01:\{}", fx.path(r"Zed\Values\Missing")),
                format!(r"01:\{}\", fx.path(r"Zed\Gone")),
                format!(r"03:\{}\", fx.path(r"Zed\Installer")),
            ],
            ..wand(&root())
        };
        let found = run(&fx, &e, &[]);
        let key = key_at(&found, &fx.path(r"Zed\Installer"));
        let value = value_at(&found, &fx.path(r"Zed\Values"), "Setting");
        for found in [key, value] {
            let found = found.expect("a remaining MSI entry");
            assert_eq!(found.view.level, Level::Good, "{:?}", found.view.reasons);
            assert!(found.view.eligible);
            assert!(has(found, Reason::Explicit) && has(found, Reason::SharedMsiKey));
        }
        assert_eq!(found.len(), 2, "{:?}", labels(&found));
    }

    // U5: an `HKCR` key path is looked for where the product was registered.
    #[test]
    fn msi_class_keys_are_looked_for_in_the_products_own_hive() {
        let fx = Fixture::new();
        fx.set(r"Classes\Wand.File", "", "Wand file");
        fx.set(r"Classes\Wand.File\shell\open\command", "", r#""C:\Elsewhere\viewer.exe" "%1""#);
        let at = |scope| Evidence { msi_keys: vec![r"00:\Wand.File\".into()], msi_scope: scope, ..wand(&root()) };
        let class = fx.path(r"Classes\Wand.File");
        // The fixture stands for the current user's classes only.
        for scope in [Some(Scope::User), None] {
            let found = run(&fx, &at(scope), &[]);
            let key = key_at(&found, &class).unwrap_or_else(|| panic!("{scope:?}: {:?}", labels(&found)));
            assert!(matches!(&key.target, Some(Target::Key { hive: Scope::User, view: View::Registry32, .. })));
            assert_eq!(key.view.level, Level::Good);
        }
        let found = run(&fx, &at(Some(Scope::Machine)), &[]);
        assert!(found.is_empty(), "a per-machine product's HKCR is the machine's: {:?}", labels(&found));
    }

    // R31, R35 on this PC, through the live deny list: a machine-wide key needs
    // administrator rights, and keeps the view its prefix names (`02` 32-bit, `22` 64-bit).
    #[test]
    fn a_machine_finding_needs_administrator_rights_and_keeps_its_view() {
        let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        // U7: Windows always lists programs in both views; finding none is a failure, not a pass.
        for (prefix, view, bits) in [("02", View::Registry32, true), ("22", View::Registry64, false)] {
            let list = open(Scope::Machine, view, uninstall).expect("Windows' uninstall list");
            let leaf = crate::uninstall::readable_keys(&list).next().expect("an entry to check");
            let e = Evidence { name: "Zzqx".into(), msi_keys: vec![format!(r"{prefix}:\{uninstall}\{leaf}\")], ..Default::default() };
            let places = places();
            let yes = Rules::new(&|_| true, &|_| false);
            let none = Branches { software: Vec::new(), event_log: Vec::new() };
            let mut found = Vec::new();
            scan_with(&e, &[], &RegRoots::default(), &none, &Context { places: &places, deny: &Live(&places), rules: &yes }, &mut found);
            let key = key_at(&found, &format!(r"{uninstall}\{leaf}")).expect("the existing machine entry");
            assert!(key.view.needs_admin);
            assert!(matches!(&key.target, Some(Target::Key { hive: Scope::Machine, view: v, .. }) if *v == view), "{prefix}");
            assert!(key.view.label.starts_with(r"HKEY_LOCAL_MACHINE\SOFTWARE"), "{}", key.view.label);
            assert_eq!(key.view.label.ends_with("(32-bit)"), bits, "{}", key.view.label);
        }
    }

    #[test]
    fn per_app_lists_give_up_the_apps_entries_only() {
        let fx = Fixture::new();
        let root = root();
        let exe = root.join("wand.exe").display().to_string();
        let other = r"C:\Other\other.exe";
        let cv = r"Microsoft\Windows\CurrentVersion";
        fx.set(&format!(r"{cv}\App Paths\wand.exe"), "", &exe);
        fx.set(&format!(r"{cv}\App Paths\other.exe"), "", other);
        fx.set(&format!(r"{cv}\Run"), "Wand", &format!(r#""{exe}" /background"#));
        fx.set(&format!(r"{cv}\Run"), "Other", &format!(r#""{other}""#));
        fx.set(&format!(r"{cv}\RunOnce"), "WandOnce", &exe);
        let compat = r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags";
        fx.set(&format!(r"{compat}\Layers"), &exe, "~ HIGHDPIAWARE");
        fx.set(&format!(r"{compat}\Layers"), other, "~ HIGHDPIAWARE");
        fx.number(&format!(r"{compat}\Compatibility Assistant\Store"), &exe, 1);
        fx.number(&format!(r"{compat}\Compatibility Assistant\Persisted"), &exe, 1);
        let mui = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        let helper = r"C:\Tools\wandhelper.exe";
        fx.set(mui, &format!("{exe}.FriendlyAppName"), "Wand");
        fx.set(mui, &format!("{exe}.ApplicationCompany"), "Acme");
        fx.set(mui, &format!("{helper}.FriendlyAppName"), "Wand helper");
        fx.set(mui, &format!("{helper}x.FriendlyAppName"), "Another program");
        fx.set(mui, r"C:\Other\wand.exe.FriendlyAppName", "Wand");
        let folders = format!(r"{cv}\Installer\Folders");
        fx.set(&folders, &format!(r"{}\", root.display()), "");
        fx.set(&folders, &format!(r"{}\sub\", root.display()), "");
        fx.set(&folders, r"C:\Other\", "");
        let mut e = wand(&root);
        e.executables.push(PathBuf::from(helper));
        let found = run(&fx, &e, &[]);
        let at = |rest: &str| fx.path(rest);
        assert!(very_good(key_at(&found, &at(&format!(r"{cv}\App Paths\wand.exe")))));
        assert!(very_good(value_at(&found, &at(&format!(r"{cv}\Run")), "Wand")));
        assert!(very_good(value_at(&found, &at(&format!(r"{cv}\RunOnce")), "WandOnce")));
        for list in ["Layers", r"Compatibility Assistant\Store", r"Compatibility Assistant\Persisted"] {
            assert!(very_good(value_at(&found, &at(&format!(r"{compat}\{list}")), &exe)), "{list}");
        }
        assert!(very_good(value_at(&found, &at(mui), &format!("{exe}.FriendlyAppName"))));
        assert!(very_good(value_at(&found, &at(mui), &format!("{exe}.ApplicationCompany"))));
        assert!(very_good(value_at(&found, &at(mui), &format!("{helper}.FriendlyAppName"))));
        assert!(very_good(value_at(&found, &at(&folders), &format!(r"{}\", root.display()))));
        assert!(very_good(value_at(&found, &at(&folders), &format!(r"{}\sub\", root.display()))));
        assert_eq!(found.len(), 11, "{:#?}", labels(&found));
        assert!(found.iter().all(|c| has(c, Reason::Explicit) && !c.view.needs_admin));
    }

    #[test]
    fn recognizes_only_corroborated_missing_installer_traces() {
        let fx = Fixture::new();
        let app_root = root();
        let install_sources = app_root.parent().unwrap();
        let app = "Steam Game Idler";
        let mui = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        let pca = r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
        let missing = install_sources.join("Steam.Game.Idler_6.5.0_x64-setup.exe");
        let wrong_title = install_sources.join("Steam.Game.Idler_6.5.1_x64-setup.exe");
        let different_app = install_sources.join("Other App_6.5.0_x64-setup.exe");
        let present = install_sources.join("Steam Game Idler_6.5.2_x64-setup.exe");
        std::fs::create_dir(install_sources).unwrap();
        std::fs::write(&present, b"fixture").unwrap();
        let cache = |path: &Path| format!("{}.FriendlyAppName", path.display());
        fx.set(mui, &cache(&missing), app);
        fx.set(mui, &cache(&wrong_title), "Another program");
        fx.set(mui, &cache(&different_app), app);
        fx.set(mui, &cache(&present), app);
        for path in [&missing, &wrong_title, &different_app, &present] {
            fx.number(pca, path.to_str().unwrap(), 1);
        }
        let evidence = Evidence { name: app.into(), ..Default::default() };
        let found = run(&fx, &evidence, &[]);
        let same_app = record(app, "Vendor", &app_root);
        let conflicting = run(&fx, &evidence, &[same_app]);
        std::fs::remove_file(present).unwrap();
        std::fs::remove_dir(install_sources).unwrap();

        assert!(very_good(value_at(&found, &fx.path(mui), &cache(&missing))));
        assert!(very_good(value_at(&found, &fx.path(pca), missing.to_str().unwrap())));
        assert_eq!(found.len(), 2, "{:?}", labels(&found));
        assert!(conflicting.is_empty());
    }

    #[test]
    fn user_assist_names_are_decoded_and_known_folders_resolved() {
        let fx = Fixture::new();
        let root = PathBuf::from(r"C:\Program Files\Wand");
        let count = r"Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\Count";
        let through_folder = rot13(r"{6D809377-6AF0-444B-8957-A3773F02200E}\Wand\wand.exe");
        let plain = rot13(r"C:\Program Files\Wand\tools\setup.exe");
        for name in [&through_folder, &plain, &rot13(r"C:\Program Files\Wanda\wanda.exe"), &rot13("Microsoft.Windows.Explorer")] {
            fx.number(count, name, 1);
        }
        fx.number(r"Microsoft\Windows\CurrentVersion\Explorer\UserAssist\NotAGuid\Count", &plain, 1);
        let found = run(&fx, &wand(&root), &[]);
        let decoded = value_at(&found, &fx.path(count), &through_folder).expect("the program under a known folder");
        assert!(very_good(Some(decoded)));
        assert!(decoded.view.label.ends_with(r"C:\Program Files\Wand\wand.exe"), "{}", decoded.view.label);
        assert!(very_good(value_at(&found, &fx.path(count), &plain)));
        assert_eq!(found.len(), 2, "{:#?}", labels(&found));
    }

    #[test]
    fn shared_dll_counts_go_only_for_files_that_are_gone() {
        let fx = Fixture::new();
        let root = root();
        let _folder = Folder(root.parent().unwrap().to_path_buf());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("present.dll"), b"x").unwrap();
        let list = r"Microsoft\Windows\CurrentVersion\SharedDLLs";
        for file in [root.join("gone.dll"), root.join("present.dll"), PathBuf::from(r"C:\Other\gone.dll")] {
            fx.number(list, &file.display().to_string(), 1);
        }
        let found = run(&fx, &wand(&root), &[]);
        assert!(very_good(value_at(&found, &fx.path(list), &root.join("gone.dll").display().to_string())));
        assert_eq!(found.len(), 1, "{:#?}", labels(&found));
    }

    #[test]
    fn event_log_sources_whose_message_files_are_the_apps_are_explicit() {
        let fx = Fixture::new();
        let root = root();
        let logs = r"SYSTEM\CurrentControlSet\Services\EventLog";
        let message = root.join("msg.dll").display().to_string();
        fx.set(&format!(r"{logs}\Application\Wand"), "EventMessageFile", &message);
        fx.set(&format!(r"{logs}\Application\Mixed"), "EventMessageFile", &format!(r"{message};%SystemRoot%\System32\x.dll"));
        fx.set(&format!(r"{logs}\System\Other"), "EventMessageFile", r"%SystemRoot%\System32\EventCreate.exe");
        fx.set(&format!(r"{logs}\System\Empty"), "EventMessageFile", "");
        let found = run(&fx, &wand(&root), &[]);
        assert!(very_good(key_at(&found, &fx.path(&format!(r"{logs}\Application\Wand")))));
        assert_eq!(found.len(), 1, "{:#?}", labels(&found));
    }

    #[test]
    fn the_apps_com_classes_libraries_and_shell_extensions_are_explicit() {
        let fx = Fixture::new();
        let root = root();
        let class = "{12345678-1234-1234-1234-123456789ABC}";
        let library = "{87654321-4321-4321-4321-CBA987654321}";
        let app_id = "{11111111-2222-3333-4444-555555555555}";
        let windows = "{22222222-3333-4444-5555-666666666666}";
        let own = |file: &str| root.join(file).display().to_string();
        fx.set(&format!(r"Classes\CLSID\{class}\InprocServer32"), "", &own("shell.dll"));
        fx.set(&format!(r"Classes\CLSID\{class}\TypeLib"), "", library);
        fx.set(&format!(r"Classes\CLSID\{class}"), "AppID", app_id);
        fx.set(&format!(r"Classes\AppID\{app_id}"), "", "Wand");
        fx.set(&format!(r"Classes\WOW6432Node\CLSID\{class}\InprocServer32"), "", &own("shell32.dll"));
        fx.set(&format!(r"Classes\TypeLib\{library}\1.0\0\win64"), "", &own("wand.tlb"));
        fx.set(&format!(r"Classes\CLSID\{windows}\InprocServer32"), "", r"%SystemRoot%\System32\shell32.dll");
        fx.set(r"Classes\*\shellex\ContextMenuHandlers\WandMenu", "", class);
        fx.set(&format!(r"Classes\Directory\shellex\ContextMenuHandlers\{class}"), "", "");
        fx.set(r"Classes\SystemFileAssociations\.jpg\shellex\ContextMenuHandlers\WandJpg", "", class);
        fx.set(r"Classes\*\shellex\ContextMenuHandlers\Other", "", windows);
        let approved = r"Microsoft\Windows\CurrentVersion\Shell Extensions\Approved";
        fx.set(approved, class, "Wand menu");
        fx.set(approved, windows, "Windows");
        let found = run(&fx, &wand(&root), &[]);
        let at = |rest: &str| fx.path(rest);
        for key in [
            format!(r"Classes\CLSID\{class}"),
            format!(r"Classes\WOW6432Node\CLSID\{class}"),
            format!(r"Classes\TypeLib\{library}"),
            r"Classes\*\shellex\ContextMenuHandlers\WandMenu".to_string(),
            format!(r"Classes\Directory\shellex\ContextMenuHandlers\{class}"),
            r"Classes\SystemFileAssociations\.jpg\shellex\ContextMenuHandlers\WandJpg".to_string(),
        ] {
            assert!(very_good(key_at(&found, &at(&key))), "{key}: {:#?}", labels(&found));
        }
        assert!(very_good(value_at(&found, &at(approved), class)));
        // The deny list keeps AppID entries, and Windows' class is not the app's.
        assert!(key_at(&found, &at(&format!(r"Classes\AppID\{app_id}"))).is_none());
        assert_eq!(found.len(), 7, "{:#?}", labels(&found));
        // R36: no AppID finding is even produced, whatever the deny list would say.
        let unjudged = run_judged(&fx, &wand(&root), &[], &Anything);
        assert!(key_at(&unjudged, &at(&format!(r"Classes\AppID\{app_id}"))).is_none(), "{:#?}", labels(&unjudged));
    }

    // U2
    #[test]
    fn progids_whose_every_verb_is_the_apps_are_explicit() {
        let fx = Fixture::new();
        let root = root();
        let run_app = format!(r#""{}" "%1""#, root.join("wand.exe").display());
        // One of the app's accepted classes, and a class that is not the app's.
        let class = "{12345678-1234-1234-1234-123456789ABC}";
        let foreign = "{22222222-3333-4444-5555-666666666666}";
        fx.set(&format!(r"Classes\CLSID\{class}\InprocServer32"), "", &root.join("shell.dll").display().to_string());
        fx.set(r"Classes\Wand.File\shell\open\command", "", &run_app);
        fx.set(r"Classes\Wand.File\shell\edit\command", "", r#""%ProgramFiles%\..\x.exe" "%1""#);
        // A blank command run by the app's class, and a verb run only by it.
        fx.set(r"Classes\Wand.Link\shell\open\command", "", &run_app);
        fx.set(r"Classes\Wand.Link\shell\runas\command", "", "");
        fx.set(r"Classes\Wand.Link\shell\runas\command", "DelegateExecute", class);
        fx.set(r"Classes\Wand.Delegate\shell\open\command", "DelegateExecute", class);
        // A verb with no command, a blank one, and ones another class runs are not the app's.
        fx.set(r"Classes\Wand.Bare\shell\open\command", "", &run_app);
        fx.key(r"Classes\Wand.Bare\shell\print");
        fx.set(r"Classes\Wand.Blank\shell\open\command", "", &run_app);
        fx.set(r"Classes\Wand.Blank\shell\share\command", "", " ");
        fx.set(r"Classes\Wand.Foreign\shell\open\command", "", &run_app);
        fx.set(r"Classes\Wand.Foreign\shell\open\command", "DelegateExecute", foreign);
        fx.set(r"Classes\Wand.Handler\shell\open\command", "", &run_app);
        fx.set(r"Classes\Wand.Handler\shell\open", "ExplorerCommandHandler", foreign);
        fx.key(r"Classes\Wand.NoVerbs\shell");
        fx.set(r"Classes\Mixed.File\shell\open\command", "", &run_app);
        fx.set(r"Classes\Mixed.File\shell\print\command", "", r#""C:\Other\other.exe" /p "%1""#);
        fx.set(r"Classes\.wand\shell\open\command", "", &run_app);
        fx.set(r"Classes\txtfile\shell\open\command", "", &run_app);
        // R26: a ProgID that names one of Windows' classes stays.
        let scripting = "{0D43FE01-F093-11CF-8940-00A0C9054228}";
        fx.set(r"Classes\Wand.Script\CLSID", "", scripting);
        fx.set(&format!(r"Classes\CLSID\{scripting}\InprocServer32"), "", r"%SystemRoot%\System32\scrrun.dll");
        fx.set(r"Classes\Wand.Script\shell\open\command", "", &run_app);
        let found = run(&fx, &wand(&root), &[]);
        assert!(very_good(key_at(&found, &fx.path(r"Classes\Wand.Link"))), "{:#?}", labels(&found));
        assert!(very_good(key_at(&found, &fx.path(r"Classes\Wand.Delegate"))), "{:#?}", labels(&found));
        assert!(very_good(key_at(&found, &fx.path(&format!(r"Classes\CLSID\{class}")))));
        assert_eq!(found.len(), 3, "{:#?}", labels(&found));
    }

    #[test]
    fn what_windows_kept_about_a_removed_handler_goes_with_it() {
        let fx = Fixture::new();
        let root = root();
        let run_app = format!(r#""{}" "%1""#, root.join("wand.exe").display());
        fx.set(r"Classes\Wand.File\shell\open\command", "", &run_app);
        fx.set(r"Classes\Applications\wand.exe\shell\open\command", "", &run_app);
        fx.set(r"Classes\Applications\other.exe\shell\open\command", "", r#""C:\Other\other.exe" "%1""#);
        fx.set(r"Classes\.wnd\OpenWithProgids", "Wand.File", "");
        fx.set(r"Classes\.wnd\OpenWithProgids", "Other.File", "");
        fx.set(r"Wand\Capabilities", "ApplicationName", "Wand");
        fx.set(r"Wander\Capabilities", "ApplicationName", "Wander");
        for (name, key) in [("Wand Files", "Wand"), ("Wander", "Wander"), ("Wand", "Gone"), ("Wandb", "Gone too")] {
            fx.set("RegisteredApplications", name, &fx.path(&format!(r"{key}\Capabilities")));
        }
        let found = run(&fx, &wand(&root), &[]);
        assert!(key_at(&found, &fx.path(r"Classes\Applications\wand.exe")).is_some(), "{:#?}", labels(&found));
        assert!(key_at(&found, &fx.path(r"Classes\Applications\other.exe")).is_none());
        let types = fx.path(r"Classes\.wnd\OpenWithProgids");
        assert!(value_at(&found, &types, "Wand.File").is_some(), "{:#?}", labels(&found));
        assert!(value_at(&found, &types, "Other.File").is_none());
        let defaults = fx.path("RegisteredApplications");
        // The key is offered here, or it is gone and the entry has the app's name.
        assert!(value_at(&found, &defaults, "Wand Files").is_some(), "{:#?}", labels(&found));
        assert!(value_at(&found, &defaults, "Wand").is_some(), "{:#?}", labels(&found));
        assert!(value_at(&found, &defaults, "Wander").is_none());
        assert!(value_at(&found, &defaults, "Wandb").is_none());
    }

    #[test]
    fn network_log_settings_go_with_the_program_they_are_for() {
        let fx = Fixture::new();
        let root = root();
        for name in ["wand_RASAPI32", "wand_RASMANCS", "wandb_RASAPI32", "update_RASAPI32", "IpHlpSvc"] {
            fx.set(&format!(r"Microsoft\Tracing\{name}"), "FileDirectory", r"%windir%\tracing");
        }
        let mut e = wand(&root);
        e.executables = vec![root.join("wand.exe"), root.join("update.exe")];
        let found = run(&fx, &e, &[]);
        let key = |name: &str| fx.path(&format!(r"Microsoft\Tracing\{name}"));
        assert!(key_at(&found, &key("wand_RASAPI32")).is_some(), "{:#?}", labels(&found));
        assert!(key_at(&found, &key("wand_RASMANCS")).is_some());
        // A name many apps share, another program's, and a part of Windows.
        for name in ["wandb_RASAPI32", "update_RASAPI32", "IpHlpSvc"] {
            assert!(key_at(&found, &key(name)).is_none(), "{name}");
        }
    }

    #[test]
    fn a_startup_setting_goes_with_the_entry_it_was_for() {
        let fx = Fixture::new();
        let root = root();
        let cv = r"Microsoft\Windows\CurrentVersion";
        let approved = format!(r"{cv}\Explorer\StartupApproved\Run");
        fx.set(&format!(r"{cv}\Run"), "WandTray", &root.join("wand.exe").display().to_string());
        fx.set(&format!(r"{cv}\Run"), "Wand", r"C:\Other\other.exe");
        for name in ["WandTray", "Wand", "Wander"] {
            fx.set(&approved, name, "");
        }
        let key = fx.path(&approved);
        let found = run(&fx, &wand(&root), &[]);
        assert!(value_at(&found, &key, "WandTray").is_some(), "{:#?}", labels(&found));
        // Another program still starts under this name.
        assert!(value_at(&found, &key, "Wand").is_none());
        assert!(value_at(&found, &key, "Wander").is_none());

        fx.key(&format!(r"{cv}\Run")).delete_value("Wand").unwrap();
        let found = run(&fx, &wand(&root), &[]);
        assert!(value_at(&found, &key, "Wand").is_some(), "{:#?}", labels(&found));
        // Unless another installed app has the name.
        let found = run(&fx, &wand(&root), &[record("Wand", "Other", Path::new(r"C:\Other"))]);
        assert!(value_at(&found, &key, "Wand").is_none());
    }

    // K2: the scanner works from the filtered evidence.
    #[test]
    fn programs_in_another_apps_folder_are_not_the_apps() {
        let fx = Fixture::new();
        let root = root();
        let steam = PathBuf::from(r"C:\Games\Steam");
        let helper = steam.join("steam_helper.exe").display().to_string();
        let exe = root.join("wand.exe").display().to_string();
        let cv = r"Microsoft\Windows\CurrentVersion";
        fx.set(&format!(r"{cv}\Run"), "Wand", &exe);
        fx.set(&format!(r"{cv}\Run"), "Helper", &helper);
        let mui = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        fx.set(mui, &format!("{exe}.FriendlyAppName"), "Wand");
        fx.set(mui, &format!("{helper}.FriendlyAppName"), "Helper");
        let mut e = wand(&root);
        e.executables.push(PathBuf::from(&helper));
        let found = run(&fx, &e, &[record("Steam", "Valve", &steam)]);
        assert!(value_at(&found, &fx.path(&format!(r"{cv}\Run")), "Wand").is_some());
        assert!(value_at(&found, &fx.path(mui), &format!("{exe}.FriendlyAppName")).is_some());
        assert_eq!(found.len(), 2, "{:#?}", labels(&found));
        // Nor does a refused install folder vouch for anything inside it.
        let refused = run(&fx, &e, &[record("Wand Suite", "Acme", &root.join("suite"))]);
        assert!(refused.iter().all(|c| !c.view.label.to_lowercase().contains(&exe.to_lowercase())), "{:#?}", labels(&refused));
    }

    // K3: list entries are matched by their full path, never by a program's name alone.
    #[test]
    fn a_generic_helper_name_alone_never_ties_an_entry() {
        let fx = Fixture::new();
        let root = root();
        let update = root.join("Update.exe").display().to_string();
        let mui = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        fx.set(mui, &format!("{update}.FriendlyAppName"), "Wand updater");
        fx.set(mui, r"C:\Elsewhere\Update.exe.FriendlyAppName", "Someone else's updater");
        fx.number(r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers", r"C:\Elsewhere\Update.exe", 1);
        let e = Evidence { executables: vec![PathBuf::from(&update)], ..wand(&root) };
        let found = run(&fx, &e, &[]);
        assert!(value_at(&found, &fx.path(mui), &format!("{update}.FriendlyAppName")).is_some());
        assert_eq!(found.len(), 1, "{:#?}", labels(&found));
    }

    #[test]
    fn a_list_shared_by_both_views_is_read_once() {
        let fx = Fixture::new();
        fx.set("A", "x", "1");
        fx.set("B", "x", "1");
        fx.set("B", "y", "1");
        let native = open(Scope::User, View::Registry64, &fx.path("A")).unwrap();
        let wow = open(Scope::User, View::Registry32, &fx.path("A")).unwrap();
        let other = open(Scope::User, View::Registry64, &fx.path("B")).unwrap();
        assert!(same_key(&native, &wow), "the current user's Software is one key in both views");
        assert!(!same_key(&native, &other));
        assert!(open_list(Scope::User, View::Registry64, &fx.path("A")).is_some());
        assert!(open_list(Scope::User, View::Registry32, &fx.path("A")).is_none());
    }

    /// A bare scanner for the bookkeeping and walk tests. Its values stand for
    /// keys that need not exist, so each reads as the text "x".
    fn scanner<'a>(e: &'a Evidence, deny: &'a dyn Deny) -> Scanner<'a> {
        Scanner {
            e,
            deny,
            claims: Vec::new(),
            name: AppName::new("", ""),
            publisher_folders: Vec::new(),
            publisher_has_others: false,
            exe_names: HashSet::new(),
            other_apps: Default::default(),
            other_names: Vec::new(),
            classes: Vec::new(),
            classes_roots: Vec::new(),
            open_child: child,
            read_value: |_, _, _, _| Some(RegValue { bytes: vec![b'x', 0, 0, 0].into(), vtype: RegType::REG_SZ }.into()),
            budget: SCAN_BUDGET,
            found: Vec::new(),
            observe: &|_| {},
        }
    }

    // R37: a value finding keeps the data the scan read; one that cannot be read is not offered.
    #[test]
    fn a_value_finding_keeps_the_data_the_scan_read() {
        let fx = Fixture::new();
        fx.set("Wand", "Size", "42");
        let e = Evidence::default();
        let mut scanner = scanner(&e, &Anything);
        scanner.read_value = value_data;
        let key = fx.path("Wand");
        let at = || At { hive: Scope::User, view: View::Registry64, key: &key };
        assert!(scanner.add_value(at(), "Size", "Size", vec![Reason::Explicit], ""));
        assert!(!scanner.add_value(at(), "Missing", "Missing", vec![Reason::Explicit], ""));
        let live = StoredValue::from(fx.key("Wand").get_raw_value("Size").unwrap());
        assert_eq!(scanner.found.len(), 1);
        assert!(matches!(&scanner.found[0].2.target, Some(Target::Value { data, .. }) if *data == live));
    }

    // U7
    #[test]
    fn a_walk_that_cannot_read_everything_is_incomplete() {
        let fx = Fixture::new();
        let deep: Vec<String> = (1..=10).map(|level| format!("L{level}")).collect();
        fx.set(&format!(r"Deep\{}", deep.join(r"\")), "x", "1");
        fx.set(&format!(r"Fits\{}", deep[..7].join(r"\")), "x", "1");
        for i in 0..10 {
            fx.number("Many", &format!("v{i}"), i);
        }
        fx.set(r"Locked\Inside", "x", "1");
        let e = Evidence::default();
        let mut scanner = scanner(&e, &Anything);
        let incomplete = |scanner: &mut Scanner, key: &str| {
            let opened = open(Scope::User, View::Registry64, &fx.path(key)).unwrap();
            scanner.walk(View::Registry64, &opened).incomplete
        };
        assert!(!incomplete(&mut scanner, "Fits"));
        assert!(incomplete(&mut scanner, "Deep"), "past the depth limit");
        assert!(!incomplete(&mut scanner, "Many"));
        scanner.budget = 5;
        assert!(incomplete(&mut scanner, "Many"), "past the entry limit");
        scanner.budget = SCAN_BUDGET;
        assert!(!incomplete(&mut scanner, "Locked"));
        scanner.open_child = |key, view, name| if name.eq_ignore_ascii_case("Inside") { None } else { child(key, view, name) };
        assert!(incomplete(&mut scanner, "Locked"), "a key that cannot be opened");
        // End to end: an app key the walk cannot finish is never automatic.
        fx.set(&format!(r"Wand\{}", deep.join(r"\")), "x", "1");
        let found = run(&fx, &wand(&root()), &[]);
        let key = key_at(&found, &fx.path("Wand")).expect("the Wand key");
        assert!(has(key, Reason::Incomplete));
        assert_eq!(key.view.level, Level::Good);
    }

    // U1 (G1): a Windows program, a host or a shared program captured as the app's is never its own.
    #[test]
    fn windows_and_host_programs_never_tie_entries_to_the_app() {
        let cv = r"Microsoft\Windows\CurrentVersion";
        let mui = r"Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        let count = format!(r"{cv}\Explorer\UserAssist\{{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}}\Count");
        let approved = format!(r"{cv}\Shell Extensions\Approved");
        let class = "{12345678-1234-1234-1234-123456789ABC}";
        for program in [r"C:\Windows\System32\mstsc.exe", r"C:\Windows\System32\cmd.exe", r"C:\Program Files\PowerShell\7\pwsh.exe"] {
            let fx = Fixture::new();
            let name = Path::new(program).file_name().unwrap().to_string_lossy().into_owned();
            fx.set(&format!(r"{cv}\Run"), "Remote", &format!(r#""{program}" /v:server"#));
            fx.set(&format!(r"{cv}\RunOnce"), "Once", program);
            fx.set(&format!(r"{cv}\App Paths\{name}"), "", program);
            fx.set(r"Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers", program, "~ HIGHDPIAWARE");
            fx.set(mui, &format!("{program}.FriendlyAppName"), "x");
            fx.number(&count, &rot13(program), 1);
            fx.set(r"Vendor\Thing", "ExePath", program);
            fx.set(&format!(r"Classes\CLSID\{class}\LocalServer32"), "", program);
            fx.set(&approved, class, "x");
            fx.set(r"Classes\Remote.File\shell\open\command", "", &format!(r#""{program}" "%1""#));
            let mut e = wand(&root());
            e.executables.push(PathBuf::from(program));
            let found = run(&fx, &e, &[]);
            assert!(found.is_empty(), "{program}: {:#?}", labels(&found));
        }
    }

    // U3: a class the deny list keeps never vouches for Windows' approval of it.
    #[test]
    fn a_refused_class_vouches_for_nothing() {
        let fx = Fixture::new();
        let root = root();
        let class = "{12345678-1234-1234-1234-123456789ABC}";
        // The app's 64-bit server, but Windows serves the 32-bit half: the deny list keeps the class.
        fx.set(&format!(r"Classes\CLSID\{class}\InprocServer32"), "", &root.join("shell.dll").display().to_string());
        fx.set(&format!(r"Classes\WOW6432Node\CLSID\{class}\InprocServer32"), "", r"C:\Windows\SysWOW64\shell32.dll");
        fx.set(r"Microsoft\Windows\CurrentVersion\Shell Extensions\Approved", class, "x");
        fx.set(r"Classes\Wand.Link\shell\open\command", "DelegateExecute", class);
        let found = run(&fx, &wand(&root), &[]);
        assert!(found.is_empty(), "{:#?}", labels(&found));
    }

    // U4
    #[test]
    fn a_top_level_key_holding_keys_that_are_not_the_apps_is_never_automatic() {
        let fx = Fixture::new();
        let root = root();
        let install = root.display().to_string();
        fx.set("Acme Labs", "InstallDir", &install);
        fx.set(r"Acme Labs\Other Product", "x", "1");
        fx.set("Toolkit", "InstallDir", &install);
        fx.set(r"Toolkit\Wand", "x", "1");
        fx.set(r"Toolkit\Plugin", "InstallDir", &install);
        fx.set("Solo", "InstallDir", &install);
        fx.set(r"Nested\Holder", "InstallDir", &install);
        fx.set(r"Nested\Holder\Other Product", "x", "1");
        let found = run(&fx, &wand(&root), &[]);
        let vendor = key_at(&found, &fx.path("Acme Labs")).expect("the vendor's key");
        assert!(has(vendor, Reason::VendorKey));
        assert_eq!(vendor.view.level, Level::Good);
        for key in ["Toolkit", "Solo", r"Nested\Holder"] {
            let found = key_at(&found, &fx.path(key));
            assert!(very_good(found) && found.is_some_and(|c| !has(c, Reason::VendorKey)), "{key}");
        }
    }

    // V3, with the install folder vetted by the rules the app uses.
    #[test]
    fn the_apps_own_key_keeps_its_settings_and_a_partial_name_is_not_the_apps() {
        // "Wand" in `C:\Program Files\Wand`: its own key, with an ordinary `Settings` subkey, stays Very good.
        let fx = Fixture::new();
        let wand_root = PathBuf::from(r"C:\Program Files\Wand");
        fx.set("Wand", "InstallDir", &wand_root.display().to_string());
        fx.set(r"Wand\Settings", "Theme", "dark");
        let found = run_real(&fx, &wand(&wand_root), &[]);
        let own = key_at(&found, &fx.path("Wand"));
        assert!(very_good(own) && own.is_some_and(|c| !has(c, Reason::VendorKey)), "{:#?}", labels(&found));
        // "Photon": a vendor's key that also holds "Photon Pro" (only a partial match) is never automatic.
        let fx = Fixture::new();
        let photon_root = PathBuf::from(r"C:\Program Files\Photon");
        fx.set("Lumen Labs", "InstallDir", &photon_root.display().to_string());
        fx.set(r"Lumen Labs\Photon Pro", "x", "1");
        let photon = Evidence { name: "Photon".into(), publisher: "Lumen".into(), ..wand(&photon_root) };
        let found = run_real(&fx, &photon, &[]);
        let vendor = key_at(&found, &fx.path("Lumen Labs")).expect("the vendor's key");
        assert!(has(vendor, Reason::VendorKey), "{:?}", vendor.view.reasons);
        assert_eq!(vendor.view.level, Level::Good);
    }

    #[test]
    fn the_same_finding_twice_keeps_the_more_cautious_level_and_a_key_is_no_surer_than_what_it_holds() {
        let e = Evidence::default();
        let mut scanner = scanner(&e, &Anything);
        let at = |key| At { hive: Scope::User, view: View::Registry64, key };
        scanner.add_key(at(r"Software\Wand"), vec![Reason::Explicit], "");
        scanner.add_key(at(r"Software\Wand"), vec![Reason::Dodgy, Reason::Depth(0)], "");
        scanner.add_key(at(r"Software\Tools"), vec![Reason::Explicit], "");
        scanner.add_value(at(r"Software\Tools\Cache"), "Size", "Size", vec![Reason::Explicit, Reason::Incomplete], "");
        scanner.add_key(at(r"Software\Toolsmith"), vec![Reason::Explicit], "");
        scanner.add_key(at(r"Software\Gone"), vec![Reason::StillUsed], "");
        scanner.reconcile();
        let level = |key: &str| {
            scanner.found.iter().find(|(id, ..)| id.2 == key.to_lowercase() && id.3.is_none()).map(|(_, _, c)| c.view.level)
        };
        assert_eq!(scanner.found.iter().filter(|(id, ..)| id.2 == r"software\wand").count(), 1);
        assert_eq!(level(r"Software\Wand"), Some(Level::Questionable));
        assert_eq!(level(r"Software\Tools"), Some(Level::Good), "it holds a Good value");
        assert_eq!(level(r"Software\Toolsmith"), Some(Level::VeryGood), "a neighbour, not inside");
        assert_eq!(level(r"Software\Gone"), None, "Bad is dropped");
    }

    #[test]
    fn the_live_scan_finds_nothing_for_an_app_this_pc_never_had() {
        let started = std::time::Instant::now();
        let e = Evidence { name: "Zzqxw Qqvjk".into(), publisher: "Zzqxw".into(), ..Default::default() };
        let mut found = Vec::new();
        scan(&e, &[], &RegRoots::of_this_pc(), &mut found);
        assert!(found.is_empty(), "{:#?}", labels(&found));
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{:?}", started.elapsed());
    }
}
