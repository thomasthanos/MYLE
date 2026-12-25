// ! The eight Software Health scans. Each returns findings paired with the ! target the backend keeps to act on them. Every scan is read-only and ! holds to the safety lists in `sys`: Windows, Microsoft, drivers, hardware ! vendors and MYLE are never offered for a change.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use uuid::Uuid;
use super::{registry_leftovers, sys};
use super::{Blocked, Finding, Target};
/// Reports how far a scan is, 0..1.
pub type Tick<'a> = &'a (dyn Fn(f32) + Sync);
pub(super) struct Scan {
    pub items: Vec<(Finding, Target)>,
    pub warning: Option<String>,
}

pub(super) fn scan(module: &str, tick: Tick) -> Result<Scan, String> {
    let items = match module {
        "leftovers" => return Ok(leftovers(tick)),
        "broken" => broken(),
        "redundant" => redundant(),
        "hibernation" => hibernation(tick),
        "permissions" => permissions(),
        "notifications" => notifications(tick),
        "installers" => installers(),
        "suspicious" => suspicious(tick),
        other => return Err(format!("Unknown module {other}")),
    };
    Ok(Scan { items, warning: None })
}
fn id() -> String {
    Uuid::new_v4().simple().to_string()
}
pub(super) fn finding(module: &'static str, title: impl Into<String>) -> Finding {
    Finding {
        id: id(),
        module,
        title: title.into(),
        app: None,
        evidence: Vec::new(),
        detail: String::new(),
        path: None,
        size: None,
        confidence: None,
        enabled: None,
        flags: Vec::new(),
        actions: Vec::new(),
        cleanup_action: None,
        recommended: false,
        review_reason: None,
        blocked: None,
    }
}
/// For what is the whole PC's: only an administrator changes that.
fn machine_wide(hive: &str) -> Option<Blocked> {
    (hive == "HKLM" && !crate::elevated_pipe::is_elevated(std::process::id())).then_some(Blocked::Admin)
}
/// What people call the browser `exe`.
pub(super) fn browser_name(exe: &str) -> &'static str {
    match exe {
        "msedge.exe" => "Microsoft Edge",
        "brave.exe" => "Brave",
        "firefox.exe" => "Firefox",
        _ => "Google Chrome",
    }
}
// ─── Installed software, once, for several scans ─────────────────────────────
#[derive(Clone, Debug)]
pub(super) struct Installed {
    pub(super) name: String,
    pub(super) install_location: Option<String>,
    pub(super) uninstall: Option<String>,
    pub(super) publisher: String,
    pub(super) display_icon: Option<String>,
}
/// An entry of Windows' list of installed apps, components included, with
/// the name of its key (`BraveSoftware Brave-Browser`).
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub(super) key: String,
    pub(super) app: Installed,
}
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_ROOTS: [(&str, &str); 4] = [
    ("HKLM", UNINSTALL),
    ("HKCU", UNINSTALL),
    ("HKLM", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ("HKCU", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
];
fn uninstall_keys() -> Vec<(&'static str, String, Installed)> {
    uninstall_keys_at(&UNINSTALL_ROOTS)
}
/// Every entry, system components too: a hidden component of a vendor's
/// still counts as that vendor being installed.
pub(super) fn uninstall_entries() -> Vec<Entry> {
    let mut out = Vec::new();
    for (hive, root_path) in UNINSTALL_ROOTS {
        let Some(root) = sys::open(hive, root_path) else {
            continue;
        };
        for name in sys::subkeys(&root) {
            let Some(key) = sys::open(hive, &format!("{root_path}\\{name}")) else {
                continue;
            };
            out.push(Entry {
                app: Installed {
                    name: sys::string(&key, "DisplayName").unwrap_or_else(|| name.clone()),
                    install_location: sys::string(&key, "InstallLocation"),
                    uninstall: sys::string(&key, "UninstallString"),
                    publisher: sys::string(&key, "Publisher").unwrap_or_default(),
                    display_icon: sys::string(&key, "DisplayIcon"),
                },
                key: name,
            });
        }
    }
    out
}
fn uninstall_keys_at(roots: &[(&'static str, &str)]) -> Vec<(&'static str, String, Installed)> {
    let mut out = Vec::new();
    for &(hive, uninstall_root) in roots {
        let Some(root) = sys::open(hive, uninstall_root) else {
            continue;
        };
        for name in sys::subkeys(&root) {
            let full_path = format!("{uninstall_root}\\{name}");
            let Some(key) = sys::open(hive, &full_path) else {
                continue;
            };
            // Updates and components without a display name are skipped.
            let Some(display) = sys::string(&key, "DisplayName") else {
                continue;
            };
            if sys::dword(&key, "SystemComponent") == Some(1) {
                continue;
            }
            out.push((
                hive,
                full_path,
                Installed {
                    name: display,
                    install_location: sys::string(&key, "InstallLocation"),
                    uninstall: sys::string(&key, "UninstallString")
                        .or_else(|| sys::string(&key, "QuietUninstallString")),
                    publisher: sys::string(&key, "Publisher").unwrap_or_default(),
                    display_icon: sys::string(&key, "DisplayIcon"),
                },
            ));
        }
    }
    out
}
fn installed_list() -> Vec<Installed> {
    uninstall_keys()
        .into_iter()
        .map(|(_, _, app)| app)
        .collect()
}
/// Installed programs that say where they live: name and folder. The Disk
/// Analyzer keeps these folders out of the Recycle Bin.
pub(crate) fn install_locations() -> Vec<(String, PathBuf)> {
    installed_list()
        .into_iter()
        .filter_map(|app| {
            let location = app.install_location.as_deref()?.trim().trim_matches('"').trim();
            (!location.is_empty()).then(|| (app.name, PathBuf::from(sys::expand(location))))
        })
        .collect()
}
fn installation_status(app: &Installed) -> (sys::Presence, sys::Presence, sys::Presence) {
    let location = app
        .install_location
        .as_deref()
        .map(|p| sys::path_status(Path::new(&sys::expand(p.trim_matches('"'))), true))
        .unwrap_or(sys::Presence::Unknown);
    let uninstaller = app
        .uninstall
        .as_deref()
        .map(sys::program_status)
        .unwrap_or(sys::Presence::Unknown);
    let icon = app
        .display_icon
        .as_deref()
        .map(icon_path)
        .map(|p| sys::path_status(Path::new(&p), false))
        .unwrap_or(sys::Presence::Unknown);
    (location, uninstaller, icon)
}
fn icon_path(icon: &str) -> String {
    let text = sys::expand(icon.trim());
    let path = text
        .rsplit_once(',')
        .filter(|(_, index)| index.trim().parse::<i32>().is_ok())
        .map_or(text.as_str(), |(path, _)| path);
    path.trim().trim_matches('"').to_string()
}
fn broken_candidate(
    location: sys::Presence,
    uninstaller: sys::Presence,
    icon: sys::Presence,
) -> bool {
    let evidence = [location, uninstaller, icon];
    !evidence.contains(&sys::Presence::Present)
        && [location, uninstaller].contains(&sys::Presence::Missing)
}
fn installed_elsewhere(app: &Installed, list: &[Installed]) -> bool {
    list.iter().any(|other| {
        sys::norm(&other.name) == sys::norm(&app.name) && {
            let (folder, command, icon) = installation_status(other);
            [folder, command, icon].contains(&sys::Presence::Present)
        }
    })
}
fn registered_paths(app: &Installed) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(location) = &app.install_location {
        paths.push(PathBuf::from(sys::expand(location.trim_matches('"'))));
    }
    for exe in app
        .uninstall
        .as_deref()
        .and_then(sys::program_of)
        .into_iter()
        .chain(app.display_icon.as_deref().map(icon_path))
    {
        if !exe.is_empty()
            && !sys::system_path(&exe)
            && let Some(parent) = Path::new(&exe).parent()
        {
            // A shared Program Files or drive root is not an application folder.
            if parent.components().count() > 2 {
                paths.push(parent.to_path_buf());
            }
        }
    }
    paths
}
fn related_folder(folder: &Path, installed: &Path) -> bool {
    let normalize = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    let folder = normalize(folder);
    let installed = normalize(installed);
    !installed.is_empty()
        && (folder == installed
            || folder.starts_with(&format!("{installed}\\"))
            || installed.starts_with(&format!("{folder}\\")))
}
fn orphan_folder_evidence(
    registered_location: bool,
    uninstaller: sys::Presence,
    icon: sys::Presence,
) -> bool {
    registered_location && uninstaller == sys::Presence::Missing && icon != sys::Presence::Present
}
fn orphan_folder_owner<'a>(path: &Path, list: &'a [Installed]) -> Option<&'a Installed> {
    list.iter().find(|app| {
        if sys::protected_name(&app.name) || sys::protected_name(&app.publisher) {
            return false;
        }
        // A name match or nearby vendor folder does not establish ownership.
        let registered_location = app.install_location.as_deref().is_some_and(|location| {
            Path::new(&sys::expand(location.trim_matches('"')))
                .as_os_str()
                .to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .eq_ignore_ascii_case(path.to_string_lossy().trim_end_matches(['\\', '/']))
        });
        let (_, uninstaller, icon) = installation_status(app);
        orphan_folder_evidence(registered_location, uninstaller, icon)
    })
}
/// What in a folder may keep it: whether that is so is for the caller.
#[derive(Debug, Default)]
struct Contents {
    /// Programs, installers and shortcuts (their file names).
    programs: Vec<String>,
    /// Save games, mods or profiles.
    saves: bool,
}
/// Whether a folder must stay whatever else is known: it is too big or deep
/// to read through, or part of it can't be read. What else it holds goes in
/// `found`.
fn contents_kept(path: &Path, depth: usize, budget: &mut usize, found: &mut Contents) -> bool {
    // An unreadable/truncated tree cannot be verified as abandoned.
    let Ok(entries) = std::fs::read_dir(path) else {
        return true;
    };
    for entry in entries {
        if *budget == 0 {
            return true;
        }
        *budget -= 1;
        let Ok(entry) = entry else {
            return true;
        };
        let Ok(kind) = entry.file_type() else {
            return true;
        };
        if kind.is_symlink() {
            return true;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let extension = entry.path().extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        if kind.is_file() {
            // Save games (FromSoftware's .sl2, Bethesda's .ess and .fos among them).
            if ["sav", "save", "sl2", "ess", "fos"].contains(&extension.as_str()) {
                found.saves = true;
            } else if ["exe", "msi", "lnk"].contains(&extension.as_str()) {
                found.programs.push(name);
            }
            continue;
        }
        if kind.is_dir() {
            if ["saves", "savegames", "savedgames", "mods", "profiles"].contains(&name.to_lowercase().as_str()) {
                found.saves = true;
            }
            if depth == 0 || contents_kept(&entry.path(), depth - 1, budget, found) {
                return true;
            }
        }
    }
    false
}
/// Whether a program in `folder` runs, is a service, has a shortcut, starts
/// with Windows or is on the PATH (`live`: those paths and command lines,
/// lowercase). Then the folder is an app's, whatever its name.
fn in_use(folder: &Path, live: &[String]) -> bool {
    let inside = format!("{}\\", folder.to_string_lossy().to_lowercase().trim_end_matches('\\'));
    live.iter().any(|path| path.contains(&inside))
}
/// The names of a key's values, read with `registry_read`'s safe enumeration
/// (winreg's `enum_values` writes past a fixed buffer for a value name of 2048
/// characters or more): none from a key holding such a name, every readable
/// one from any other.
fn value_names(key: &winreg::RegKey) -> Vec<String> {
    crate::registry_read::readable_values(key).map(|(name, _)| name).collect()
}
/// What starts with Windows (the Run keys) and the folders on the PATH,
/// lowercase, for `in_use`.
fn startup_and_path() -> Vec<String> {
    let mut out: Vec<String> = ["HKCU", "HKLM"]
        .into_iter()
        .filter_map(|hive| sys::open(hive, RUN))
        .flat_map(|key| {
            let names = value_names(&key);
            names.into_iter().filter_map(move |name| key.get_value::<String, _>(name).ok())
        })
        .map(|command| sys::expand(&command).to_lowercase())
        .collect();
    let path = std::env::var_os("PATH").unwrap_or_default();
    out.extend(std::env::split_paths(&path).map(|dir| format!("{}\\", dir.to_string_lossy().to_lowercase().trim_end_matches('\\'))));
    out
}
/// Normalised vendor and product words of everything installed, for matching
/// a folder's name against software that is really there.
fn installed_tokens(list: &[Installed]) -> HashSet<String> {
    let mut set = HashSet::new();
    for app in list {
        set.insert(sys::norm(&app.name));
        for word in app.name.split(|c: char| !c.is_alphanumeric()) {
            let w = sys::norm(word);
            if w.len() >= 4 {
                set.insert(w);
            }
        }
        for location in registered_paths(app) {
            for folder in location.components().rev().take(2) {
                let w = sys::norm(&folder.as_os_str().to_string_lossy());
                if w.len() >= 4 {
                    set.insert(w);
                }
            }
        }
        let pub_norm = sys::norm(&app.publisher);
        if pub_norm.len() >= 4 {
            set.insert(pub_norm);
        }
    }
    set
}
/// Running programs, services, AppX packages and shortcuts: whatever runs or
/// is installed outside the Uninstall list still counts as present.
struct Live {
    /// Their folder and file names.
    tokens: HashSet<String>,
    /// Their programs' paths and command lines, lowercase, for `in_use`.
    paths: Vec<String>,
}
fn live() -> Result<Live, String> {
    let script = "$ErrorActionPreference = 'Stop'; $r = @(Get-Process | Where-Object Path | ForEach-Object Path); $p = $r | ForEach-Object { Split-Path (Split-Path $_) -Leaf; Split-Path $_ -Leaf }; $s = @(Get-CimInstance Win32_Service | ForEach-Object { $_.PathName }); $a = Get-AppxPackage | ForEach-Object { $_.Name }; $w = New-Object -ComObject WScript.Shell; $n = [Collections.Generic.List[object]]::new(); $t = [Collections.Generic.List[object]]::new(); @([Environment]::GetFolderPath('StartMenu'),[Environment]::GetFolderPath('CommonStartMenu'),[Environment]::GetFolderPath('Desktop'),[Environment]::GetFolderPath('CommonDesktopDirectory')) | Where-Object { $_ } | ForEach-Object { Get-ChildItem -LiteralPath $_ -Filter '*.lnk' -Recurse -ErrorAction SilentlyContinue | ForEach-Object { $n.Add($_.BaseName); $t.Add($w.CreateShortcut($_.FullName).TargetPath) } }; @{ names = @($p) + $s + @($a) + @($n) + @($t); paths = $r + $s + @($t) } | ConvertTo-Json -Compress";
    let text = sys::powershell(script).map_err(|_| "Windows could not verify the full list of active software. Folder checks need the apps, services and shortcuts lists.")?;
    parse_live(&text)
}

fn parse_live(text: &str) -> Result<Live, String> {
    #[derive(serde::Deserialize)]
    struct Evidence {
        names: Vec<Option<String>>,
        paths: Vec<Option<String>>,
    }

    let evidence: Evidence = serde_json::from_str(text.trim())
        .map_err(|_| "Windows returned an unreadable active software list.")?;
    let strings = |values: Vec<Option<String>>| {
        values
            .into_iter()
            .flatten()
            .filter(|text| !text.is_empty())
    };
    let mut tokens = HashSet::new();
    for text in strings(evidence.names) {
        for part in text.split(['\\', '"', '.']) {
            let w = sys::norm(part);
            if w.len() >= 4 && w != "exe" && w != "program" && w != "programfiles" {
                tokens.insert(w);
            }
        }
    }
    let paths: Vec<String> = strings(evidence.paths).map(|path| path.to_lowercase()).collect();
    // Short names too ("uv.exe"), which claim a folder of exactly their name.
    tokens.extend(paths.iter().filter_map(|path| program_name(Path::new(path.trim_matches('"')))));
    Ok(Live { tokens, paths })
}
/// A program's or script's name ("pnpm" for pnpm.cmd, "uv" for uv.exe). One
/// of two or three letters claims only a folder of exactly that name.
fn program_name(program: &Path) -> Option<String> {
    let extension = program.extension()?.to_string_lossy().to_lowercase();
    if !["exe", "cmd", "bat", "ps1"].contains(&extension.as_str()) {
        return None;
    }
    let stem = sys::norm(&program.file_stem()?.to_string_lossy());
    (stem.len() >= 2).then_some(stem)
}
// ─── 1. Uninstallation leftovers ─────────────────────────────────────────────
/// Where uninstallers leave settings and profiles behind, and where a folder
/// nothing claims may be shown (for review only). Program Files is left to
/// registered installations.
const USER_DATA_ROOTS: [&str; 3] = ["APPDATA", "LOCALAPPDATA", "ProgramData"];
/// A leftover folder must have been left alone this long: anything touched
/// in the last week is still in use. An app uninstalled days ago has its
/// leftovers found already.
const IDLE_DAYS: u64 = 7;
/// Windows' own folders in AppData and ProgramData, the same on every PC:
/// never shown as unclaimed. Apps' folders are told apart by what is on the
/// PC instead (installed list, processes, services, Store apps, shortcuts,
/// the PATH, and the games Ludusavi's manifest knows).
const WINDOWS_OWN: &[&str] = &[
    "packagecache", "virtualstore", "d3dscache", "connecteddevicesplatform", "crashdumps",
    "peerdistrepub", "placeholdertilelogofolder", "publishers", "comms", "history", "tempstate",
    "elevateddiagnostics", "packagemanagement", "usoshared", "usoprivate", "softwaredistribution",
    "regid", "ssh", "fontcache", "identities", "certificates", "credentials", "crypto",
];
/// Words too common to tie a folder to a program on their own: an installed
/// "… Installer" or a "… Client" service doesn't claim every folder named so.
const GENERIC_WORDS: &[&str] = &[
    "installer", "install", "uninstall", "setup", "update", "updater", "cloud", "local", "player",
    "client", "manager", "service", "services", "edition", "deck", "conf", "config", "repo", "play",
    "data", "system", "launcher", "helper", "host", "tools", "common", "shared", "runtime", "plugin",
    "plugins", "program", "files", "user", "users", "store", "online", "desktop", "mobile", "studio",
    "games", "game", "portable", "network", "report", "reporter", "epic", "core", "free", "light",
    // Folders on the PATH, and where programs are often run from, that say nothing about a program.
    "bin", "cmd", "sbin", "lib", "libexec", "scripts", "usr", "system32", "wbem", "windowsapps",
    "downloads", "documents", "temp", "appdata", "roaming", "programfiles", "programfilesx86", "users",
];
/// Whether something on this PC goes by the folder's name: a name of four
/// letters or more inside it (or it inside one), or a whole word of it ("npm"
/// in "npm-cache"). A folder of two or three letters ("uv") only by exactly
/// its name. For a folder no registered installation owns, common words alone
/// don't count.
fn claimed(name: &str, tokens: &HashSet<String>, unclaimed: bool) -> bool {
    let folder = sys::norm(name);
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .map(sys::norm)
        .filter(|word| word.len() >= 3)
        .collect();
    tokens
        .iter()
        .filter(|token| !unclaimed || !GENERIC_WORDS.contains(&token.as_str()))
        .any(|token| {
            if folder.len() < 4 {
                *token == folder
            } else if token.len() >= 4 {
                folder.contains(token.as_str()) || token.contains(&folder)
            } else {
                words.iter().any(|word| word == token)
            }
        })
}
/// Folder names on the PATH, where command-line tools live (npm, Python,
/// Git…), and the names of the tools there ("pnpm", "uv"): a tool installed
/// without an Uninstall entry still counts.
fn path_tokens() -> HashSet<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut tokens: HashSet<String> = std::env::split_paths(&path)
        .flat_map(|dir| {
            dir.components()
                .rev()
                .take(2)
                .map(|part| sys::norm(&part.as_os_str().to_string_lossy()))
                .collect::<Vec<_>>()
        })
        .filter(|word| word.len() >= 3 && !GENERIC_WORDS.contains(&word.as_str()))
        .collect();
    // Windows' own folders have tools of their own ("sc", "control"), which name no app.
    for dir in std::env::split_paths(&path).filter(|dir| !sys::system_path(&dir.to_string_lossy())) {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            tokens.extend(
                entries
                    .flatten()
                    .take(5000)
                    .filter_map(|entry| program_name(&entry.path()))
                    .filter(|name| !GENERIC_WORDS.contains(&name.as_str())),
            );
        }
    }
    tokens
}
/// Programs Windows saw run (the shell's MuiCache, the Compatibility
/// Assistant, UserAssist) that are still on disk: a portable app with no
/// Uninstall entry still counts while its program is there, wherever it is.
fn ran_programs() -> Vec<PathBuf> {
    let mut names: Vec<String> = Vec::new();
    let values = |hive: &str, path: &str| -> Vec<String> {
        sys::open(hive, path)
            .map(|key| value_names(&key))
            .unwrap_or_default()
    };
    // "C:\…\app.exe.FriendlyAppName", "C:\…\app.exe.ApplicationCompany"
    names.extend(values("HKCU", r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache"));
    names.extend(values("HKCU", r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store"));
    // ROT13 names; a known folder's id stands for its path ("{6D809377-…}\App\app.exe").
    const USER_ASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    if let Some(root) = sys::open("HKCU", USER_ASSIST) {
        for id in sys::subkeys(&root) {
            names.extend(values("HKCU", &format!(r"{USER_ASSIST}\{id}\Count")).iter().map(|name| rot13(name)));
        }
    }
    let mut seen = HashSet::new();
    names
        .into_iter()
        .filter_map(|name| {
            let end = name.to_ascii_lowercase().find(".exe")? + 4;
            let text = &name[..end];
            let path = match text.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
                Some((id, rest)) => sys::known_folder(id)?.join(rest.trim_start_matches('\\')),
                None => PathBuf::from(text),
            };
            (path.is_absolute() && seen.insert(text.to_lowercase()) && path.is_file()).then_some(path)
        })
        .collect()
}
fn rot13(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}
/// Names a program that ran goes by: its file and its two folders. Setups
/// are left out: the installer of an app that is gone, still in Downloads,
/// doesn't make its leftovers in use.
fn ran_tokens(programs: &[PathBuf]) -> HashSet<String> {
    let mut set = HashSet::new();
    for program in programs.iter().filter(|program| !sys::system_path(&program.to_string_lossy())) {
        let stem = program.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        if ["setup", "install", "redist"].iter().any(|word| stem.to_lowercase().contains(word)) {
            continue;
        }
        let folders = program.parent().into_iter().flat_map(|dir| dir.components().rev().take(2));
        for word in std::iter::once(sys::norm(&stem)).chain(folders.map(|part| sys::norm(&part.as_os_str().to_string_lossy()))) {
            if word.len() >= 3 && !GENERIC_WORDS.contains(&word.as_str()) {
                set.insert(word);
            }
        }
        set.extend(program_name(program).filter(|name| !GENERIC_WORDS.contains(&name.as_str())));
    }
    set
}
/// The folder names in AppData, LocalAppData and ProgramData where games keep
/// saves and settings, from Ludusavi's manifest (the one Game Saves uses).
/// Such a folder stays while a game in it is on the PC (`saves_in_use`).
fn save_roots_in(manifest: &str) -> HashSet<String> {
    let mut roots = HashSet::new();
    for marker in ["<winAppData>/", "<winLocalAppData>/", "<winProgramData>/"] {
        for (at, _) in manifest.match_indices(marker) {
            let rest = &manifest[at + marker.len()..];
            let name = &rest[..rest.find(['/', '"', '\'', '\n', '\r']).unwrap_or(rest.len())];
            // "<game>/…" and "*/…" stand for any folder: they name none.
            if !name.is_empty() && !name.contains(['<', '*', '?', '[']) {
                roots.insert(sys::norm(name));
            }
        }
    }
    roots
}
fn game_save_roots() -> HashSet<String> {
    crate::game_saves::manifest_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| save_roots_in(&text))
        .unwrap_or_default()
}
/// Whether a folder games keep saves in holds a game that is on the PC: a
/// folder in it, two levels down at most, goes by the name of something here
/// ("Godot\app_userdata\<game>"). One that can't be read is kept.
fn saves_in_use(path: &Path, tokens: &HashSet<String>) -> bool {
    let mut stack = vec![(path.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return true;
        };
        for entry in entries.flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())) {
            if claimed(&entry.file_name().to_string_lossy(), tokens, true) {
                return true;
            }
            if depth < 1 {
                stack.push((entry.path(), depth + 1));
            }
        }
    }
    false
}
/// How sure the scan is that a folder nothing claims is a leftover: more
/// the longer nothing changed in it, most when it is empty.
fn unclaimed_confidence(idle_days: u64, empty: bool) -> u8 {
    let age = (idle_days.saturating_sub(IDLE_DAYS) / 15).min(4) as u8 * 10;
    (30 + age + if empty { 25 } else { 0 }).min(95)
}
/// What a leftover holds and since when, for the person deciding about it.
fn contents_line(files: usize, names: &[String], idle_days: u64) -> String {
    match (files, names) {
        (0, _) => format!("Empty, and unchanged for {idle_days} days."),
        (1, [name, ..]) => format!("One file, {name}, unchanged for {idle_days} days."),
        (_, []) => format!("{files} files, unchanged for {idle_days} days."),
        (_, [one]) => format!("{files} files, such as {one}, unchanged for {idle_days} days."),
        (_, [some @ .., last]) => format!("{files} files, such as {} and {last}, unchanged for {idle_days} days.", some.join(", ")),
    }
}
/// Whether a folder nothing claims may be shown for review: a readable name
/// (not an id), and not one of Windows' own folders.
fn unclaimed_candidate(name: &str) -> bool {
    let folder = sys::norm(name);
    let id_like = name.starts_with('{')
        || (name.len() >= 16 && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-'));
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    !id_like && letters >= 2 && !WINDOWS_OWN.contains(&folder.as_str())
}
fn leftovers(tick: Tick) -> Scan {
    let keys = uninstall_keys();
    let list: Vec<_> = keys.iter().map(|(_, _, app)| app.clone()).collect();
    let active: Vec<_> = list
        .iter()
        .filter(|app| {
            let (_, uninstaller, icon) = installation_status(app);
            !orphan_folder_evidence(true, uninstaller, icon)
        })
        .cloned()
        .collect();
    let mut tokens = installed_tokens(&active);
    // Known apps first: their items carry ownership evidence, and the folder
    // scan below finds none of them a second time (`keep_first_of_each_id`).
    let entries = uninstall_entries();
    let elevated = crate::elevated_pipe::is_elevated(std::process::id());
    let mut out = registry_leftovers::vmware(&entries, elevated);
    out.extend(registry_leftovers::brave(&entries));
    tick(0.1);
    let (mut running, warning) = match live() {
        Ok(live) => {
            tokens.extend(live.tokens);
            (live.paths, None)
        }
        Err(warning) => (Vec::new(), Some(warning)),
    };
    if warning.is_some() {
        return Scan { items: out, warning };
    }

    let active_paths: Vec<_> = active.iter().flat_map(registered_paths).collect();
    // Folders a known app's finding already covers, with its evidence.
    let known: HashSet<String> = out
        .iter()
        .flat_map(|(_, target)| match target {
            Target::AppLeftover { folders, .. } => folders.clone(),
            _ => Vec::new(),
        })
        .map(|folder| folder.to_string_lossy().to_lowercase())
        .collect();
    tokens.extend(path_tokens());
    tokens.extend(ran_tokens(&ran_programs()));
    let save_roots = game_save_roots();
    running.extend(startup_and_path());
    tick(0.4);

    let roots: Vec<(PathBuf, bool)> = [
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
    ]
    .iter()
    .filter_map(|v| sys::env_dir(v).map(|dir| (dir, USER_DATA_ROOTS.contains(v))))
    .collect();

    let mut tasks = Vec::new();
    let mut total_folders = 0;
    for (root, user_data) in roots {
        if let Ok(entries) = std::fs::read_dir(&root) {
            let dirs: Vec<_> = entries
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .collect();
            total_folders += dirs.len();
            tasks.push((root, user_data, dirs));
        }
    }

    let progress_counter = std::sync::atomic::AtomicUsize::new(0);
    let total_tasks = total_folders.max(1);

    let per_thread_findings = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for (_root, user_data, dirs) in tasks {
            let tokens = &tokens;
            let running = &running;
            let list = &list;
            let active_paths = &active_paths;
            let save_roots = &save_roots;
            let known = &known;
            let progress_counter = &progress_counter;
            let handle = s.spawn(move || {
                let mut findings = Vec::new();
                for entry in dirs {
                    let done = progress_counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if done.is_multiple_of(3) || done == total_tasks {
                        tick(0.4 + 0.55 * (done as f32 / total_tasks as f32));
                    }
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let folder = sys::norm(&name);
                    if folder.len() < 2
                        || sys::protected_name(&name)
                        || sys::system_path(&path.to_string_lossy())
                        || known.contains(&path.to_string_lossy().to_lowercase())
                    {
                        continue;
                    }
                    // Fast reject: Common shared folders no single app owns.
                    const SHARED: &[&str] = &[
                        "temp", "cache", "packages", "programs", "common", "data", "logs", "crashpad",
                        "cef", "local", "roaming",
                    ];
                    if SHARED.contains(&folder.as_str()) {
                        continue;
                    }
                    // Proof of uninstallation: a registered installation whose uninstaller is gone. In AppData and ProgramData, where the record usually goes with the uninstall, a folder nothing on this PC claims is shown too, for review only (stricter below).
                    let owner = orphan_folder_owner(&path, list);
                    if owner.is_none() && !(user_data && unclaimed_candidate(&name)) {
                        continue;
                    }
                    // Fast reject: Still installed? Then it is not a leftover.
                    if claimed(&name, tokens, owner.is_none()) {
                        continue;
                    }
                    // Fast reject: Matches an active installed app location.
                    if active_paths
                        .iter()
                        .any(|installed| related_folder(&path, installed))
                    {
                        continue;
                    }
                    // Fast reject: A folder that was active recently (< 7 days) is still in use.
                    let idle = sys::newest_change(&path).map(sys::days_since).unwrap_or(0);
                    if idle < IDLE_DAYS {
                        continue;
                    }
                    // Deep inspection only on qualified candidates.
                    let (depth, mut budget) = if owner.is_some() { (2, 1500) } else { (6, 5000) };
                    let mut found = Contents::default();
                    let kept = contents_kept(&path, depth, &mut budget, &mut found);
                    let programs = found.programs;
                    // Saves in it, or where games keep saves (Ludusavi's manifest).
                    let saves = found.saves || save_roots.contains(&folder);
                    if kept
                        || (owner.is_some() && (!programs.is_empty() || saves))
                        || (!programs.is_empty() && in_use(&path, running))
                        || (saves && saves_in_use(&path, tokens))
                    {
                        continue;
                    }
                    // Single-pass stats gathering (size, file count, sample names).
                    let (size, files, names) = sys::folder_stats(&path, 20_000, 3);
                    let empty = files == 0;
                    let mut f = finding("leftovers", name.clone());
                    f.path = Some(path.to_string_lossy().into_owned());
                    f.size = Some(size);
                    f.detail = contents_line(files, &names, idle);
                    if let Some(owner) = owner {
                        f.app = Some(owner.name.clone());
                        f.evidence.push(format!("{} was installed here. Its uninstaller is gone, and no program is left in the folder.", owner.name));
                        f.review_reason = Some("A missing uninstaller does not prove that nobody wants the rest. Look inside first.".into());
                    } else {
                        f.evidence.push(
                            "Nothing on this PC goes by this name: no installed program, running or recently run app, service, Store app, shortcut, command-line tool or game.".into(),
                        );
                        f.confidence = Some(unclaimed_confidence(idle, empty));
                        if empty && directory_is_empty(&path) {
                            f.recommended = true;
                        } else if saves {
                            f.review_reason = Some("Games keep their saves here. Check that none of them is a game you still play.".into());
                        } else if !programs.is_empty() {
                            f.review_reason = Some("It has programs of its own. Check that none is a portable app you still start by hand.".into());
                        } else {
                            f.review_reason = Some("Found by its name only, and a program's folder can be named differently from the program. Look inside first.".into());
                        }
                    }
                    if !programs.is_empty() {
                        let more = if programs.len() > 3 { ", …" } else { "" };
                        f.evidence.push(format!(
                            "The programs in it ({}{more}) do not run, do not start with Windows, and have no shortcut or place on the PATH.",
                            programs[..programs.len().min(3)].join(", ")
                        ));
                    }
                    f.blocked = sys::needs_admin(&path).then_some(Blocked::Admin);
                    f.actions = vec!["recycle"];
                    findings.push((f, Target::Paths(vec![path])));
                }
                findings
            });
            handles.push(handle);
        }
        handles.into_iter().map(|h| h.join().unwrap_or_default()).collect::<Vec<_>>()
    });

    let mut seen = HashSet::new();
    for thread_findings in per_thread_findings {
        for (f, target) in thread_findings {
            if let Some(ref path_str) = f.path {
                if seen.insert(path_str.to_lowercase()) {
                    out.push((f, target));
                }
            } else {
                out.push((f, target));
            }
        }
    }
    tick(0.95);
    // Orphaned Uninstall keys: no uninstaller and no install folder.
    for (hive, key_name, app) in keys {
        if sys::protected_name(&app.name) || sys::protected_name(&app.publisher) {
            continue;
        }
        let (location_status, _, icon_status) = installation_status(&app);
        let has_location =
            location_status == sys::Presence::Present || icon_status == sys::Presence::Present;
        let has_uninstaller = app
            .uninstall
            .as_deref()
            .map(sys::program_status)
            .unwrap_or(sys::Presence::Unknown);
        if has_location
            || has_uninstaller != sys::Presence::Missing
            || installed_elsewhere(&app, &list)
        {
            continue;
        }
        // This is a dead record; Broken uninstalls offers Force Clean. Here, only the plain orphaned key with nothing on disk at all.
        if app.install_location.is_some() {
            continue;
        }
        let mut f = finding("leftovers", app.name.clone());
        f.detail = "An entry in Windows' list of apps, with no uninstaller and no folder.".into();
        f.path = Some(format!("{hive}\\{key_name}"));
        f.confidence = Some(60);
        f.blocked = machine_wide(hive);
        f.review_reason = Some("It never said where it was installed, so the entry alone does not prove that the app is gone.".into());
        f.actions = vec!["deleteKey"];
        out.push((
            f,
            Target::UninstallKey {
                hive,
                path: key_name,
                dirs: Vec::new(),
            },
        ));
    }
    Scan { items: out, warning: None }
}
// ─── 2. Broken uninstalls ────────────────────────────────────────────────────
fn broken() -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    let list = installed_list();
    for (hive, key_name, app) in uninstall_keys() {
        if sys::protected_name(&app.name) || sys::protected_name(&app.publisher) {
            continue;
        }
        let location = app.install_location.clone();
        let (location_status, uninstaller_status, icon_status) = installation_status(&app);
        let location_missing = location_status == sys::Presence::Missing;
        let uninstaller_missing = uninstaller_status == sys::Presence::Missing;
        if !broken_candidate(location_status, uninstaller_status, icon_status)
            || installed_elsewhere(&app, &list)
        {
            continue;
        }
        let dirs: Vec<PathBuf> = location
            .as_deref()
            .map(|location| PathBuf::from(sys::expand(location)))
            .filter(|p| p.is_dir())
            .into_iter()
            .collect();
        let mut f = finding("broken", app.name.clone());
        f.detail = format!(
            "Windows still lists it, but {}.",
            match (uninstaller_missing, location_missing) {
                (true, true) => "its uninstaller and its folder are gone",
                (true, false) => "its uninstaller is gone",
                _ => "its folder is gone",
            }
        );
        f.path = Some(format!("{hive}\\{key_name}"));
        f.confidence = Some(75);
        f.recommended = location_missing && uninstaller_missing;
        if location_status == sys::Presence::Unknown || uninstaller_status == sys::Presence::Unknown
        {
            f.review_reason = Some("MYLE could not check all it says about its installation.".into());
        } else if !f.recommended {
            f.review_reason = Some("Part of it is still there. Folders that are left stay, unless you choose otherwise.".into());
        }
        f.blocked = machine_wide(hive);
        f.actions = vec!["forceClean", "deleteKey"];
        out.push((
            f,
            Target::UninstallKey {
                hive,
                path: key_name,
                dirs,
            },
        ));
    }
    out
}
// ─── 3. Software redundant files (curated) ───────────────────────────────────
struct Rule {
    app: &'static str,
    /// Relative to %LOCALAPPDATA% (`L:`) or %APPDATA% (`R:`).
    rel: &'static str,
    what: &'static str,
    /// What it is good for, and what going costs.
    about: &'static str,
    /// Why somebody may want to keep it.
    careful: Option<&'static str>,
    exe: Option<&'static str>,
}
impl Rule {
    fn path(&self, local: Option<&Path>, roaming: Option<&Path>) -> Option<PathBuf> {
        let (root, rel) = self.rel.split_once(':')?;
        match root {
            "L" => local,
            "R" => roaming,
            _ => None,
        }
        .map(|base| base.join(rel))
    }
}
const REDUNDANT: &[Rule] = &[
    Rule {
        app: "Google Chrome",
        rel: r"L:Google\Chrome\User Data\Crashpad\reports",
        what: "crash reports",
        about: "What it wrote down when something went wrong.",
        careful: None,
        exe: Some("chrome.exe"),
    },
    Rule {
        app: "Google Chrome",
        rel: r"L:Google\Chrome\User Data\GrShaderCache",
        what: "shader cache",
        about: "Graphics it gets ready again while you browse.",
        careful: None,
        exe: Some("chrome.exe"),
    },
    Rule {
        app: "Brave",
        rel: r"L:BraveSoftware\Brave-Browser\User Data\Crashpad\reports",
        what: "crash reports",
        about: "What it wrote down when something went wrong.",
        careful: None,
        exe: Some("brave.exe"),
    },
    Rule {
        app: "Discord",
        rel: r"R:discord\Crashpads",
        what: "crash dumps",
        about: "What it wrote down when it crashed.",
        careful: None,
        exe: Some("Discord.exe"),
    },
    Rule {
        app: "Discord",
        rel: r"R:discord\logs",
        what: "logs",
        about: "Its own notes about what it did.",
        careful: None,
        exe: Some("Discord.exe"),
    },
    Rule {
        app: "Slack",
        rel: r"R:Slack\logs",
        what: "logs",
        about: "Its own notes about what it did.",
        careful: None,
        exe: Some("slack.exe"),
    },
    Rule {
        app: "Spotify",
        rel: r"L:Spotify\Storage",
        what: "media cache",
        about: "Songs and pictures it keeps, so they start sooner.",
        careful: Some("Songs you downloaded for listening without internet are in it too. Spotify has to download them again."),
        exe: Some("Spotify.exe"),
    },
    Rule {
        app: "Spotify",
        rel: r"L:Spotify\Browser\Crashpad",
        what: "crash dumps",
        about: "What it wrote down when it crashed.",
        careful: None,
        exe: Some("Spotify.exe"),
    },
    Rule {
        app: "Steam",
        rel: r"L:Steam\htmlcache",
        what: "web cache",
        about: "Pages of the shop and of the browser in games. Websites you signed in to there ask you again.",
        careful: None,
        exe: Some("steam.exe"),
    },
    Rule {
        app: "Zoom",
        rel: r"R:Zoom\logs",
        what: "logs",
        about: "Its own notes about what it did.",
        careful: None,
        exe: Some("Zoom.exe"),
    },
    Rule {
        app: "Adobe",
        rel: r"L:Adobe\CameraRaw\Cache",
        what: "Camera Raw cache",
        about: "Previews of your photos. They are made again when you open a photo.",
        careful: None,
        exe: None,
    },
    Rule {
        app: "Unity",
        rel: r"L:Unity\cache",
        what: "package cache",
        about: "Packages it downloaded. A project gets the ones it needs again.",
        careful: None,
        exe: None,
    },
    Rule {
        app: "pip",
        rel: r"L:pip\cache",
        what: "download cache",
        about: "Packages it downloaded. It gets the ones it needs again.",
        careful: None,
        exe: None,
    },
    Rule {
        app: "npm",
        rel: r"L:npm-cache\_cacache",
        what: "download cache",
        about: "Packages it downloaded. It gets the ones it needs again.",
        careful: None,
        exe: None,
    },
];
/// The program a cache folder of the list belongs to: its file, and its name.
pub(super) fn cache_owner(path: &Path) -> Option<(&'static str, &'static str)> {
    let rule = cache_rule(path)?;
    Some((rule.exe?, rule.app))
}
fn cache_rule(path: &Path) -> Option<&'static Rule> {
    let (local, roaming) = (sys::env_dir("LOCALAPPDATA"), sys::env_dir("APPDATA"));
    REDUNDANT.iter().find(|rule| rule.path(local.as_deref(), roaming.as_deref()).as_deref() == Some(path))
}
fn redundant() -> Vec<(Finding, Target)> {
    let local = sys::env_dir("LOCALAPPDATA");
    let roaming = sys::env_dir("APPDATA");
    let mut out = Vec::new();
    for rule in REDUNDANT {
        let Some(path) = rule.path(local.as_deref(), roaming.as_deref()) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        let size = sys::dir_size(&path, 50_000);
        if size < 1_000_000 {
            continue;
        }
        let mut f = finding("redundant", format!("{} {}", rule.app, rule.what));
        f.app = Some(rule.app.into());
        f.detail = rule.about.into();
        f.review_reason = rule.careful.map(Into::into);
        match rule.exe.map(sys::running_status).transpose() {
            Ok(running) => {
                f.recommended = rule.careful.is_none();
                f.blocked = running.filter(|&open| open).map(|_| Blocked::program(rule.app));
            }
            Err(_) => f.review_reason = Some(format!("MYLE could not check whether {} is open. Close it first.", rule.app)),
        }
        f.path = Some(path.to_string_lossy().into_owned());
        f.size = Some(size);
        f.confidence = Some(90);
        f.actions = vec!["recycle"];
        out.push((f, Target::Paths(vec![path])));
    }
    out
}
// ─── 4. Software hibernation ─────────────────────────────────────────────────
const APPROVED_RUN: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_FOLDER: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
fn startup_enabled(approved_hive: &str, name: &str) -> bool {
    match sys::open(approved_hive, APPROVED_RUN).and_then(|key| key.get_raw_value(name).ok()) {
        Some(value) => value.bytes.first().map(|b| b % 2 == 0).unwrap_or(true),
        None => true,
    }
}
fn hibernation(tick: Tick) -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    for hive in ["HKLM", "HKCU"] {
        let Some(key) = sys::open(hive, RUN) else {
            continue;
        };
        for name in value_names(&key) {
            let command = sys::string(&key, &name).unwrap_or_default();
            let program = sys::program_of(&command).unwrap_or_default();
            if sys::protected_name(&name)
                || sys::protected_name(&program)
                || sys::system_path(&program)
            {
                continue;
            }
            let enabled = startup_enabled(hive, &name);
            let mut f = finding("hibernation", name.clone());
            f.evidence.push(format!("Command: {command}"));
            f.evidence.push(if hive == "HKLM" { "It starts for everyone who uses this PC." } else { "It starts for you only." }.into());
            f.blocked = machine_wide(hive);
            f.path = Some(program);
            f.enabled = Some(enabled);
            f.flags = vec!["Startup".into()];
            f.actions = if enabled {
                vec!["disable"]
            } else {
                vec!["enable"]
            };
            out.push((
                f,
                Target::Startup {
                    hive,
                    approved: APPROVED_RUN.into(),
                    name,
                },
            ));
        }
    }
    tick(0.15);
    // The Startup folder (shortcuts), approved the same way.
    if let Some(roaming) = sys::env_dir("APPDATA") {
        let folder = roaming.join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.eq_ignore_ascii_case("desktop.ini") || sys::protected_name(&name) {
                    continue;
                }
                let enabled = match sys::open("HKCU", APPROVED_FOLDER)
                    .and_then(|k| k.get_raw_value(&name).ok())
                {
                    Some(v) => v.bytes.first().map(|b| b % 2 == 0).unwrap_or(true),
                    None => true,
                };
                let mut f = finding("hibernation", name.trim_end_matches(".lnk").to_string());
                f.evidence.push("A shortcut in your Startup folder.".into());
                f.path = Some(entry.path().to_string_lossy().into_owned());
                f.enabled = Some(enabled);
                f.flags = vec!["Startup folder".into()];
                f.actions = if enabled {
                    vec!["disable"]
                } else {
                    vec!["enable"]
                };
                out.push((
                    f,
                    Target::Startup {
                        hive: "HKCU",
                        approved: APPROVED_FOLDER.into(),
                        name,
                    },
                ));
            }
        }
    }
    tick(0.25);
    // Busy third-party background processes (information: CPU and memory).
    if let Ok(text) = sys::powershell(
        "Get-Process | Where-Object { $_.Path -and $_.MainWindowHandle -eq 0 } | Sort-Object WorkingSet64 -Descending | Select-Object -First 40 Name,Path,CPU,WorkingSet64 | ConvertTo-Json -Compress",
    ) {
        // One program often runs as several processes (browsers, Electron apps): one finding per program, its processes added up.
        let mut programs: Vec<(String, String, u64, f64, usize)> = Vec::new();
        for item in sys::json_list(&text) {
            let path = item["Path"].as_str().unwrap_or_default().to_string();
            let name = item["Name"].as_str().unwrap_or_default().to_string();
            if sys::system_path(&path) || sys::protected_name(&path) || sys::protected_name(&name) {
                continue;
            }
            let ram = item["WorkingSet64"].as_u64().unwrap_or(0);
            let cpu = item["CPU"].as_f64().unwrap_or(0.0);
            match programs.iter_mut().find(|known| known.1.eq_ignore_ascii_case(&path)) {
                Some(known) => {
                    known.2 += ram;
                    known.3 += cpu;
                    known.4 += 1;
                }
                None => programs.push((name, path, ram, cpu, 1)),
            }
        }
        for (name, path, ram, cpu, count) in programs.into_iter().take(12) {
            let mut f = finding("hibernation", name);
            f.detail = format!(
                "{} the processor for {} so far.",
                if count > 1 { format!("{count} processes, which kept") } else { "Kept".into() },
                if cpu < 90.0 { format!("{cpu:.0} seconds") } else { format!("{:.0} minutes", cpu / 60.0) }
            );
            f.path = Some(path);
            f.size = Some(ram);
            f.flags = vec!["Process".into()];
            out.push((f, Target::Info));
        }
    }
    tick(0.6);
    // Third-party automatic services that are running now.
    if let Ok(text) = sys::powershell(
        "Get-CimInstance Win32_Service | Where-Object { $_.StartMode -eq 'Auto' -and $_.State -eq 'Running' } | Select-Object Name,DisplayName,PathName | ConvertTo-Json -Compress",
    ) {
        for item in sys::json_list(&text) {
            let name = item["Name"].as_str().unwrap_or_default().to_string();
            let display = item["DisplayName"].as_str().unwrap_or(&name).to_string();
            let path = item["PathName"].as_str().unwrap_or_default();
            let program = sys::program_of(path).unwrap_or_default();
            if name.is_empty()
                || sys::protected_name(&display)
                || sys::protected_name(&name)
                || sys::system_path(&program)
                || program.is_empty()
            {
                continue;
            }
            let mut f = finding("hibernation", display);
            f.evidence.push(format!("Service: {name}"));
            f.path = Some(program);
            f.enabled = Some(true);
            f.flags = vec!["Service".into(), "Auto".into()];
            f.confidence = Some(60);
            f.actions = vec!["manual"];
            out.push((f, Target::Service { name, start: 2 }));
        }
    }
    out
}
// ─── 5. Software permissions ─────────────────────────────────────────────────
const CONSENT: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
fn permissions() -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    let names = app_names();
    let caps = [
        ("webcam", "Camera"),
        ("microphone", "Microphone"),
        ("location", "Location"),
    ];
    for (cap, label) in caps {
        for scope in ["", r"\NonPackaged"] {
            let base = format!("{CONSENT}\\{cap}{scope}");
            let Some(root) = sys::open("HKCU", &base) else {
                continue;
            };
            for app in sys::subkeys(&root) {
                if app == "NonPackaged" {
                    continue;
                }
                let path = format!("{base}\\{app}");
                let Some(key) = sys::open("HKCU", &path) else {
                    continue;
                };
                let value = sys::string(&key, "Value").unwrap_or_default();
                if value != "Allow" && value != "Deny" {
                    continue;
                }
                let name = friendly_app(&app, &names);
                if sys::protected_name(&name) || sys::protected_name(&app) {
                    continue;
                }
                let mut f = finding("permissions", name);
                f.path = Some(if app.contains('#') {
                    app.replace('#', "\\")
                } else {
                    app
                });
                f.enabled = Some(value == "Allow");
                f.flags = vec![label.into()];
                f.actions = if value == "Allow" {
                    vec!["revoke"]
                } else {
                    vec!["allow"]
                };
                out.push((f, Target::Consent { path }));
            }
        }
    }
    // Background apps (packaged), on by default; off is reversible.
    let bg = r"SOFTWARE\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications";
    if let Some(root) = sys::open("HKCU", bg) {
        for app in sys::subkeys(&root) {
            let path = format!("{bg}\\{app}");
            let Some(key) = sys::open("HKCU", &path) else {
                continue;
            };
            let disabled = sys::dword(&key, "Disabled").unwrap_or(0) == 1;
            let name = friendly_app(&app, &names);
            if sys::protected_name(&name) || sys::protected_name(&app) {
                continue;
            }
            let mut f = finding("permissions", name);
            f.path = Some(app);
            f.enabled = Some(!disabled);
            f.flags = vec!["Background".into()];
            f.actions = if disabled {
                vec!["allow"]
            } else {
                vec!["revoke"]
            };
            out.push((f, Target::Background { path }));
        }
    }
    out
}
/// A consent-store app id into something readable: `Microsoft.Foo_8wek…` →
/// `Microsoft.Foo`; a packaged family name kept as is; a path's file name.
fn pretty_app(app: &str) -> String {
    if app.contains('#') {
        // NonPackaged keys use `C:#Program Files#App#app.exe`.
        return app
            .replace('#', "\\")
            .rsplit('\\')
            .next()
            .unwrap_or(app)
            .to_string();
    }
    app.split('_').next().unwrap_or(app).to_string()
}
fn app_names() -> HashMap<String, String> {
    let mut names = HashMap::new();
    // Windows resolves localized resource names here, including numeric package publishers. Never execute an app to identify it.
    if let Ok(text) = sys::powershell(
        "$shell = New-Object -ComObject Shell.Application; @($shell.NameSpace('shell:AppsFolder').Items() | ForEach-Object { [pscustomobject]@{ id = $_.Path; name = $_.Name } }) | ConvertTo-Json -Compress",
    ) {
        for item in sys::json_list(&text) {
            if let (Some(id), Some(name)) = (item["id"].as_str(), item["name"].as_str())
                && !name.trim().is_empty()
            {
                names.insert(
                    id.split('!').next().unwrap_or(id).to_lowercase(),
                    name.to_string(),
                );
            }
        }
    }
    let list = installed_list();
    let mut desktop = HashSet::new();
    for app in &list {
        for command in [&app.uninstall, &app.display_icon].into_iter().flatten() {
            if let Some(exe) = sys::program_of(command) {
                names.insert(exe.to_lowercase(), app.name.clone());
            }
        }
    }
    for cap in ["webcam", "microphone", "location"] {
        if let Some(root) = sys::open("HKCU", &format!("{CONSENT}\\{cap}\\NonPackaged")) {
            for app in sys::subkeys(&root) {
                desktop.insert(app.replace('#', "\\"));
            }
        }
    }
    if !desktop.is_empty() {
        let paths = desktop
            .iter()
            .map(|p| crate::apps::process::ps_quote(p))
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            "@({paths}) | ForEach-Object {{ $p = $_; $v = (Get-Item -LiteralPath $p -ErrorAction SilentlyContinue).VersionInfo; $n = $v.FileDescription; if (-not $n) {{ $n = $v.ProductName }}; if ($n) {{ [pscustomobject]@{{ id = $p; name = $n }} }} }} | ConvertTo-Json -Compress"
        );
        if let Ok(text) = sys::powershell(&script) {
            for item in sys::json_list(&text) {
                if let (Some(id), Some(name)) = (item["id"].as_str(), item["name"].as_str()) {
                    names
                        .entry(id.to_lowercase())
                        .or_insert_with(|| name.to_string());
                }
            }
        }
    }
    names
}
fn friendly_app(app: &str, names: &HashMap<String, String>) -> String {
    let id = app.replace('#', "\\");
    let key = id.split('!').next().unwrap_or(&id).to_lowercase();
    if let Some(name) = names.get(&key) {
        return name.clone();
    }
    let raw = if id.contains(['\\', '/']) {
        id.clone()
    } else {
        pretty_app(&id)
    };
    let raw = raw
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(&raw)
        .trim_end_matches(".exe");
    if raw.starts_with('{')
        || !raw.chars().any(char::is_alphabetic)
        || raw.len() >= 8 && raw.chars().all(|c| c.is_ascii_hexdigit())
    {
        return "Unidentified app".into();
    }
    let product = raw
        .rsplit('.')
        .find(|part| part.chars().any(char::is_alphabetic))
        .unwrap_or(raw);
    if product == "WhatsAppDesktop" {
        return "WhatsApp Desktop".into();
    }
    let mut readable = String::new();
    let mut lower = false;
    for c in product.chars() {
        if c.is_uppercase() && lower {
            readable.push(' ');
        }
        readable.push(if c == '-' { ' ' } else { c });
        lower = c.is_lowercase();
    }
    readable
}
// ─── 6. Disturbing notifications ─────────────────────────────────────────────
const NOTIFY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Notifications\Settings";
fn notifications(tick: Tick) -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    let names = app_names();
    if let Some(root) = sys::open("HKCU", NOTIFY) {
        for app in sys::subkeys(&root) {
            let path = format!("{NOTIFY}\\{app}");
            let Some(key) = sys::open("HKCU", &path) else {
                continue;
            };
            let enabled = sys::dword(&key, "Enabled").unwrap_or(1) == 1;
            let name = friendly_app(&app, &names);
            if sys::protected_name(&name) || sys::protected_name(&app) {
                continue;
            }
            let mut f = finding("notifications", name);
            f.evidence.push(format!("Windows knows it as {app}."));
            f.enabled = Some(enabled);
            f.flags = vec!["Windows".into()];
            f.actions = if enabled {
                vec!["mute"]
            } else {
                vec!["unmute"]
            };
            out.push((f, Target::Notify { path }));
        }
    }
    // Browser site push permissions.
    tick(0.3);
    out.extend(chrome_sites("chrome.exe", r"Google\Chrome\User Data"));
    tick(0.5);
    out.extend(chrome_sites("msedge.exe", r"Microsoft\Edge\User Data"));
    tick(0.7);
    out.extend(chrome_sites(
        "brave.exe",
        r"BraveSoftware\Brave-Browser\User Data",
    ));
    out.extend(firefox_sites());
    out
}
fn chrome_profiles(user_data: &Path) -> Vec<PathBuf> {
    let mut profiles = vec![user_data.join("Default")];
    if let Ok(entries) = std::fs::read_dir(user_data) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("Profile ") {
                profiles.push(entry.path());
            }
        }
    }
    profiles
        .into_iter()
        .filter(|p| p.join("Preferences").is_file())
        .collect()
}
/// A website as people write it: `https://www.example.com:443` is `example.com`.
fn site_name(address: &str) -> String {
    let host = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = host.trim_end_matches('/').trim_end_matches(":443").trim_end_matches(":80");
    host.strip_prefix("www.").unwrap_or(host).to_string()
}
fn chrome_sites(exe: &'static str, rel: &str) -> Vec<(Finding, Target)> {
    let Some(local) = sys::env_dir("LOCALAPPDATA") else {
        return Vec::new();
    };
    let user_data = local.join(rel);
    let mut out = Vec::new();
    for profile in chrome_profiles(&user_data) {
        let prefs = profile.join("Preferences");
        let Ok(text) = std::fs::read_to_string(&prefs) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(sites) = json
            .pointer("/profile/content_settings/exceptions/notifications")
            .and_then(|v| v.as_object())
        else {
            continue;
        };
        for (key, entry) in sites {
            if entry.get("setting").and_then(|s| s.as_i64()) != Some(1) {
                continue; // 1 = allow.
            }
            let site = key.split(',').next().unwrap_or(key);
            let mut f = finding("notifications", site_name(site));
            let browser = browser_name(exe);
            f.app = Some(browser.into());
            f.detail = match profile.file_name().and_then(|name| name.to_str()) {
                Some("Default") | None => browser.into(),
                Some(name) => format!("{browser}, {name}"),
            };
            f.flags = vec!["Website".into()];
            f.blocked = sys::running(exe).then(|| Blocked::program(browser));
            f.actions = vec!["block"];
            out.push((
                f,
                Target::ChromeSite {
                    exe,
                    prefs: prefs.clone(),
                    key: key.clone(),
                },
            ));
        }
    }
    out
}
fn firefox_sites() -> Vec<(Finding, Target)> {
    let Some(roaming) = sys::env_dir("APPDATA") else {
        return Vec::new();
    };
    let profiles = roaming.join(r"Mozilla\Firefox\Profiles");
    let Ok(entries) = std::fs::read_dir(&profiles) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let db = entry.path().join("permissions.sqlite");
        if !db.is_file() {
            continue;
        }
        // permissions.sqlite is a locked binary; counting needs the browser's own tools. Offer a single switch to block new requests via user.js.
        let mut f = finding("notifications", "New websites in Firefox");
        f.app = Some("Firefox".into());
        f.detail = "Blocks their requests from now on. Websites you already allowed stay.".into();
        f.path = Some(entry.path().to_string_lossy().into_owned());
        f.flags = vec!["Website".into()];
        f.blocked = sys::running("firefox.exe").then(|| Blocked::program("Firefox"));
        f.actions = vec!["block"];
        out.push((
            f,
            Target::FirefoxNotify {
                exe: "firefox.exe",
                user_js: entry.path().join("user.js"),
            },
        ));
    }
    out
}
// ─── 7. Installation files ───────────────────────────────────────────────────
fn is_installer(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower.ends_with(".msi") || lower.ends_with(".msix") || lower.ends_with(".appx") {
        return true;
    }
    if lower.ends_with(".exe") {
        const WORDS: &[&str] = &[
            "setup",
            "install",
            "installer",
            "update",
            "-x64",
            "_x64",
            "-amd64",
            "_amd64",
            "-win64",
            "websetup",
            "vc_redist",
            "redist",
        ];
        return WORDS.iter().any(|w| lower.contains(w));
    }
    false
}
fn temp_folders() -> impl Iterator<Item = PathBuf> {
    [
        sys::env_dir("TEMP"),
        sys::env_dir("LOCALAPPDATA").map(|path| path.join("Temp")),
    ]
    .into_iter()
    .flatten()
}

