//! The hard deny list: places and Registry keys the uninstaller never touches,
//! whatever a scanner found or the page sent.
use crate::disk_analyzer::protect::parts;
use crate::uninstall::inventory;
pub use super::reg_guard::{check_key, check_value};
#[cfg(test)]
pub use super::reg_guard::{ClassReader, LiveRegistry, Lookup, check_key_with, check_value_with};
pub(crate) use super::reg_guard::{braced, file_is_not_windows};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};

#[derive(Default)]
pub struct Places {
    pub windows: Vec<PathBuf>,
    /// Refused themselves, and so is a folder that holds one; what is inside may go.
    pub protected_roots: Vec<PathBuf>,
    /// Refused with everything inside.
    pub never_below: Vec<PathBuf>,
    /// MYLE's own folders.
    pub myle: Vec<PathBuf>,
}

/// What every profile keeps: its folders that are refused themselves.
const PROFILE_ROOTS: &[&str] = &[
    "",
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Music",
    "Videos",
    "Saved Games",
    "Favorites",
    "Links",
    "OneDrive",
    "AppData",
    r"AppData\Roaming",
    r"AppData\Local",
    r"AppData\LocalLow",
    r"AppData\Local\Programs",
    r"AppData\Local\Temp",
    r"AppData\Local\Packages",
    r"AppData\Local\VirtualStore",
    r"AppData\Local\CrashDumps",
    r"AppData\Roaming\Microsoft\Windows\Start Menu",
    r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
    r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup",
    r"AppData\Local\Microsoft",
    r"AppData\Local\Microsoft\Windows",
    r"AppData\Local\Microsoft\Windows\INetCache",
    r"AppData\Local\Microsoft\Windows\History",
    r"AppData\Local\Microsoft\Windows\INetCookies",
    r"AppData\Local\Microsoft\Windows\Burn",
    r"AppData\Local\Microsoft\Windows\UsrClass.dat",
    "NTUSER.DAT",
    r"AppData\Roaming\Microsoft",
    r"AppData\Roaming\Microsoft\Windows",
    r"AppData\Roaming\Microsoft\Windows\Recent",
    r"AppData\Roaming\Microsoft\Windows\Libraries",
    r"AppData\Roaming\Microsoft\Windows\Network Shortcuts",
    r"AppData\Roaming\Microsoft\Windows\Printer Shortcuts",
    r"AppData\Roaming\Microsoft\Windows\SendTo",
    r"AppData\Roaming\Microsoft\Windows\Templates",
    r"AppData\Roaming\Microsoft\Internet Explorer",
    r"AppData\Roaming\Microsoft\Internet Explorer\Quick Launch",
    "Contacts",
    "Searches",
    r"Pictures\Screenshots",
    r"Pictures\Camera Roll",
    "3D Objects",
    r"Music\Playlists",
];

// `ExpandEnvironmentStringsW` lives in kernel32 (always linked); the
// `Win32_System_Environment` feature of `windows-sys` is not enabled here.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
}

/// `%NAME%` references expanded by Windows itself (`ExpandEnvironmentStringsW`),
/// leaving unknown names as written. `None` when Windows fails.
pub(super) fn expand_windows(text: &str) -> Option<String> {
    let src: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let mut buffer = vec![0u16; src.len().max(260)];
    // Twice at most: the first call reports the size it needs when the buffer is short.
    for _ in 0..2 {
        let size = u32::try_from(buffer.len()).ok()?;
        // SAFETY: `src` is NUL-terminated; `buffer` holds `size` UTF-16 units.
        let needed = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buffer.as_mut_ptr(), size) } as usize;
        if needed == 0 {
            return None;
        }
        if needed <= buffer.len() {
            // `needed` counts the terminating NUL; stop at the first one either way.
            let end = buffer[..needed].iter().position(|&unit| unit == 0).unwrap_or(needed);
            return String::from_utf16(&buffer[..end]).ok();
        }
        buffer.resize(needed, 0);
    }
    None
}

/// `expand_windows`, refused (`None`) when a `%` is left: an unknown or
/// unexpandable name means the path is not known.
pub(crate) fn expand_env(text: &str) -> Option<String> {
    expand_windows(text).filter(|out| !out.contains('%'))
}

/// A short 8.3 name such as `PROGRA~1`: `~` followed by a digit. It can stand
/// for any folder, so a path holding one is never trusted.
pub(super) fn short_name(name: &str) -> bool {
    name.as_bytes().windows(2).any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// Every profile: the ones the Registry lists, `Public`, `Default`, and every
/// real folder directly under the Users folder (so a Registry that cannot be
/// read never leaves fewer than the folders themselves).
fn profiles_from(users: &Path, listed: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = listed.to_vec();
    found.push(users.join("Public"));
    found.push(users.join("Default"));
    if let Ok(entries) = std::fs::read_dir(users) {
        for entry in entries.flatten() {
            let reparse = entry.metadata().map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0).unwrap_or(true);
            if !reparse && entry.path().is_dir() {
                found.push(entry.path());
            }
        }
    }
    found
}

