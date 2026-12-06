use super::cleanup::{self, Candidate, Target, file_identity};
use super::inventory::{self, Record};
use super::launchers;
use crate::storage::known_folder;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::os::windows::{ffi::OsStringExt, fs::MetadataExt};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{HSTRING, Interface};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs};

fn locations() -> impl Iterator<Item = (PathBuf, bool)> {
    [(&FOLDERID_Desktop, false), (&FOLDERID_Programs, true)]
        .into_iter()
        .filter_map(|(folder, recursive)| Some((known_folder(folder)?, recursive)))
}

pub fn hash(path: &Path) -> Option<[u8; 32]> {
    Some(Sha256::digest(contents(path)?).into())
}

fn contents(path: &Path) -> Option<Vec<u8>> {
    const LIMIT: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= LIMIT).then_some(bytes)
}

pub(super) fn load_link(path: &Path) -> Option<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        Some(link)
    }
}

pub(super) fn link_target(link: &IShellLinkW) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    // Read the stored path without resolving or opening the destination.
    unsafe {
        link.GetPath(&mut buffer, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    let raw = std::ffi::OsString::from_wide(&buffer[..end]);
    inventory::local_path(Path::new(&raw))
}

fn target(path: &Path) -> Option<PathBuf> {
    link_target(&load_link(path)?)
}

#[derive(Clone, Copy)]
enum Reference<'a> {
    Executable(&'a Path),
    Steam(u32),
}

fn steam_url(bytes: &[u8], app_id: u32) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    if !lines
        .next()
        .is_some_and(|header| header.eq_ignore_ascii_case("[InternetShortcut]"))
    {
        return false;
    }
    let mut url = None;
    for line in lines {
        if line.starts_with('[') {
            return false;
        }
        if let Some((name, value)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case("URL")
            && url.replace(value.trim()).is_some()
        {
            return false;
        }
    }
    url.is_some_and(|value| value == format!("steam://rungameid/{app_id}"))
}

fn matching_hash(path: &Path, reference: Reference<'_>) -> Option<[u8; 32]> {
    let extension = match reference {
        Reference::Executable(_) => "lnk",
        Reference::Steam(_) => "url",
    };
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        || !inventory::plain_path(path).ok()?.is_file()
    {
        return None;
    }
    match reference {
        Reference::Executable(exe) => {
            let before = hash(path)?;
            (inventory::same_path(&target(path)?, exe) && hash(path) == Some(before))
                .then_some(before)
        }
        Reference::Steam(app_id) => {
            let bytes = contents(path)?;
            steam_url(&bytes, app_id).then(|| Sha256::digest(bytes).into())
        }
    }
}

pub fn find(exe: &Path, results: &mut Vec<Candidate>) {
    scan(Reference::Executable(exe), results);
}

pub fn find_steam(record: &Record, results: &mut Vec<Candidate>) {
    if let Some(app_id) = launchers::steam_id(record) {
        scan(Reference::Steam(app_id), results);
    }
}

fn scan(reference: Reference<'_>, results: &mut Vec<Candidate>) {
    const MAX_ENTRIES: usize = 2400;
    const MAX_MATCHES: usize = 100;
    let _com = crate::disk_analyzer::delete::Com::init();
    let detail = match reference {
        Reference::Executable(exe) => format!(
            "This shortcut points to the removed executable {}.",
            exe.display()
        ),
        Reference::Steam(app_id) => {
            format!("This shortcut launches the removed Steam App ID {app_id}.")
        }
    };
    let initial_count = results.len();
    for (root, recursive) in locations() {
        let Ok(root_id) = file_identity(&root) else {
            continue;
        };
        let mut pending = vec![root.clone()];
        let mut remaining = MAX_ENTRIES;
        while let Some(dir) = pending.pop() {
            if remaining == 0 || inventory::plain_path(&dir).is_err() {
                continue;
            }
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for entry in entries.take(remaining).flatten() {
                remaining -= 1;
                let Ok(meta) = entry.metadata() else { continue };
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    continue;
                }
                let path = entry.path();
                if meta.is_dir() && recursive {
                    pending.push(path);
                } else if meta.is_file()
                    && let Some(shortcut_hash) = matching_hash(&path, reference)
                    && let Ok(identity) = file_identity(&path)
                {
                    results.push(Candidate::new(
                        path.display().to_string(),
                        detail.clone(),
                        Some(Target::File {
                            path,
                            root: root.clone(),
                            root_id: root_id.clone(),
                            identity,
                            shortcut_hash: Some(shortcut_hash),
                        }),
                    ));
                    if results.len() - initial_count >= MAX_MATCHES {
                        return;
                    }
                }
            }
        }
    }
}

pub fn permits_recycle(
    record: &Record,
    current: &[Record],
    root: &Path,
    path: &Path,
    expected: &[u8; 32],
) -> bool {
    let permitted_location = locations().any(|(folder, recursive)| {
        inventory::same_path(root, &folder)
            && if recursive {
                inventory::within(path, &folder)
            } else {
                path.parent()
                    .is_some_and(|parent| inventory::same_path(parent, &folder))
            }
    });
    if !permitted_location {
        return false;
    }
    let Some(reference) = (if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("url"))
    {
        launchers::steam_id(record)
            .filter(|id| {
                !current
                    .iter()
                    .any(|other| launchers::steam_id(other) == Some(*id))
            })
            .map(Reference::Steam)
    } else {
        cleanup::root(record)
            .filter(|root| !cleanup::owned_by_other(root, current))
            .and_then(|root| cleanup::registered_executable(record, &root))
            .filter(|exe| inventory::missing_on_local_drive(exe))
            .map(Reference::Executable)
    }) else {
        return false;
    };
    let _com = crate::disk_analyzer::delete::Com::init();
    matching_hash(path, reference).as_ref() == Some(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_link_matches_its_exact_target_even_after_that_target_disappears() {
        // ShellLink can spell a short TEMP path with its long names.
        let dir = super::super::leftovers::long_temp_dir().join(format!("myle-shortcut-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("App.exe");
        fs::write(&exe, b"fixture").unwrap();
        let path = dir.join("An unrelated display name.lnk");
        let _com = crate::disk_analyzer::delete::Com::init();
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(&HSTRING::from(exe.as_os_str())).unwrap();
            link.cast::<IPersistFile>()
                .unwrap()
                .Save(&HSTRING::from(path.as_os_str()), true)
                .unwrap();
        }
        fs::remove_file(&exe).unwrap();
        let stored_target = target(&path);
        let matched = matching_hash(&path, Reference::Executable(&exe));
        let neighbor = matching_hash(&path, Reference::Executable(&dir.join("AppHelper.exe")));
        fs::remove_dir_all(dir).unwrap();
        assert!(matched.is_some(), "expected {exe:?}, shortcut stored {stored_target:?}");
        assert_eq!(neighbor, None);
    }

    #[test]
    fn a_steam_shortcut_matches_only_the_exact_launch_app_id() {
        let url = b"[InternetShortcut]\r\nURL=steam://rungameid/3240220\r\nIDList=\r\n";
        assert!(steam_url(url, 3240220));
        assert!(!steam_url(url, 324022));
        assert!(!steam_url(
            b"[InternetShortcut]\nURL=steam://uninstall/3240220",
            3240220
        ));
        assert!(!steam_url(
            b"[InternetShortcut]\nURL=steam://rungameid/3240220\nURL=https://example.com",
            3240220
        ));
    }
}