fn old_installer(path: &Path, meta: &fs::Metadata) -> bool {
    meta.is_file()
        && meta.len() >= 1_000_000
        && meta.modified().is_ok_and(|time| sys::days_since(time) >= 7)
        && path.file_name().and_then(|name| name.to_str()).is_some_and(is_installer)
}

fn directory_is_empty(path: &Path) -> bool {
    fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none())
}

/// Recheck the live path at the point Windows is about to recycle it.
pub(super) fn safe_to_recycle(module: &str, path: &Path) -> bool {
    recycle_check(module, path).is_ok()
}

/// Whether Scan & clean may move `path` now, and if not, why it stays. Run
/// before the move and again inside it, right before Windows moves the item.
/// `owned` is a known app's folder whose proof was just checked.
pub(super) fn recycle_check(module: &str, path: &Path) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM};
    let local_drive = matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
    if !local_drive
        || !path.is_absolute()
        || sys::system_path(&path.to_string_lossy())
        || path.components().any(|part| part == Component::ParentDir)
    {
        return Err("It is not a plain folder or file on this PC's drives, so it stays.".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|_| crate::disk_analyzer::delete::GONE.to_string())?;
    if meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_SYSTEM) != 0
        || !path.ancestors().skip(1).all(|parent| {
            fs::symlink_metadata(parent)
                .is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
        })
    {
        return Err("It is a link, a system item or behind a link, so it stays.".into());
    }
    match module {
        "leftovers" if meta.is_dir() && directory_is_empty(path) => Ok(()),
        "leftovers" => Err("It is no longer empty: something wrote to it after the scan, so it stays.".into()),
        "installers" if temp_folders().any(|parent| path.parent() == Some(parent.as_path())) && old_installer(path, &meta) => Ok(()),
        "installers" => Err("It changed after the scan, so it stays.".into()),
        "redundant" => {
            let rule = cache_rule(path).filter(|_| meta.is_dir()).ok_or("It is not one of the known cache folders, so it stays.")?;
            if let Some(careful) = rule.careful {
                return Err(careful.into());
            }
            match rule.exe.map(sys::running_status) {
                None | Some(Ok(false)) => Ok(()),
                Some(Ok(true)) => Err(Blocked::program(rule.app).reason()),
                Some(Err(_)) => Err(format!("MYLE could not check whether {} is running, so its {} stays.", rule.app, rule.what)),
            }
        }
        "owned" => Ok(()),
        _ => Err("Not offered for automatic cleanup.".into()),
    }
}