fn profile_list() -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    let list = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList", KEY_READ);
    let Ok(list) = list else { return Vec::new() };
    profile_paths(
        list.enum_keys()
            .flatten()
            .filter_map(|name| list.open_subkey_with_flags(&name, KEY_READ).ok())
            .filter_map(|sub| sub.get_value::<String, _>("ProfileImagePath").ok()),
    )
}

/// R28: each `ProfileImagePath` as Windows expands it. A `%` left over (a folder
/// named `100%`) never drops a profile: the expanded text, or the raw text when
/// expansion fails, is kept.
fn profile_paths(raw: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    raw.into_iter()
        .map(|raw| PathBuf::from(expand_windows(&raw).unwrap_or(raw)))
        .filter(|path| path.is_absolute())
        .collect()
}

fn profiles() -> Vec<PathBuf> {
    use crate::storage::known_folder;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Profile, FOLDERID_UserProfiles};
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let users = known_folder(&FOLDERID_UserProfiles).unwrap_or_else(|| PathBuf::from(format!(r"{drive}\Users")));
    let mut found = profiles_from(&users, &profile_list());
    found.extend(known_folder(&FOLDERID_Profile));
    found
}

/// MYLE's data folders under each of these `AppData\Roaming` / `AppData\Local`
/// style bases: the current name and every earlier one.
fn myle_folders(bases: &[PathBuf]) -> Vec<PathBuf> {
    bases
        .iter()
        .flat_map(|base| {
            std::iter::once(base.join(crate::storage::PUBLISHER).join(crate::storage::FOLDER))
                .chain(crate::storage::LEGACY.iter().map(|name| base.join(name)))
        })
        .collect()
}

/// Every known folder Windows has registered, wherever it was moved to.
fn registered_known_folders() -> Vec<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{IKnownFolderManager, KnownFolderManager};
    let mut paths = Vec::new();
    // SAFETY: plain COM calls; every buffer Windows allocates is freed below.
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Ok(manager) = CoCreateInstance::<_, IKnownFolderManager>(&KnownFolderManager, None, CLSCTX_INPROC_SERVER) {
            let mut ids = std::ptr::null_mut();
            let mut count = 0u32;
            if manager.GetFolderIds(&mut ids, &mut count).is_ok() && !ids.is_null() {
                for id in std::slice::from_raw_parts(ids, count as usize) {
                    let Ok(folder) = manager.GetFolder(id) else { continue };
                    if let Ok(path) = folder.GetPath(0) {
                        if let Ok(text) = path.to_string() {
                            paths.push(PathBuf::from(text));
                        }
                        CoTaskMemFree(Some(path.0.cast()));
                    }
                }
                CoTaskMemFree(Some(ids.cast()));
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
    }
    paths
}

/// Each entry as written and as Windows resolves it (8.3 names, links), without repeats.
fn with_resolved(list: &mut Vec<PathBuf>) {
    let resolved: Vec<PathBuf> = list.iter().map(|p| resolve(p)).collect();
    list.extend(resolved);
    let mut seen = std::collections::HashSet::new();
    list.retain(|path| seen.insert(parts(path)));
}

impl Places {
    /// Gathered directly (no process, program or save-game scan), so it is cheap
    /// enough to call once per scan and once per elevated request.
    pub fn of_this_pc() -> Self {
        Self::build(registered_known_folders())
    }

