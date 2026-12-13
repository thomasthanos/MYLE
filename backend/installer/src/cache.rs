//! The traces Windows keeps about a program after its files and its
//! "Installed apps" entry are gone: the shell's cache of friendly names, the
//! compatibility assistant's record of what ran, the launch counters, the
//! `App Paths` entry and any `Run`/`RunOnce` command that still points into
//! the folder we are deleting.
//!
//! This is the same list a dedicated uninstaller such as IObit Uninstaller
//! sweeps, and the reason "MYLE" can still show up in the shell after an
//! uninstall. Every name is checked against this install's folder, the app's
//! own identifiers and its executable names first, so a value is only removed
//! when it actually refers to us.
//!
//! What IObit also clears but a per-user, non-MSI app like MYLE never creates
//! is deliberately not touched: `SharedDLLs`, `Installer\Folders`,
//! `Shell Extensions`, `RegisteredApplications`, Event Log sources and COM
//! `CLSID` registrations. MYLE registers none of them, so scanning them would
//! be pure noise (and a risk of matching another program).

use std::path::Path;

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

use crate::product;
use crate::shell;

fn hkcu() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

/// Keys whose *value names* are paths the shell remembered.
const VALUE_NAME_KEYS: [&str; 4] = [
    // The shell's index of friendly names, shown in dialogs and the task
    // manager: `C:\...\MYLE.exe.FriendlyAppName`.
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache",
    // "This program ran": the compatibility assistant's records, by full path.
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
    r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Persisted",
];

/// Keys whose *data* is a command line, so a value goes only when it still
/// points at this install.
const COMMAND_KEYS: [&str; 2] = [
    r"Software\Microsoft\Windows\CurrentVersion\Run",
    r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
];

/// `Software\Microsoft\Windows\CurrentVersion\App Paths\<exe>`: the entry that
/// lets `Win+R` start the program by name.
const APP_PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

/// Windows' record of every program a user started, whose names are ROT13
/// paths under one `{GUID}\Count` per explorer era.
const USER_ASSIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";

/// The shell's memory of which Startup items the user left enabled: one value
/// per shortcut, named after the `.lnk` it describes.
const STARTUP_APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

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

/// Whether `name` appears in `text` as a whole path component, so `\MYLE.exe`
/// matches but `\MYLEEditor.exe` and a longer file name do not. `MuiCache`
/// appends a `.` and a field name, which counts as the end of the component.
fn has_component(text: &str, name: &str) -> bool {
    for (start, _) in text.match_indices(name) {
        let starts_clean = start == 0 || text[..start].ends_with('\\');
        let rest = &text[start + name.len()..];
        let ends_clean = rest.is_empty() || rest.starts_with('\\') || rest.starts_with('.');
        if starts_clean && ends_clean {
            return true;
        }
    }
    false
}