/// An Uninstall entry right before it is removed.
pub(super) enum EntryNow {
    /// Still broken: what the scan found.
    Broken,
    Gone,
    /// Its program, folder or icon is back: kept, with the reason.
    Back(String),
}

pub(super) fn entry_now(hive: &str, path: &str) -> Result<EntryNow, String> {
    use winreg::enums::{KEY_READ, KEY_WOW64_64KEY};
    let key = match sys::root(hive).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
        Ok(key) => key,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(EntryNow::Gone),
        Err(error) => return Err(format!("MYLE could not read {hive}\\{path} again: {error}")),
    };
    let app = Installed {
        name: sys::string(&key, "DisplayName").unwrap_or_default(),
        install_location: sys::string(&key, "InstallLocation"),
        uninstall: sys::string(&key, "UninstallString").or_else(|| sys::string(&key, "QuietUninstallString")),
        publisher: sys::string(&key, "Publisher").unwrap_or_default(),
        display_icon: sys::string(&key, "DisplayIcon"),
    };
    let (location, uninstaller, icon) = installation_status(&app);
    Ok(if [location, uninstaller, icon].contains(&sys::Presence::Present) {
        EntryNow::Back(format!(
            "{} has its uninstaller, folder or icon on disk again: it was reinstalled or repaired after the scan. The entry stays.",
            if app.name.is_empty() { "The app" } else { app.name.as_str() }
        ))
    } else {
        EntryNow::Broken
    })
}