    /// `enumerated` is every known folder Windows has registered.
    fn build(enumerated: Vec<PathBuf>) -> Self {
        use crate::storage::known_folder;
        use windows_sys::Win32::UI::Shell::{
            FOLDERID_AppDataDesktop, FOLDERID_CommonPrograms, FOLDERID_CommonStartMenu, FOLDERID_CommonStartup,
            FOLDERID_CommonTemplates, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Favorites,
            FOLDERID_Fonts, FOLDERID_Links, FOLDERID_LocalAppData, FOLDERID_LocalAppDataLow, FOLDERID_Music,
            FOLDERID_Pictures, FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesCommon,
            FOLDERID_ProgramFilesCommonX64, FOLDERID_ProgramFilesCommonX86, FOLDERID_ProgramFilesX64,
            FOLDERID_ProgramFilesX86, FOLDERID_Programs, FOLDERID_Public, FOLDERID_PublicDesktop,
            FOLDERID_PublicDocuments, FOLDERID_PublicDownloads, FOLDERID_PublicMusic, FOLDERID_PublicPictures,
            FOLDERID_PublicVideos, FOLDERID_RoamingAppData, FOLDERID_SavedGames, FOLDERID_SendTo, FOLDERID_SkyDrive,
            FOLDERID_StartMenu, FOLDERID_Startup, FOLDERID_Templates, FOLDERID_UserProfiles, FOLDERID_UserProgramFiles,
            FOLDERID_UserProgramFilesCommon, FOLDERID_Videos, FOLDERID_Windows, FOLDERID_CDBurning, FOLDERID_CameraRoll,
            FOLDERID_Contacts, FOLDERID_History, FOLDERID_InternetCache, FOLDERID_Libraries, FOLDERID_NetHood,
            FOLDERID_Objects3D, FOLDERID_Playlists, FOLDERID_PrintHood, FOLDERID_QuickLaunch, FOLDERID_Recent,
            FOLDERID_Screenshots, FOLDERID_SavedSearches, FOLDERID_Cookies,
        };
        let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let mut windows: Vec<PathBuf> =
            [known_folder(&FOLDERID_Windows), env("SystemRoot"), env("WINDIR")].into_iter().flatten().collect();
        if windows.is_empty() {
            windows.push(PathBuf::from(format!(r"{drive}\Windows")));
        }
        let mut protected_roots: Vec<PathBuf> = [
            &FOLDERID_UserProfiles,
            &FOLDERID_Public,
            &FOLDERID_Desktop,
            &FOLDERID_Documents,
            &FOLDERID_Downloads,
            &FOLDERID_Pictures,
            &FOLDERID_Music,
            &FOLDERID_Videos,
            &FOLDERID_SavedGames,
            &FOLDERID_Favorites,
            &FOLDERID_Links,
            &FOLDERID_SkyDrive,
            &FOLDERID_RoamingAppData,
            &FOLDERID_LocalAppData,
            &FOLDERID_LocalAppDataLow,
            &FOLDERID_UserProgramFiles,
            &FOLDERID_UserProgramFilesCommon,
            &FOLDERID_ProgramFiles,
            &FOLDERID_ProgramFilesX86,
            &FOLDERID_ProgramFilesX64,
            &FOLDERID_ProgramFilesCommon,
            &FOLDERID_ProgramFilesCommonX86,
            &FOLDERID_ProgramFilesCommonX64,
            &FOLDERID_ProgramData,
            &FOLDERID_PublicDesktop,
            &FOLDERID_PublicDocuments,
            &FOLDERID_PublicDownloads,
            &FOLDERID_PublicMusic,
            &FOLDERID_PublicPictures,
            &FOLDERID_PublicVideos,
            &FOLDERID_Startup,
            &FOLDERID_CommonStartup,
            &FOLDERID_Programs,
            &FOLDERID_CommonPrograms,
            &FOLDERID_StartMenu,
            &FOLDERID_CommonStartMenu,
            &FOLDERID_Templates,
            &FOLDERID_CommonTemplates,
            &FOLDERID_SendTo,
            &FOLDERID_Fonts,
            &FOLDERID_AppDataDesktop,
            &FOLDERID_CDBurning,
            &FOLDERID_CameraRoll,
            &FOLDERID_Contacts,
            &FOLDERID_History,
            &FOLDERID_InternetCache,
            &FOLDERID_Libraries,
            &FOLDERID_NetHood,
            &FOLDERID_Objects3D,
            &FOLDERID_Playlists,
            &FOLDERID_PrintHood,
            &FOLDERID_QuickLaunch,
            &FOLDERID_Recent,
            &FOLDERID_Screenshots,
            &FOLDERID_SavedSearches,
            &FOLDERID_Cookies,
        ]
        .into_iter()
        .filter_map(known_folder)
        .collect();
        protected_roots.extend(["ProgramW6432", "ProgramFiles", "ProgramData"].iter().filter_map(|v| env(v)));
        if let Some(local) = known_folder(&FOLDERID_LocalAppData) {
            protected_roots.push(local.join("VirtualStore"));
            protected_roots.push(local.join("Packages"));
            protected_roots.push(local.join("CrashDumps"));
            protected_roots.push(local.join("Programs"));
        }
        if let Some(data) = known_folder(&FOLDERID_ProgramData) {
            protected_roots.push(data.join("Package Cache"));
        }
        protected_roots.push(std::env::temp_dir());
        protected_roots.extend(env("TEMP"));
        protected_roots.extend(enumerated);
        let mut myle: Vec<PathBuf> = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .into_iter()
            .collect();
        // Wherever AppData was moved to: the known folders, the variables and the
        // folders this run uses (`storage` only reads them unless `prepare` ran).
        let mut bases: Vec<PathBuf> = [&FOLDERID_RoamingAppData, &FOLDERID_LocalAppData]
            .into_iter()
            .filter_map(known_folder)
            .chain(["APPDATA", "LOCALAPPDATA"].iter().filter_map(|v| env(v)))
            .collect();
        for profile in profiles() {
            if let Some(users) = profile.parent() {
                protected_roots.push(users.to_path_buf());
            }
            for relative in PROFILE_ROOTS {
                protected_roots.push(if relative.is_empty() { profile.clone() } else { profile.join(relative) });
            }
            bases.push(profile.join(r"AppData\Roaming"));
            bases.push(profile.join(r"AppData\Local"));
        }
        myle.extend(myle_folders(&bases));
        myle.extend(crate::storage::roaming_dir().ok());
        myle.extend(crate::storage::local_dir().ok());
        // The administrator helper's backups (E2).
        myle.extend(known_folder(&FOLDERID_ProgramData).map(|data| data.join("MYLE")));
        let mut never_below = Vec::new();
        for windows in &windows {
            never_below.push(windows.join("WinSxS"));
            never_below.push(windows.join(r"System32\DriverStore"));
            never_below.push(windows.join("Installer"));
        }
        let mut places = Places { windows, protected_roots, never_below, myle };
        for list in [&mut places.windows, &mut places.protected_roots, &mut places.never_below, &mut places.myle] {
            with_resolved(list);
        }
        places
    }
}