/// Whether `text` names this install: a path inside `dir`, one of the app's
/// own folders or identifiers (its AppUserModelID, its data folder under the
/// publisher, a previous install's folder), or one of the program's own
/// executable names.
///
/// `UNINSTALLER` is deliberately *not* one of those names. `uninstall.exe` is
/// what half of Windows is called, so matching it by name alone would delete
/// another program's `MuiCache` entry or `AppCompatFlags` record. Our
/// uninstaller is covered by the folder rule, which is the only context in
/// which it is ours.
fn refers_to_us(text: &str, dir: &Path) -> bool {
    let text = text.to_lowercase();

    // A file inside the install folder: the folder has to end at a separator,
    // or `...\MakeYourLifeEasier2` would pass for `...\MakeYourLifeEasier`.
    let folder = dir.to_string_lossy().to_lowercase();
    if !folder.is_empty() && text.contains(&format!("{folder}\\")) {
        return true;
    }

    // The app's own markers, wherever they sit: the AppUserModelID, the data
    // folder (local or roaming) under the publisher, and the folders an older
    // build used. Trailing separators keep `...2` from passing for `...`.
    let publisher = product::PUBLISHER.to_lowercase();
    let markers = [
        product::IDENTIFIER.to_lowercase(), // com.thomasthanos.makeyourlifeeasier
        format!(r"\{publisher}\{}", product::NAME.to_lowercase()),
        format!(r"\{publisher}\{}\", product::LEGACY_BINARY.to_lowercase()),
        format!(r"\{publisher}\{}\", product::LEGACY_NAME.to_lowercase()),
    ];
    if markers.iter().any(|marker| text.contains(marker)) {
        return true;
    }

    [product::exe_name(), product::legacy_exe_name()]
        .iter()
        .map(|name| name.to_lowercase())
        .any(|name| has_component(&text, &name))
}

/// Deletes every trace listed above that refers to this install. Best effort:
/// a key that policy protects simply stays, and nothing here decides whether
/// the uninstall succeeds.
pub fn forget(dir: &Path) {
    for key in VALUE_NAME_KEYS {
        delete_values(key, |name, _| refers_to_us(name, dir));
    }
    for key in COMMAND_KEYS {
        delete_values(key, |_, command| {
            command.is_some_and(|command| refers_to_us(command, dir))
        });
    }
    feature_usage_tree(dir);
    delete_app_paths();
    delete_user_assist(dir);
    delete_startup_approved();
    delete_prefetch_traces();
    delete_jump_lists(dir);
}

/// Removes the values of `key` that `doomed` picks. `command` is the value's
/// text, when it holds one.
fn delete_values(key: &str, doomed: impl Fn(&str, Option<&str>) -> bool) {
    let Ok(key) = hkcu().open_subkey_with_flags(key, KEY_READ | KEY_WRITE) else {
        return;
    };
    let names: Vec<String> = key
        .enum_values()
        .map_while(Result::ok)
        .map(|(name, _)| name)
        .filter(|name| {
            let command = key.get_value::<String, _>(name).ok();
            doomed(name, command.as_deref())
        })
        .collect();
    for name in names {
        let _ = key.delete_value(&name);
    }
}

/// `FeatureUsage` holds one subkey per activity (`AppLaunch`, `AppSwitched`,
/// `AppBadgeUpdated`, `ShowJumpView`, …), each with the app's path or
/// AppUserModelID as the value name. The flat scan above only reads the
/// top-level values, so every subkey is walked here too.
fn feature_usage_tree(dir: &Path) {
    let Ok(usage) = hkcu().open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FeatureUsage",
        KEY_READ | KEY_WRITE,
    ) else {
        return;
    };
    for activity in usage.enum_keys().map_while(Result::ok) {
        let Ok(activity_key) = usage.open_subkey_with_flags(&activity, KEY_READ | KEY_WRITE) else {
            continue;
        };
        let names: Vec<String> = activity_key
            .enum_values()
            .map_while(Result::ok)
            .map(|(name, _)| name)
            .filter(|name| refers_to_us(name, dir))
            .collect();
        for name in names {
            let _ = activity_key.delete_value(&name);
        }
    }
}

/// The UserAssist records, whose names are ROT13 paths: decoded here, matched
/// like every other path, and removed by their encoded name.
fn delete_user_assist(dir: &Path) {
    let Ok(assist) = hkcu().open_subkey_with_flags(USER_ASSIST, KEY_READ | KEY_WRITE) else {
        return;
    };
    for id in assist.enum_keys().map_while(Result::ok).filter(|id| id.starts_with('{')) {
        let Ok(count) = assist.open_subkey_with_flags(format!("{id}\\Count"), KEY_READ | KEY_WRITE) else {
            continue;
        };
        let names: Vec<String> = count
            .enum_values()
            .map_while(Result::ok)
            .map(|(name, _)| name)
            .filter(|name| refers_to_us(&rot13(name), dir))
            .collect();
        for name in names {
            let _ = count.delete_value(&name);
        }
    }
}

/// The Startup folder's record of which shortcuts the user left enabled, keyed
/// by the `.lnk` name. Its values are binary, so the name is what matters.
fn delete_startup_approved() {
    let Ok(key) = hkcu().open_subkey_with_flags(STARTUP_APPROVED, KEY_READ | KEY_WRITE) else {
        return;
    };
    let ours = [
        format!("{}.lnk", product::NAME),
        format!("{}.lnk", product::LEGACY_NAME),
    ];
    let names: Vec<String> = key
        .enum_values()
        .map_while(Result::ok)
        .map(|(name, _)| name)
        .filter(|name| {
            let name = name.to_lowercase();
            ours.iter().any(|shortcut| {
                name == shortcut.to_lowercase()
                    || name.starts_with(&format!("{} - ", product::NAME.to_lowercase()))
            })
        })
        .collect();
    for name in names {
        let _ = key.delete_value(&name);
    }
}

/// Drops `App Paths\MYLE.exe`, and the name the older build used.
fn delete_app_paths() {
    let Ok(key) = hkcu().open_subkey_with_flags(APP_PATHS, KEY_READ | KEY_WRITE) else {
        return;
    };
    let ours = [
        product::exe_name().to_lowercase(),
        product::legacy_exe_name().to_lowercase(),
    ];
    let names: Vec<String> = key
        .enum_keys()
        .map_while(Result::ok)
        .filter(|name| ours.contains(&name.to_lowercase()))
        .collect();
    for name in names {
        let _ = key.delete_subkey_all(&name);
    }
}

/// `C:\Windows\Prefetch\MYLE.EXE-<hash>.pf`: Windows' launch-time cache for
/// the program. It is rebuilt on demand and holds nothing the user needs, but
/// the Windows folder is administrator-only, so a per-user uninstall simply
/// does nothing here unless it happens to be elevated. Best effort, and never
/// a reason to report the uninstall as anything but complete.
fn delete_prefetch_traces() {
    let Some(windows) = shell::system32("").parent().map(Path::to_path_buf) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(windows.join("Prefetch")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let ours = [product::exe_name(), product::legacy_exe_name()]
            .iter()
            .any(|exe| {
                let stem = exe.trim_end_matches(".exe").to_lowercase();
                name.starts_with(&format!("{stem}.exe-")) && name.ends_with(".pf")
            });
        if ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The taskbar's jump lists: one `.customDestinations-ms` and one
/// `.automaticDestinations-ms` per app, named by a hash of the AppUserModelID
/// (which cannot be recomputed without the shell), in the profile's `Recent`
/// folder. The file *content* still holds the program's path as UTF-16, so a
/// file is only removed when its bytes actually name this install's folder.
/// Nothing else's jump list can match.
fn delete_jump_lists(dir: &Path) {
    let Some(recent) = shell::roaming_app_data().map(|roaming| roaming.join(r"Microsoft\Windows\Recent")) else {
        return;
    };
    // The folder itself, plus the publisher's folder under any base, so a
    // previous install location or the roaming data folder matches too.
    let needles: Vec<Vec<u16>> = std::iter::once(dir.to_string_lossy().into_owned())
        .chain([
            format!(r"\{}\{}\", product::PUBLISHER, product::LEGACY_BINARY),
            format!(r"\{}\{}\", product::PUBLISHER, product::LEGACY_NAME),
            format!(r"\{}\{}\", product::PUBLISHER, product::NAME),
        ])
        .map(|text| text.encode_utf16().collect())
        .collect();

    for sub in ["CustomDestinations", "AutomaticDestinations"] {
        let Ok(entries) = std::fs::read_dir(recent.join(sub)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().to_lowercase().ends_with("destinations-ms"))
            {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if needles.iter().any(|needle| contains_utf16(&bytes, needle)) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// Whether `bytes` holds `needle` as UTF-16LE.
fn contains_utf16(bytes: &[u8], needle: &[u16]) -> bool {
    if needle.is_empty() {
        return false;
    }
    let needle: Vec<u8> = needle.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    bytes.windows(needle.len()).any(|window| window == needle.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIR: &str = r"C:\Users\Someone\AppData\Local\ThomasThanos\MakeYourLifeEasier";

    #[test]
    fn the_install_folders_own_paths_are_ours() {
        let dir = Path::new(DIR);
        assert!(refers_to_us(&format!(r"{DIR}\MYLE.exe.FriendlyAppName"), dir));
        assert!(refers_to_us(&format!(r#""{DIR}\MYLE.exe" --autostart"#), dir));
        assert!(refers_to_us(&format!(r"{DIR}\ludusavi\ludusavi.exe"), dir));
    }

    #[test]
    fn the_app_user_model_id_is_ours() {
        assert!(refers_to_us(
            "com.thomasthanos.makeyourlifeeasier",
            Path::new(DIR)
        ));
    }

    #[test]
    fn the_roaming_data_folder_is_ours_too() {
        // Settings live under `%APPDATA%\ThomasThanos\MakeYourLifeEasier`, a
        // different folder from the install, but just as much this app.
        assert!(refers_to_us(
            r"C:\Users\Someone\AppData\Roaming\ThomasThanos\MakeYourLifeEasier\WandEnhancer.exe",
            Path::new(DIR)
        ));
    }

    #[test]
    fn paths_are_compared_without_case() {
        assert!(refers_to_us(
            &format!(r"{}\MYLE.exe", DIR.to_lowercase()),
            Path::new(DIR)
        ));
    }

    #[test]
    fn another_programs_traces_are_never_ours() {
        let dir = Path::new(DIR);
        assert!(!refers_to_us(r"C:\Program Files\Vendor\app.exe", dir));
        assert!(!refers_to_us("Spotify", dir));
        // A longer file name is a different program.
        assert!(!refers_to_us(r"C:\Tools\MYLEEditor.exe", dir));
        // A folder that only starts the same way holds nothing of ours.
        assert!(!refers_to_us(r"C:\Tools\MakeYourLifeEasier2\other.exe", dir));
        assert!(!refers_to_us(
            r"C:\Tools\ThomasThanos\MakeYourLifeEasier2\other.exe",
            dir
        ));
    }

    #[test]
    fn the_programs_own_name_is_ours_wherever_it_lives() {
        // A portable copy or an older install folder is still this program.
        assert!(refers_to_us(r"C:\Tools\MYLE.exe", Path::new(DIR)));
        assert!(refers_to_us(r"D:\Apps\MakeYourLifeEasier.exe", Path::new(DIR)));
        // Our uninstaller counts only where it lives, inside our folder.
        assert!(refers_to_us(&format!(r"{DIR}\uninstall.exe"), Path::new(DIR)));
    }

    /// `uninstall.exe` is a name most of Windows uses. Matching it by name
    /// would delete another program's cache entry during our uninstall.
    #[test]
    fn another_programs_uninstaller_is_never_ours() {
        let dir = Path::new(DIR);
        assert!(!refers_to_us(r"C:\Program Files\Vendor\uninstall.exe.FriendlyAppName", dir));
        assert!(!refers_to_us(r"C:\Program Files\Vendor\uninstall.exe", dir));
    }

    #[test]
    fn user_assist_names_are_decoded_before_matching() {
        // `C:\Users\Someone\AppData\Local\ThomasThanos\MakeYourLifeEasier\MYLE.exe`
        // through ROT13: the encoded form names nothing on its own, and only
        // the decoded path reveals it is ours.
        let encoded = rot13(&format!(r"{DIR}\MYLE.exe"));
        assert_eq!(rot13(&encoded), format!(r"{DIR}\MYLE.exe"));
        assert!(!refers_to_us(&encoded, Path::new(DIR)), "ROT13 is not a path");
        assert!(refers_to_us(&rot13(&encoded), Path::new(DIR)));
    }

    #[test]
    fn rot13_is_an_involution() {
        for text in ["C:\\Tools\\MYLE.exe", "abc XYZ 123", "MakeYourLifeEasier"] {
            assert_eq!(rot13(&rot13(text)), text);
        }
    }

    #[test]
    fn jump_list_bytes_are_matched_as_utf16() {
        // A compound file holding "C:\...\ThomasThanos\MakeYourLifeEasier\MYLE.exe".
        let path = format!(r"{DIR}\MYLE.exe");
        let text: Vec<u16> = [0x0100u16, 0x0200].into_iter().chain(path.encode_utf16()).collect();
        let bytes: Vec<u8> = text.iter().flat_map(|u| u.to_le_bytes()).collect();
        let needle: Vec<u16> = DIR.encode_utf16().collect();
        assert!(contains_utf16(&bytes, &needle));
        // A different app's jump list does not match.
        let other = "C:\\Program Files\\Vendor\\app.exe".encode_utf16().collect::<Vec<_>>();
        let other_bytes: Vec<u8> = other.iter().flat_map(|u| u.to_le_bytes()).collect();
        assert!(!contains_utf16(&other_bytes, &needle));
        assert!(!contains_utf16(&bytes, &[]), "an empty needle matches nothing");
    }
}