fn installers() -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    // Give Downloads precedence if Windows points Temp to the same folder.
    let dirs = crate::cleaner::downloads::downloads_folder()
        .ok()
        .into_iter()
        .map(|path| (path, true))
        .chain(temp_folders().map(|path| (path, false)));
    for (dir, downloads) in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten().take(5000) {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            // Older than 7 days, like the Downloads rule.
            if !old_installer(&path, &meta) || !seen.insert(path.to_string_lossy().to_lowercase()) {
                continue;
            }
            let mut f = finding("installers", entry.file_name().to_string_lossy().into_owned());
            let age = meta.modified().map(sys::days_since).unwrap_or_default();
            f.detail = format!("In {}, {age} days old.", if downloads { "Downloads" } else { "the temporary files" });
            if downloads {
                f.flags.push("Downloads".into());
                f.review_reason = Some("You downloaded it yourself. Keep it if you may need it again.".into());
            }
            f.path = Some(path.to_string_lossy().into_owned());
            f.size = Some(meta.len());
            f.confidence = Some(85);
            f.recommended = !downloads;
            f.actions = vec!["recycle"];
            out.push((f, Target::Paths(vec![path])));
        }
    }
    out
}
// ─── 8. Suspicious software & extensions ─────────────────────────────────────
fn suspicious(tick: Tick) -> Vec<(Finding, Target)> {
    let mut out = Vec::new();
    out.extend(browser_extensions("Google Chrome", r"Google\Chrome\User Data"));
    tick(0.1);
    out.extend(browser_extensions("Microsoft Edge", r"Microsoft\Edge\User Data"));
    tick(0.2);
    out.extend(browser_extensions(
        "Brave",
        r"BraveSoftware\Brave-Browser\User Data",
    ));
    tick(0.35);
    out.extend(suspicious_startup());
    tick(0.6);
    out.extend(suspicious_tasks());
    out
}
fn browser_extensions(browser: &'static str, rel: &str) -> Vec<(Finding, Target)> {
    let Some(local) = sys::env_dir("LOCALAPPDATA") else {
        return Vec::new();
    };
    let user_data = local.join(rel);
    let mut out = Vec::new();
    for profile in chrome_profiles(&user_data) {
        let prefs = profile.join("Preferences");
        let Ok(text) = std::fs::read_to_string(&prefs) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(exts) = json
            .pointer("/extensions/settings")
            .and_then(|v| v.as_object())
        else {
            continue;
        };
        for (ext_id, data) in exts {
            // location: 1 internal (store), 4 external reg, 5 command line / unpacked, 10 component. Store-installed and components are fine.
            let location = data.get("location").and_then(|l| l.as_i64()).unwrap_or(0);
            let from_store = data
                .get("from_webstore")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            let name = data
                .pointer("/manifest/name")
                .and_then(|n| n.as_str())
                .unwrap_or("Unknown extension")
                .to_string();
            if name.starts_with("__MSG") || data.get("manifest").is_none() {
                continue;
            }
            let mut flags = Vec::new();
            if matches!(location, 5) {
                flags.push("loaded from a folder");
            }
            if matches!(location, 4) {
                flags.push("added by another program");
            }
            if data
                .get("was_installed_by_default")
                .and_then(|b| b.as_bool())
                == Some(false)
                && !from_store
                && !matches!(location, 10)
            {
                flags.push("not from the Web Store");
            }
            if flags.is_empty() {
                continue;
            }
            let mut f = finding("suspicious", name);
            f.app = Some(browser.into());
            f.detail = format!("In {browser}: {}.", flags.join(", "));
            f.evidence.push(format!(
                "Extension {ext_id}, in the profile {} of {browser}.",
                profile.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ));
            f.flags = vec!["Extension".into()];
            f.confidence = Some(50);
            // Never auto-removed: show it, and open the extensions page to act.
            let exe = match browser {
                "Microsoft Edge" => "msedge.exe",
                "Brave" => "brave.exe",
                _ => "chrome.exe",
            };
            f.actions = vec!["open"];
            out.push((
                f,
                Target::Open {
                    exe: exe.into(),
                    url: format!("{}extensions/", scheme(browser)),
                },
            ));
        }
    }
    out
}
fn scheme(browser: &str) -> &'static str {
    match browser {
        "Microsoft Edge" => "edge://",
        "Brave" => "brave://",
        _ => "chrome://",
    }
}
fn suspicious_startup() -> Vec<(Finding, Target)> {
    let mut programs = Vec::new();
    for hive in ["HKLM", "HKCU"] {
        if let Some(key) = sys::open(hive, RUN) {
            for name in value_names(&key) {
                if let Some(program) = sys::string(&key, &name).and_then(|c| sys::program_of(&c))
                    && Path::new(&program).is_file()
                    && !sys::system_path(&program)
                    && !sys::protected_name(&program)
                {
                    programs.push((hive, name, program));
                }
            }
        }
    }
    let paths: Vec<String> = programs.iter().map(|(_, _, p)| p.clone()).collect();
    let sigs = sys::signatures(&paths);
    let mut out = Vec::new();
    for (hive, name, program) in programs {
        let sig = sigs
            .get(&program.to_lowercase())
            .cloned()
            .unwrap_or_default();
        if sig.signed {
            continue;
        }
        let mut f = finding("suspicious", name.clone());
        f.detail = if sig.signer.is_empty() {
            "It starts with Windows, and nobody signed it.".into()
        } else {
            format!("It starts with Windows, and its signature ({}) is not valid.", sig.signer)
        };
        f.blocked = machine_wide(hive);
        f.path = Some(program);
        f.enabled = Some(startup_enabled(hive, &name));
        f.flags = vec!["Startup".into(), "Unsigned".into()];
        f.confidence = Some(45);
        f.actions = vec![if f.enabled == Some(true) { "disable" } else { "enable" }];
        out.push((
            f,
            Target::Startup {
                hive,
                approved: APPROVED_RUN.into(),
                name,
            },
        ));
    }
    out
}
fn suspicious_tasks() -> Vec<(Finding, Target)> {
    let script = "Get-ScheduledTask | Where-Object { $_.State -ne 'Disabled' -and $_.Principal.RunLevel -ne $null } | ForEach-Object { $a = $_.Actions | Where-Object { $_.Execute }; if ($a) { [pscustomobject]@{ name = $_.TaskPath + $_.TaskName; exe = $a[0].Execute } } } | ConvertTo-Json -Compress";
    let Ok(text) = sys::powershell(script) else {
        return Vec::new();
    };
    let items = sys::json_list(&text);
    let mut resolved: Vec<(String, String)> = Vec::new();
    for item in items {
        let name = item["name"].as_str().unwrap_or_default().to_string();
        let raw = item["exe"].as_str().unwrap_or_default();
        let exe = sys::expand(raw.trim_matches('"'));
        if name.is_empty() || exe.is_empty() {
            continue;
        }
        // Microsoft's own tasks live under \Microsoft\; skip them and system exes.
        if name.starts_with(r"\Microsoft\") || sys::system_path(&exe) || sys::protected_name(&exe) {
            continue;
        }
        if Path::new(&exe).is_file() {
            resolved.push((name, exe));
        }
    }
    let paths: Vec<String> = resolved.iter().map(|(_, e)| e.clone()).collect();
    let sigs = sys::signatures(&paths);
    let mut out = Vec::new();
    for (name, exe) in resolved {
        let sig = sigs.get(&exe.to_lowercase()).cloned().unwrap_or_default();
        if sig.signed {
            continue;
        }
        let mut f = finding("suspicious", name.trim_start_matches('\\').to_string());
        f.detail = "Windows runs it on a schedule, and nobody signed it.".into();
        f.path = Some(exe);
        f.enabled = Some(true);
        f.flags = vec!["Scheduled task".into(), "Unsigned".into()];
        f.confidence = Some(45);
        f.actions = vec!["disable"];
        out.push((f, Target::Task { name }));
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_leftover_check_rejects_a_folder_that_gains_a_file() {
        let folder = std::env::temp_dir().join(format!("myle-empty-{}", Uuid::new_v4()));
        fs::create_dir(&folder).unwrap();
        let was_empty = safe_to_recycle("leftovers", &folder);
        let file = folder.join("new.txt");
        fs::write(&file, b"saved after scan").unwrap();
        let still_eligible = safe_to_recycle("leftovers", &folder);
        fs::remove_file(file).unwrap();
        fs::remove_dir(folder).unwrap();
        assert!(was_empty);
        assert!(!still_eligible);
    }

    #[test]
    fn unreadable_live_inventory_is_never_an_empty_installed_set() {
        assert!(parse_live("PowerShell error").is_err());
        assert!(parse_live(r#"{"names":[]}"#).is_err());
        let inventory = parse_live(r#"{"names":["Brave Browser",null],"paths":["C:\\Apps\\Brave\\brave.exe",null]}"#).unwrap();
        assert!(inventory.tokens.contains("brave"));
        assert_eq!(inventory.paths, [r"c:\apps\brave\brave.exe"]);
    }
    #[test]
    fn installers_are_told_from_ordinary_exes() {
        assert!(is_installer("npp.8.5.Installer.x64.exe"));
        assert!(is_installer("python-3.12.0-amd64.exe"));
        assert!(is_installer("package.msi"));
        assert!(!is_installer("game.exe"));
        assert!(!is_installer("notes.txt"));
    }
    #[test]
    fn app_ids_become_readable() {
        assert_eq!(
            pretty_app("Microsoft.WindowsStore_8wekyb3d8bbwe"),
            "Microsoft.WindowsStore"
        );
        assert_eq!(pretty_app(r"C:#Program Files#Foo#foo.exe"), "foo.exe");
    }
    #[test]
    fn existing_installation_evidence_prevents_false_broken_entries() {
        assert!(!broken_candidate(
            sys::Presence::Present,
            sys::Presence::Missing,
            sys::Presence::Unknown
        ));
        assert!(!broken_candidate(
            sys::Presence::Missing,
            sys::Presence::Present,
            sys::Presence::Unknown
        ));
        assert!(!broken_candidate(
            sys::Presence::Missing,
            sys::Presence::Missing,
            sys::Presence::Present
        ));
        assert!(!broken_candidate(
            sys::Presence::Unknown,
            sys::Presence::Unknown,
            sys::Presence::Unknown
        ));
        assert!(broken_candidate(
            sys::Presence::Missing,
            sys::Presence::Missing,
            sys::Presence::Unknown
        ));
    }
    #[test]
    fn registry_product_names_match_vendor_and_portable_folder_names() {
        let fixture = crate::test_dirs::TestKey::new("health-scan");
        let root_path = fixture.path();
        let registry = sys::root("HKCU");
        for (key_name, display, folder) in [
            (
                "Java",
                "Java 8 Update 451",
                r"C:\Program Files (x86)\Java\jre1.8",
            ),
            (
                "Alienware",
                "Alienware Command Center",
                r"C:\Program Files\Alienware\Command Center",
            ),
            ("MO2", "Mod Organizer 2", r"C:\Tools\ModOrganizer"),
            ("Loot", "LOOT", r"C:\Tools\LOOT"),
        ] {
            let (key, _) = registry
                .create_subkey(format!("{root_path}\\WOW6432Node\\{key_name}"))
                .unwrap();
            key.set_value("DisplayName", &display).unwrap();
            key.set_value("InstallLocation", &folder).unwrap();
        }
        let fixture_root = format!("{root_path}\\WOW6432Node");
        let records = uninstall_keys_at(&[("HKCU", &fixture_root)]);
        assert_eq!(records.len(), 4);
        assert!(
            records
                .iter()
                .all(|(_, path, _)| path.starts_with(&fixture_root))
        );
        let tokens = installed_tokens(
            &records
                .into_iter()
                .map(|(_, _, app)| app)
                .collect::<Vec<_>>(),
        );
        for folder in ["Java", "Alienware", "ModOrganizer", "LOOT"] {
            let folder = sys::norm(folder);
            assert!(
                tokens
                    .iter()
                    .any(|t| folder.contains(t) || t.contains(&folder)),
                "{folder} missing from installed inventory"
            );
        }
    }
    #[test]
    fn permission_names_resolve_packages_and_desktop_paths_without_showing_ids() {
        let names = std::collections::HashMap::from([(
            "5319275a.whatsappdesktop_cv1g1gvanyjgm".into(),
            "WhatsApp".into(),
        )]);
        assert_eq!(
            friendly_app("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", &names),
            "WhatsApp"
        );
        assert_eq!(
            friendly_app(r"C:#Program Files#Discord#Discord.exe", &names),
            "Discord"
        );
        assert_eq!(
            friendly_app("{019AD101-4321-4567-89AB-112233445566}", &names),
            "Unidentified app"
        );
        assert_eq!(
            friendly_app(
                "5319275A.WhatsAppDesktop_cv1g1gvanyjgm",
                &Default::default()
            ),
            "WhatsApp Desktop"
        );
    }
    #[test]
    fn registered_paths_protect_vendor_folders_and_their_children() {
        assert!(related_folder(
            Path::new(r"C:\Program Files\Vendor"),
            Path::new(r"C:\Program Files\Vendor\App")
        ));
        assert!(related_folder(
            Path::new(r"C:\Program Files\Vendor\App\Data"),
            Path::new(r"c:\program files\vendor\app")
        ));
        assert!(!related_folder(
            Path::new(r"C:\Program Files\Vendor2"),
            Path::new(r"C:\Program Files\Vendor")
        ));
    }
    #[test]
    fn existing_icon_and_portable_executables_are_installation_evidence() {
        let dir =
            std::env::temp_dir().join(format!("myle-health-evidence-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("App icon.ico"), b"fixture").unwrap();
        let mut app = Installed {
            name: "Fixture".into(),
            install_location: Some(dir.join("missing").to_string_lossy().into_owned()),
            uninstall: Some(dir.join("missing.exe").to_string_lossy().into_owned()),
            publisher: String::new(),
            display_icon: Some(format!("\"{}\",0", dir.join("App icon.ico").display())),
        };
        let (location, uninstaller, icon) = installation_status(&app);
        assert!(!broken_candidate(location, uninstaller, icon));
        app.display_icon = Some(format!("{},0", dir.join("App icon.ico").display()));
        let (location, uninstaller, icon) = installation_status(&app);
        assert!(!broken_candidate(location, uninstaller, icon));
        std::fs::write(dir.join("ModOrganizer.exe"), b"fixture").unwrap();
        let mut found = Contents::default();
        assert!(!contents_kept(&dir, 2, &mut 1500, &mut found));
        assert_eq!(found.programs, ["ModOrganizer.exe"]);
        std::fs::remove_file(dir.join("ModOrganizer.exe")).unwrap();
        std::fs::remove_file(dir.join("App icon.ico")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn programs_deep_inside_are_found_and_keep_the_folder_while_in_use() {
        let dir = std::env::temp_dir().join(format!("myle-health-deep-{}", uuid::Uuid::new_v4()));
        let nested = dir.join(r"a\b\c");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("LOOT.exe"), b"fixture").unwrap();
        // Deeper than it may look: kept, unread.
        assert!(contents_kept(&dir, 2, &mut 1500, &mut Contents::default()));
        let mut found = Contents::default();
        assert!(!contents_kept(&dir, 32, &mut 50_000, &mut found));
        assert_eq!(found.programs, ["LOOT.exe"]);
        assert!(!found.saves);
        // Running, a service, a shortcut's target, a Run entry or the PATH keeps it; nothing else does.
        let loot = nested.join("LOOT.exe").to_string_lossy().to_lowercase();
        assert!(in_use(&dir, &[format!("\"{loot}\" --minimized")]));
        assert!(in_use(&dir, &[format!("{}\\", nested.to_string_lossy().to_lowercase())]));
        assert!(!in_use(&dir, &[]));
        assert!(!in_use(&dir, &[format!("{}-other\\x.exe", dir.to_string_lossy().to_lowercase())]), "a folder next to it is another");
        // Save games are noted: they keep the folder while their game is on the PC.
        std::fs::write(nested.join("slot1.sav"), b"fixture").unwrap();
        let mut found = Contents::default();
        assert!(!contents_kept(&dir, 32, &mut 50_000, &mut found));
        assert!(found.saves);
        std::fs::remove_file(nested.join("slot1.sav")).unwrap();
        std::fs::remove_file(nested.join("LOOT.exe")).unwrap();
        for path in [&nested, &dir.join(r"a\b"), &dir.join("a"), &dir] {
            std::fs::remove_dir(path).unwrap();
        }
    }
    #[test]
    fn unrecognized_folders_need_positive_uninstallation_evidence() {
        assert!(!orphan_folder_evidence(
            false,
            sys::Presence::Missing,
            sys::Presence::Unknown
        ));
        assert!(!orphan_folder_evidence(
            true,
            sys::Presence::Present,
            sys::Presence::Missing
        ));
        assert!(!orphan_folder_evidence(
            true,
            sys::Presence::Missing,
            sys::Presence::Present
        ));
        assert!(!orphan_folder_evidence(
            true,
            sys::Presence::Unknown,
            sys::Presence::Missing
        ));
        assert!(orphan_folder_evidence(
            true,
            sys::Presence::Missing,
            sys::Presence::Unknown
        ));
    }
    #[test]
    fn only_windows_own_folders_and_ids_are_left_out_by_name() {
        for name in ["Package Cache", "VirtualStore", "D3DSCache", "ConnectedDevicesPlatform"] {
            assert!(!unclaimed_candidate(name), "{name} must stay out");
        }
        // Ids say nothing a person could check.
        for name in ["{2F4B8A10-55C3-4D2B-9C0D-1A2B3C4D5E6F}", "a1b2c3d4e5f6a7b8c9d0", "_x1"] {
            assert!(!unclaimed_candidate(name), "{name} must stay out");
        }
        // Apps' folders are judged by what is on the PC, not by a list.
        for name in ["OldPhotoEditor", "Some Tool", "ow-electron", "NuGet", "KojimaProductions", "npm-cache", "uv"] {
            assert!(unclaimed_candidate(name), "{name} is judged by the PC");
        }
    }
    #[test]
    fn a_folder_is_claimed_by_a_name_on_the_pc_or_a_whole_word_of_it() {
        let tokens: HashSet<String> = ["pnpm", "npm", "discord", "installer", "nodejs"].map(String::from).into();
        // A tool on the PATH claims its folders: inside the name, or a word.
        assert!(claimed("pnpm-state", &tokens, true));
        assert!(claimed("npm-cache", &tokens, true));
        assert!(claimed("BetterDiscord Installer", &tokens, true));
        // Three letters only as a whole word, and common words not at all.
        assert!(!claimed("snpmx", &tokens, true));
        assert!(!claimed("Iris Installer", &tokens, true));
        // A registered installation's folder: any name counts.
        assert!(claimed("Iris Installer", &tokens, false));
        // Two or three letters: exactly a program's name, never part of one.
        let tools: HashSet<String> = ["uv", "python", "gh"].map(String::from).into();
        assert!(claimed("uv", &tools, true));
        assert!(!claimed("go", &tools, true));
        assert!(!claimed("py", &tools, true), "not inside a longer name");
        assert_eq!(program_name(Path::new(r"C:\Users\A\.local\bin\uv.exe")).as_deref(), Some("uv"));
        assert_eq!(program_name(Path::new(r"C:\Users\A\AppData\Roaming\npm\pnpm.ps1")).as_deref(), Some("pnpm"));
        assert_eq!(program_name(Path::new(r"C:\Tools\uv.json")), None);
        assert_eq!(program_name(Path::new(r"C:\Tools\x.exe")), None, "one letter names nothing");
    }
    #[test]
    fn game_save_folders_come_from_the_manifest_without_placeholders() {
        let manifest = "Death Stranding:\n  files:\n    <winLocalAppData>/KojimaProductions/DeathStranding/*:\n      tags: [save]\n    \"<winAppData>/Rockstar Games/GTA V\": {}\n    <winAppData>/<game>/saves: {}\n    <winProgramData>/*/x: {}\n    <home>/Documents/My Games: {}\n";
        let roots = save_roots_in(manifest);
        assert_eq!(roots, ["kojimaproductions", "rockstargames"].map(String::from).into());
    }
    #[test]
    fn a_save_folder_stays_while_a_game_in_it_is_on_the_pc() {
        let dir = std::env::temp_dir().join(format!("myle-health-saves-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(r"app_userdata\Haystack Incremental")).unwrap();
        let installed: HashSet<String> = ["haystackincremental", "steam"].map(String::from).into();
        assert!(saves_in_use(&dir, &installed), "the game is installed");
        assert!(!saves_in_use(&dir, &["steam".to_string()].into()), "the game is gone");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn programs_that_ran_claim_their_names_but_setups_do_not() {
        assert_eq!(rot13(r"P:\Gbbyf\YBBG.rkr"), r"C:\Tools\LOOT.exe");
        let tokens = ran_tokens(&[
            PathBuf::from(r"D:\Modding\MO2\ModOrganizer.exe"),
            PathBuf::from(r"C:\Users\A\Downloads\WinhanceSetup.exe"),
            PathBuf::from(r"C:\Users\A\Downloads\tool.exe"),
        ]);
        for name in ["modorganizer", "mo2", "modding", "tool"] {
            assert!(tokens.contains(name), "{name}");
        }
        assert!(!tokens.iter().any(|token| token.contains("winhance")), "an installer left in Downloads claims nothing");
        assert!(!tokens.contains("downloads"));
    }
    #[test]
    fn confidence_grows_with_time_and_emptiness_and_the_contents_are_described() {
        assert_eq!(unclaimed_confidence(IDLE_DAYS, false), 30);
        assert_eq!(unclaimed_confidence(IDLE_DAYS + 65, false), 70);
        assert_eq!(unclaimed_confidence(400, true), 95);
        assert!(unclaimed_confidence(IDLE_DAYS, true) > unclaimed_confidence(IDLE_DAYS, false));
        assert_eq!(contents_line(0, &[], 40), "Empty, and unchanged for 40 days.");
        assert_eq!(contents_line(1, &["a.ini".into()], 40), "One file, a.ini, unchanged for 40 days.");
        assert_eq!(
            contents_line(12, &["a.ini".into(), "b.log".into(), "c.json".into()], 40),
            "12 files, such as a.ini, b.log and c.json, unchanged for 40 days."
        );
        let dir = std::env::temp_dir().join(format!("myle-health-contents-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join(r"deep\er")).unwrap();
        std::fs::write(dir.join("top.ini"), b"x").unwrap();
        std::fs::write(dir.join(r"deep\er\inner.dat"), b"x").unwrap();
        assert_eq!(sys::folder_stats(&dir, 100, 1), (2, 2, vec!["top.ini".to_string()]), "shallowest first");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn only_missing_rights_need_an_administrator() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = crate::test_dirs::temp_dir("health-rights");
        assert!(!sys::needs_admin(&dir));
        let file = dir.join("held.log");
        let held = fs::OpenOptions::new().create(true).truncate(true).write(true).share_mode(0).open(&file).unwrap();
        assert!(!sys::needs_admin(&file), "a program holds it: that program has to close, nothing else");
        drop(held);
        fs::remove_file(&file).unwrap();
        assert!(!sys::needs_admin(&file), "it is gone");
        if !crate::elevated_pipe::is_elevated(std::process::id()) {
            assert!(sys::needs_admin(&sys::env_dir("SystemRoot").unwrap().join("System32")));
        }
    }
    #[test]
    fn websites_and_programs_go_by_the_names_people_know() {
        for (address, name) in [("https://www.example.com:443", "example.com"), ("http://news.example.org:80/", "news.example.org"), ("https://example.com:8443", "example.com:8443"), ("[*.]example.com", "[*.]example.com")] {
            assert_eq!(site_name(address), name);
        }
        let logs = sys::env_dir("APPDATA").unwrap().join(r"discord\logs");
        assert_eq!(cache_owner(&logs), Some(("Discord.exe", "Discord")));
        assert_eq!(cache_owner(&logs.join("one.log")), None, "the folder itself, not something in it");
        let pip = sys::env_dir("LOCALAPPDATA").unwrap().join(r"pip\cache");
        assert_eq!(cache_owner(&pip), None, "no program to close");
    }
    #[test]
    #[ignore = "scans this PC's leftovers (PowerShell, AppData); changes nothing"]
    fn this_pc_s_leftovers() {
        println!("{} programs that ran are still on disk", ran_programs().len());
        let scan = leftovers(&|_| {});
        if let Some(warning) = scan.warning {
            println!("{warning}");
        }
        let found = scan.items;
        for (f, _) in &found {
            let tag = if f.recommended { "Recommended" } else { "Needs review" };
            println!("{} · {tag} · {} · {:?} KB · conf {:?} · {}", f.title, f.path.as_deref().unwrap_or(""), f.size.map(|s| s / 1024), f.confidence, f.detail);
        }
        println!("{} findings", found.len());
    }
    #[test]
    fn folder_ownership_requires_an_exact_registered_installation() {
        let dir = std::env::temp_dir().join(format!("myle-health-owner-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        for name in [
            "LOOT",
            "ModOrganizer",
            "NuGet",
            "AvaloniaUI",
            "KojimaProductions",
        ] {
            assert!(orphan_folder_owner(&dir.join(name), &[]).is_none());
        }
        let mut app = Installed {
            name: "Fixture application".into(),
            install_location: Some(dir.to_string_lossy().into_owned()),
            uninstall: Some(format!(
                "\"{}\" /uninstall",
                dir.join("missing.exe").display()
            )),
            publisher: String::new(),
            display_icon: None,
        };
        assert!(orphan_folder_owner(&dir, std::slice::from_ref(&app)).is_some());
        assert!(orphan_folder_owner(&dir.join("Data"), std::slice::from_ref(&app)).is_none());
        assert!(orphan_folder_owner(dir.parent().unwrap(), std::slice::from_ref(&app)).is_none());
        std::fs::write(dir.join("uninstall.exe"), b"fixture").unwrap();
        app.uninstall = Some(format!("\"{}\"", dir.join("uninstall.exe").display()));
        assert!(orphan_folder_owner(&dir, std::slice::from_ref(&app)).is_none());
        std::fs::remove_file(dir.join("uninstall.exe")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    // winreg's `enum_values` writes past a 2048-character buffer: a Run key (or
    // any other the scans read) holding a name that long gives no names, and is
    // never read past.
    #[test]
    fn value_names_are_read_safely() {
        let fixture = crate::test_dirs::TestKey::new("health-names");
        let key = fixture.open();
        key.set_value("Tool", &r"C:\Tools\tool.exe").unwrap();
        key.set_value("n".repeat(2047), &"fits").unwrap();
        let mut names = value_names(&key);
        names.sort();
        assert_eq!(names, ["Tool".to_string(), "n".repeat(2047)]);
        key.set_value("n".repeat(2048), &"too long").unwrap();
        assert!(value_names(&key).is_empty());
    }
}