/// Only fixed and removable drives (games live on external drives).
fn drive_type_allowed(kind: u32) -> bool {
    matches!(kind, 2 | 3)
}

fn drive_allowed(path: &Path) -> Result<(), String> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err("This is not a path on a local drive.".into());
    };
    let mut root: Vec<u16> = prefix.as_os_str().encode_wide().collect();
    root.extend([u16::from(b'\\'), 0]);
    // SAFETY: `root` is a NUL-terminated wide string.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if drive_type_allowed(kind) { Ok(()) } else { Err("This drive is not a fixed or removable local drive.".into()) }
}

/// The path as Windows resolves it (8.3 names, `subst` drives, case): the real
/// path when it exists, otherwise the longest existing ancestor's real path with
/// the rest appended.
pub(super) fn resolve(path: &Path) -> PathBuf {
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(real) = std::fs::canonicalize(&current) {
            return rest.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (current.file_name().map(ToOwned::to_owned), current.parent().map(Path::to_path_buf)) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                current = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn starts_with(path: &[String], prefix: &[String]) -> bool {
    path.len() >= prefix.len() && path[..prefix.len()] == *prefix
}

fn is_driver_file(path: &[String], places: &Places) -> bool {
    path.last().is_some_and(|name| name.ends_with(".sys"))
        && path.len() > 1
        && places.windows.iter().any(|w| parts(&w.join(r"System32\drivers")) == path[..path.len() - 1])
}

/// R32: a `.pf` trace directly inside `<windows>\Prefetch` (`parts` are lowercase).
fn is_prefetch_file(path: &[String], places: &Places) -> bool {
    path.last().is_some_and(|name| name.len() > 3 && name.ends_with(".pf"))
        && path.len() > 1
        && places.windows.iter().any(|w| parts(&w.join("Prefetch")) == path[..path.len() - 1])
}

/// Whether deleting this path is allowed at all. `allow_driver_file` is the
/// driver's registered ImagePath: only that one `System32\drivers\*.sys` file
/// is let through the Windows folder.
pub fn check_path(path: &Path, places: &Places, allow_driver_file: Option<&Path>) -> Result<(), String> {
    if places.windows.is_empty() {
        return Err("Windows folder unknown".into());
    }
    let path = inventory::local_path(path)
        .ok_or("This is not a path inside a folder on a local drive (a drive itself is never removed).")?;
    // Registry hive files and their logs (`ntuser.dat.LOG1`, `UsrClass.dat{…}.TM.blf`…), anywhere.
    let hive_file = path.file_name().map(|n| n.to_string_lossy().to_lowercase());
    if hive_file.is_some_and(|name| name.starts_with("ntuser.") || name.starts_with("usrclass.")) {
        return Err("This is a Windows Registry file.".into());
    }
    for part in path.components() {
        if let Component::Normal(name) = part {
            let name = name.to_string_lossy();
            if name.ends_with(['.', ' ']) || short_name(&name) {
                return Err("The path uses a Windows alias (a trailing dot or space, or a short 8.3 name).".into());
            }
        }
    }
    drive_allowed(&path)?;
    for part in path.ancestors().filter(|p| p.has_root()) {
        match std::fs::symlink_metadata(part) {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err("The path contains a junction, link, or other reparse point.".into());
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let written = parts(&path);
    let resolved = parts(&resolve(&path));
    // Anything but case and the `\?\` prefix means an alias (a `subst` drive, a link).
    if written != resolved {
        return Err("The path is an alias of another path (a substituted drive or a link).".into());
    }
    let driver = allow_driver_file.filter(|image| inventory::local_path(image).is_some()).is_some_and(|image| {
        is_driver_file(&written, places) && parts(&resolve(image)) == resolved
    });
    // A Prefetch trace is a file; a folder of that name is not one.
    let prefetch = is_prefetch_file(&written, places) && std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
    let exempt = driver || prefetch;
    let touches = |p: &PathBuf| {
        let p = parts(p);
        starts_with(&written, &p) || starts_with(&p, &written)
    };
    if !exempt && places.windows.iter().any(touches) {
        return Err("Windows needs this.".into());
    }
    if places.never_below.iter().any(touches) {
        return Err("Windows needs this.".into());
    }
    if places.myle.iter().any(touches) {
        return Err("MYLE needs this.".into());
    }
    // The root itself, and any folder that holds one.
    if places.protected_roots.iter().any(|p| starts_with(&parts(p), &written)) {
        return Err("This is a folder Windows or other programs share, or it holds one.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn places() -> Places {
        Places {
            windows: vec![PathBuf::from(r"C:\Windows")],
            protected_roots: [
                r"C:\Program Files",
                r"C:\Users\Someone\AppData\Roaming",
                r"C:\Users\Someone\Έγγραφα",
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs",
                r"C:\Users\Someone\AppData\Roaming\Microsoft\Windows\Start Menu\Programs",
            ]
            .map(PathBuf::from)
            .to_vec(),
            never_below: vec![PathBuf::from(r"C:\Windows\WinSxS")],
            myle: vec![PathBuf::from(r"C:\Users\Someone\AppData\Local\MYLE")],
        }
    }

    fn denied(path: &str) -> bool {
        check_path(Path::new(path), &places(), None).is_err()
    }

    #[test]
    fn the_guard_refuses_roots_windows_and_links() {
        let places = places();
        assert!(check_path(Path::new(r"C:\Program Files"), &places, None).is_err());
        assert!(check_path(Path::new(r"C:\Program Files\Wand"), &places, None).is_ok());
        assert!(check_path(Path::new(r"C:\Windows\System32\x.dll"), &places, None).is_err());
        assert!(check_path(Path::new(r"C:\Windows\WinSxS\x\y.sys"), &places, Some(Path::new(r"C:\Windows\WinSxS\x\y.sys"))).is_err());
        assert!(check_path(Path::new(r"C:\Users\Someone\AppData\Local\MYLE\a"), &places, None).is_err());
        assert!(check_path(Path::new(r"C:\"), &places, None).is_err());
        assert!(check_path(Path::new(r"C:\Program Files\..\Windows"), &places, None).is_err());

        let dir = super::super::long_temp_dir().join(format!("myle-guard-{}", std::process::id()));
        let target = dir.join("target");
        let link = dir.join("link");
        std::fs::create_dir_all(target.join("child")).unwrap();
        let made = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "mklink", "/J"]).arg(&link).arg(&target).output().unwrap();
        assert!(made.status.success());
        let real = check_path(&target.join("child"), &places, None);
        let linked = check_path(&link.join("child"), &places, None);
        let _ = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(&link).output();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(real.is_ok(), "{real:?}");
        assert!(linked.is_err());
    }

    // C1
    #[test]
    fn windows_aliases_do_not_get_past_the_lists() {
        assert!(denied(r"C:\PROGRA~1"));
        assert!(denied(r"C:\PROGRA~1\Wand"));
        assert!(denied("C:\\Program Files \\Wand"));
        assert!(denied("C:\\Program Files\\ "));
        assert!(denied(r"C:\Windows.\System32\config\SAM"));
        assert!(denied(r"C:\...\x"));
        assert!(denied(r"C:\Users\Someone\ΈΓΓΡΑΦΑ"));
        assert!(denied(r"C:\users\someone\έγγραφα"));
        assert!(!denied(r"C:\Users\Someone\Games\Wand"));
        // The real short name resolves to Program Files.
        if let Ok(real) = std::fs::canonicalize(r"C:\PROGRA~1") {
            assert_eq!(parts(&real), parts(&resolve(Path::new(r"C:\PROGRA~1"))));
            assert_eq!(parts(&resolve(Path::new(r"C:\PROGRA~1\Wand"))), parts(&real.join("Wand")));
        }
        // A path that does not exist yet is resolved through its existing ancestor.
        assert_eq!(parts(&resolve(Path::new(r"C:\windows\nope\x"))).last().map(String::as_str), Some("x"));
        assert!(parts(&resolve(Path::new(r"c:\WINDOWS\nope"))).starts_with(&parts(Path::new(r"C:\Windows"))));
    }

    // C2
    #[test]
    fn a_folder_that_holds_a_protected_root_is_refused() {
        assert!(denied(r"C:\ProgramData\Microsoft\Windows"));
        assert!(denied(r"C:\ProgramData\Microsoft"));
        assert!(denied(r"C:\Users\Someone\AppData\Roaming\Microsoft\Windows"));
        assert!(denied(r"C:\Users\Someone\AppData\Roaming\Microsoft"));
        assert!(!denied(r"C:\Program Files\Wand"));
        assert!(!denied(r"C:\Users\Someone\AppData\Roaming\Wand"));
    }

    // R4
    #[test]
    fn only_the_registered_driver_file_may_go() {
        let places = places();
        let sys = Path::new(r"C:\Windows\System32\drivers\wand.sys");
        assert!(check_path(sys, &places, None).is_err());
        assert!(check_path(sys, &places, Some(sys)).is_ok());
        assert!(check_path(Path::new(r"C:\Windows\System32\drivers\ntfs.sys"), &places, Some(sys)).is_err());
        assert!(check_path(Path::new(r"C:\Windows\System32\drivers\WAND.SYS"), &places, Some(sys)).is_ok());
        let dll = Path::new(r"C:\Windows\System32\drivers\wand.dll");
        assert!(check_path(dll, &places, Some(dll)).is_err());
        let elsewhere = Path::new(r"C:\Windows\System32\wand.sys");
        assert!(check_path(elsewhere, &places, Some(elsewhere)).is_err());
    }

    // R5
    #[test]
    fn an_unknown_windows_folder_refuses_everything() {
        let none = Places::default();
        let err = check_path(Path::new(r"C:\Games\Wand"), &none, None).unwrap_err();
        assert_eq!(err, "Windows folder unknown");
    }

    // R6
    #[test]
    fn only_fixed_and_removable_drives_are_allowed() {
        assert!(drive_type_allowed(2) && drive_type_allowed(3));
        for kind in [0, 1, 4, 5, 6] {
            assert!(!drive_type_allowed(kind), "{kind}");
        }
        assert!(drive_allowed(Path::new(r"C:\Games")).is_ok() || std::env::var("SystemDrive").unwrap() != "C:");
    }

    // C3, R3, R5, R7
    #[test]
    fn this_pcs_places_cover_known_folders_and_every_profile() {
        let started = std::time::Instant::now();
        let places = Places::of_this_pc();
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
        assert!(!places.windows.is_empty());
        let has = |list: &[PathBuf], path: &Path| list.iter().any(|p| parts(p) == parts(path));
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        let users = PathBuf::from(format!(r"{}\Users",std::env::var("SystemDrive").unwrap()));
        for root in [
            local.join("Programs"),
            local.join("VirtualStore"),
            local.join("Packages"),
            local.join("CrashDumps"),
            PathBuf::from(std::env::var_os("ProgramData").unwrap()).join("Package Cache"),
            PathBuf::from(std::env::var_os("TEMP").unwrap()),
            users.join(r"Default\Desktop"),
            users.join(r"Public\Documents"),
            users.join(r"Default\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup"),
            users.join(r"Default\AppData\Local\Packages"),
        ] {
            assert!(has(&places.protected_roots, &root), "{}", root.display());
        }
        assert!(has(&places.myle, &users.join(r"Default\AppData\Local\ThomasThanos\MakeYourLifeEasier")));
        assert!(has(&places.myle, &users.join(r"Default\AppData\Roaming\ThomasThanos\MakeYourLifeEasier")));
        assert!(check_path(&local.join("Programs"), &places, None).is_err());
        assert!(check_path(&local.join("Programs").join("Wand"), &places, None).is_ok());
        assert!(check_path(&users.join("Default"), &places, None).is_err());
    }


    // N2
    #[test]
    fn every_registered_known_folder_and_the_profile_extras_are_roots() {
        assert!(registered_known_folders().len() > 20);
        let places = Places::of_this_pc();
        let has = |path: &Path| places.protected_roots.iter().any(|p| parts(p) == parts(path));
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        let roaming = PathBuf::from(std::env::var_os("APPDATA").unwrap());
        let profile = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        for root in [
            local.join("Microsoft"),
            local.join(r"Microsoft\Windows"),
            local.join(r"Microsoft\Windows\INetCache"),
            local.join(r"Microsoft\Windows\History"),
            local.join(r"Microsoft\Windows\INetCookies"),
            local.join(r"Microsoft\Windows\UsrClass.dat"),
            roaming.join(r"Microsoft\Internet Explorer"),
            roaming.join(r"Microsoft\Internet Explorer\Quick Launch"),
            roaming.join(r"Microsoft\Windows\Recent"),
            roaming.join(r"Microsoft\Windows\Libraries"),
            roaming.join(r"Microsoft\Windows\SendTo"),
            profile.join("Contacts"),
            profile.join("Searches"),
            profile.join(r"Pictures\Screenshots"),
            profile.join(r"Pictures\Camera Roll"),
            profile.join("3D Objects"),
            profile.join(r"Music\Playlists"),
        ] {
            assert!(has(&root), "{}", root.display());
            assert!(check_path(&root, &places, None).is_err(), "{}", root.display());
        }
    }

    // N3
    #[test]
    fn profiles_come_from_the_registry_and_from_the_users_folder() {
        let dir = super::super::long_temp_dir().join(format!("myle-users-{}", std::process::id()));
        let users = dir.join("Users");
        let outside = dir.join("outside");
        std::fs::create_dir_all(users.join("alice")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(users.join("a-file"), b"x").unwrap();
        let link = users.join("linked");
        let made = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "mklink", "/J"]).arg(&link).arg(&outside).output().unwrap();
        assert!(made.status.success());
        let listed = [dir.join("elsewhere").join("bob")];
        let found = profiles_from(&users, &listed);
        let alone = profiles_from(&users, &[]);
        let _ = Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(&link).output();
        let _ = std::fs::remove_dir_all(&dir);
        let has = |path: &Path| found.iter().any(|p| parts(p) == parts(path));
        assert!(has(&users.join("alice")), "a folder only read_dir can supply");
        assert!(has(&listed[0]), "a profile only the Registry lists");
        assert!(has(&users.join("Public")) && has(&users.join("Default")));
        assert!(!has(&link), "links are not profiles");
        assert!(!has(&users.join("a-file")));
        // Without a Registry list the folders alone still count.
        // With no Registry list, only the Users folder itself can supply `alice`.
        let alone_has = |path: &Path| alone.iter().any(|p| parts(p) == parts(path));
        assert!(alone_has(&users.join("alice")) && !alone_has(&listed[0]));
    }

    #[test]
    fn the_system_profile_only_the_registry_knows_is_protected() {
        use winreg::RegKey;
        let key = RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\S-1-5-18");
        if key.is_ok() {
            let listed = profile_list();
            let system = listed.iter().find(|p| parts(p).last().map(String::as_str) == Some("systemprofile"));
            let system = system.expect("the S-1-5-18 profile is listed and its %SystemRoot% expanded");
            assert!(system.is_absolute());
            let places = Places::of_this_pc();
            let appdata = system.join("AppData");
            assert!(places.protected_roots.iter().any(|p| parts(p) == parts(&appdata)));
        }
        assert_eq!(expand_env(r"%SystemDrive%\x"), Some(format!(r"{}\x", std::env::var("SystemDrive").unwrap())));
    }

    // R22
    #[test]
    fn windows_expands_variables_and_a_leftover_percent_is_refused() {
        let drive = std::env::var("SystemDrive").unwrap();
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand_env(r"%SystemDrive%\x"), Some(format!(r"{drive}\x")));
        assert_eq!(expand_env(r"%systemroot%\System32"), Some(format!(r"{root}\System32")));
        assert_eq!(expand_env(r"C:\Plain\path.dll"), Some(r"C:\Plain\path.dll".to_string()));
        // Unknown names stay as written, so the result is refused.
        assert_eq!(expand_windows(r"%MYLE_R22_NOT_SET%\x"), Some(r"%MYLE_R22_NOT_SET%\x".to_string()));
        assert_eq!(expand_env(r"%MYLE_R22_NOT_SET%\x"), None);
        assert_eq!(expand_env(r"C:\100%\x"), None);
        assert_eq!(expand_env(r"%SystemDrive%\%MYLE_R22_NOT_SET%"), None);
        // Longer than the first buffer, and non-ASCII text, come back whole.
        let long = format!(r"C:\{}\%SystemDrive%\Ωİ", "a".repeat(600));
        assert_eq!(expand_env(&long), Some(format!(r"C:\{}\{drive}\Ωİ", "a".repeat(600))));
        assert_eq!(expand_env(""), Some(String::new()));
    }

    // R21 (shared with the Registry rules)
    #[test]
    fn short_names_are_spotted_without_slicing() {
        for name in ["PROGRA~1", "~1", "JOHNSM~12", "İ~1x"] {
            assert!(short_name(name), "{name}");
        }
        for name in ["Program Files", "~", "a~b", "x~", "Ω~İ", "1~"] {
            assert!(!short_name(name), "{name}");
        }
    }

    // N4
    #[test]
    fn myle_is_protected_wherever_appdata_was_moved() {
        let moved = [PathBuf::from(r"C:\Moved\Roaming"), PathBuf::from(r"C:\Moved\Local")];
        let folders = myle_folders(&moved);
        let has = |path: &str| folders.iter().any(|p| parts(p) == parts(Path::new(path)));
        assert!(has(r"C:\Moved\Roaming\ThomasThanos\MakeYourLifeEasier"));
        assert!(has(r"C:\Moved\Local\ThomasThanos\MakeYourLifeEasier"));
        assert!(has(r"C:\Moved\Roaming\Make Your Life Easier"));
        assert!(has(r"C:\Moved\Local\com.thomasthanos.makeyourlifeeasier"));
        let places = Places { myle: folders, ..places() };
        let refused = check_path(Path::new(r"C:\Moved\Local\ThomasThanos\MakeYourLifeEasier\data"), &places, None);
        assert_eq!(refused.unwrap_err(), "MYLE needs this.");
        // And the real places carry the variables' values.
        let real = Places::of_this_pc();
        let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("ThomasThanos").join("MakeYourLifeEasier");
        assert!(real.myle.iter().any(|p| parts(p) == parts(&appdata)));
    }

    // R11
    #[test]
    fn list_entries_keep_their_written_and_resolved_forms() {
        let mut twice = vec![PathBuf::from(r"C:\Windows"), PathBuf::from(r"c:\WINDOWS")];
        with_resolved(&mut twice);
        assert_eq!(twice.len(), 1);
        let Ok(real) = std::fs::canonicalize(r"C:\PROGRA~1") else { return };
        let mut list = vec![PathBuf::from(r"C:\PROGRA~1\Wand")];
        with_resolved(&mut list);
        assert!(list.iter().any(|p| parts(p) == parts(Path::new(r"C:\PROGRA~1\Wand"))));
        assert!(list.iter().any(|p| parts(p) == parts(&real.join("Wand"))));
    }

    // R12
    #[test]
    fn a_substituted_drive_is_an_alias_and_refused() {
        let places = places();
        let dir = super::super::long_temp_dir().join(format!("myle-subst-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("child")).unwrap();
        let free = ('P'..='Z').find(|l| !Path::new(&format!(r"{l}:\")).exists());
        let mut outcome = None;
        if let Some(letter) = free {
            let drive = format!("{letter}:");
            let made = Command::new(crate::apps::process::system32("subst.exe")).arg(&drive).arg(&dir).output().unwrap();
            if made.status.success() {
                outcome = Some(check_path(Path::new(&format!(r"{drive}\child")), &places, None));
                let _ = Command::new(crate::apps::process::system32("subst.exe")).arg(&drive).arg("/d").output();
            }
        }
        let direct = check_path(&dir.join("child"), &places, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(direct.is_ok(), "{direct:?}");
        if let Some(outcome) = outcome {
            let err = outcome.unwrap_err();
            assert!(err.contains("alias"), "{err}");
        }
    }

    // R13
    // M2: what the enumeration finds reaches the protected roots.
    #[test]
    fn enumerated_known_folders_become_protected_roots() {
        let odd = PathBuf::from(r"C:\Odd Known Folders\Thing");
        let places = Places::build(vec![odd.clone()]);
        assert!(places.protected_roots.iter().any(|p| parts(p) == parts(&odd)));
        assert!(check_path(&odd, &places, None).is_err());
        assert!(check_path(&odd.join("Child"), &places, None).is_ok());
    }

    // R17
    #[test]
    fn registry_hive_files_and_their_logs_are_refused_anywhere() {
        let places = places();
        for name in [
            "NTUSER.DAT",
            "ntuser.dat.LOG1",
            "NTUSER.DAT.LOG2",
            "ntuser.dat{6e5a2b1c-0000-0000-0000-000000000000}.TM.blf",
            "UsrClass.dat",
            "usrclass.dat.LOG1",
            "UsrClass.dat{1}.TMContainer00000000000000000001.regtrans-ms",
        ] {
            let path = format!(r"C:\Games\Wand\{name}");
            assert!(check_path(Path::new(&path), &places, None).is_err(), "{name}");
        }
        assert!(check_path(Path::new(r"C:\Games\Wand\ntuserfile.txt"), &places, None).is_ok());
    }

    #[test]
    fn a_driver_image_must_be_an_absolute_local_path() {
        let places = places();
        let sys = Path::new(r"C:\Windows\System32\drivers\wand.sys");
        assert!(check_path(sys, &places, Some(sys)).is_ok());
        for image in [r"drivers\wand.sys", r"\SystemRoot\System32\drivers\wand.sys", r"\??\C:\Windows\System32\drivers\wand.sys"] {
            assert!(check_path(sys, &places, Some(Path::new(image))).is_err(), "{image}");
        }
    }

    // R28
    #[test]
    fn a_profile_path_that_keeps_a_percent_sign_is_kept() {
        let drive = std::env::var("SystemDrive").unwrap();
        let found = profile_paths([r"C:\Users\100%Cool".to_string(), r"%SystemDrive%\Users\Ann".to_string(), "relative".into()]);
        assert_eq!(found, vec![PathBuf::from(r"C:\Users\100%Cool"), PathBuf::from(format!(r"{drive}\Users\Ann"))]);
    }

    /// Removes a fixture folder even when an assert fails.
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // R32
    #[test]
    fn only_trace_files_directly_in_prefetch_get_through_the_windows_folder() {
        let base = super::super::long_temp_dir().join(format!("myle-r32-{}", uuid::Uuid::new_v4()));
        let _remove = Remove(base.clone());
        let windows = base.join("Windows");
        let prefetch = windows.join("Prefetch");
        for dir in [prefetch.join("sub"), prefetch.join("folder.pf"), windows.join("System32")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let allowed = [prefetch.join("WAND.EXE-1A2B3C4D.pf"), prefetch.join("wand.exe-1a2b3c4d.PF")];
        let refused = [
            prefetch.join("Layout.ini"),
            prefetch.join("x.dll"),
            prefetch.join("sub").join("x.pf"),
            windows.join("System32").join("x.pf"),
            windows.join("x.pf"),
        ];
        for file in allowed.iter().chain(&refused) {
            std::fs::write(file, b"x").unwrap();
        }
        let places = Places { windows: vec![windows.clone()], ..Default::default() };
        for path in &allowed {
            assert!(check_path(path, &places, None).is_ok(), "{}", path.display());
        }
        for path in refused.iter().chain([&prefetch.join("folder.pf"), &prefetch, &prefetch.join("missing.pf")]) {
            assert!(check_path(path, &places, None).is_err(), "{}", path.display());
        }
    }
}
