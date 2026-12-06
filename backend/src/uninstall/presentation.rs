use super::icons::Source as Icon;
use super::inventory::{self, Identity, Record};
use super::{launchers, msi_metadata, sizes};
use serde::Serialize;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DateSource {
    Registry,
    Store,
    WindowsInstaller,
    RegistryKeyUpdated,
    FolderCreated,
    ExecutableCreated,
    DriverDevice,
}

pub fn enrich(record: &mut Record) -> Vec<Icon> {
    let mut icons: Vec<_> = record
        .display
        .icon
        .clone()
        .into_iter()
        .filter(|icon| match icon {
            Icon::File { path, .. } => {
                !path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("msiexec.exe"))
                    && inventory::plain_path(path).is_ok_and(|path| path.is_file())
            }
            Icon::Package(_) | Icon::DeviceClass(_) | Icon::SteamJpeg(_) => true,
        })
        .collect();
    if matches!(record.identity, Identity::Store { .. }) {
        if record.display.installed_on.is_none()
            && let Some(date) = record
                .display
                .package_folder
                .as_deref()
                .and_then(creation_day)
        {
            record.display.installed_on = Some(date);
            record.display.date_source = Some(DateSource::FolderCreated);
        }
        return icons;
    }
    if record.display.component {
        return icons;
    }

    // HDBox products publish their own estimate. The private folder is still
    // measured separately because it may cover a different set of files.
    if record.display.size_bytes.is_some()
        && matches!(record.display.size_source, None | Some(sizes::Source::Registry))
        && record
            .publisher
            .trim_end_matches('.')
            .eq_ignore_ascii_case("Adobe Inc")
        && let Some((exe, args)) = record
            .command
            .as_deref()
            .and_then(inventory::parse_registered_command)
        && let Ok(exe) = inventory::plain_path(&exe)
        && exe.is_file()
        && launchers::adobe_command(record, &exe, &args)
    {
        record.display.size_source = Some(sizes::Source::AdobeInstaller);
    }

    let mut folder = sizes::desktop_folder(record);
    let mut executables = Vec::new();
    if (record.msi.is_some()
        || icons.is_empty()
        || record.display.installed_on.is_none()
        || folder.is_none() && record.display.size_bytes.is_none())
        && let Some(product) = msi_metadata::Product::find(record)
    {
        let verified_product = product.agrees_with(record);
        if verified_product {
            record.display.scope = Some(product.scope());
        }
        if record.display.installed_on.is_none()
            && let Some(date) = product
                .property("InstallDate")
                .and_then(|raw| inventory::installation_day(raw.to_str()?))
        {
            record.display.installed_on = Some(date);
            record.display.date_source = Some(DateSource::WindowsInstaller);
        }
        if folder.is_none() {
            folder = product
                .property("InstallLocation")
                .map(PathBuf::from)
                .filter(|path| {
                    inventory::is_program_root(path)
                        && inventory::plain_path(path).is_ok_and(|path| path.is_dir())
                });
        }
        if icons.is_empty()
            && let Some(icon) = product
                .property("ProductIcon")
                .and_then(|value| inventory::presentation_icon(value.to_str()?))
        {
            icons.push(icon);
        }
        let missing_location = verified_product && folder.is_none() && record.location.is_none();
        if icons.is_empty()
            || folder.is_none() && record.display.size_bytes.is_none()
            || missing_location
        {
            executables = product.executables();
        }
        if missing_location {
            record.display.browsable_folder = msi_program_folder(&executables);
        }
    }
    // The key's last write is what other uninstallers show when no date is registered.
    if record.display.installed_on.is_none()
        && let Some(date) = record.display.key_written_on.clone()
    {
        record.display.installed_on = Some(date);
        record.display.date_source = Some(DateSource::RegistryKeyUpdated);
    }

    if folder.is_none() && record.location.is_none() {
        let mut folders: Vec<_> = record
            .icon
            .as_ref()
            .into_iter()
            .chain(&executables)
            .filter(|path| {
                executable_score(path, &record.name) >= 2
                    && inventory::plain_path(path).is_ok_and(|path| path.is_file())
            })
            .filter_map(|path| inventory::derived_location(Some(path)))
            .filter(|path| sizes::private_measurement_root(path))
            .collect();
        folders.sort();
        folders.dedup_by(|left, right| inventory::same_path(left, right));
        if folders.len() == 1 {
            folder = folders.pop();
        }
    }
    if let Some(root) = folder.as_deref() {
        if icons.is_empty() {
            icons.extend(
                ["app.ico", "icon.ico", "logo.ico", "DisplayIcon.ico"]
                    .into_iter()
                    .map(|name| root.join(name))
                    .filter(|path| inventory::plain_path(path).is_ok_and(|path| path.is_file()))
                    .take(2)
                    .map(|path| Icon::File { path, index: 0 }),
            );
        }
        executables.extend(product_executables(root, &record.name));
    }
    executables.sort_by_cached_key(|path| std::cmp::Reverse(executable_score(path, &record.name)));
    executables.dedup_by(|left, right| inventory::same_path(left, right));
    icons.extend(executables.iter().take(4).map(|path| Icon::File {
        path: path.clone(),
        index: 0,
    }));

    let command = if icons.len() <= 1
        || record.display.installed_on.is_none()
        || record.display.size_bytes.is_none()
    {
        inventory::desktop_command(record)
    } else {
        None
    };
    // The InstallShield registration identifies this directory by its own product GUID.
    let installshield = command
        .as_ref()
        .filter(|_| folder.is_none())
        .and_then(|(exe, args, _)| {
            let resolved = inventory::plain_path(exe).ok()?;
            launchers::installshield_command(record, &resolved, args)
                .then(|| exe.parent().map(Path::to_path_buf))
                .flatten()
        });
    if let Some(path) = installshield {
        if record.display.installed_on.is_none()
            && let Some(date) = creation_day(&path)
        {
            record.display.installed_on = Some(date);
            record.display.date_source = Some(DateSource::FolderCreated);
        }
        record.display.measured_folder = Some((path, sizes::Source::InstallerFolder));
    } else if let Some(path) = folder.as_ref() {
        record.display.measured_folder = Some((path.clone(), sizes::Source::InstallFolder));
    }
    let uninstaller = command
        .as_ref()
        .filter(|(_, _, launcher)| launcher.is_none())
        .map(|(exe, _, _)| exe);
    if let Some(exe) = uninstaller
        && record
            .display
            .measured_folder
            .as_ref()
            .is_some_and(|(root, _)| inventory::within(exe, root))
    {
        icons.push(Icon::File {
            path: exe.clone(),
            index: 0,
        });
    }

    if record.display.installed_on.is_none() {
        let actual_folder = folder.as_deref().or_else(|| {
            matches!(record.identity, Identity::Steam { .. })
                .then_some(record.location.as_deref())
                .flatten()
        });
        let estimate = actual_folder
            .and_then(creation_day)
            .map(|date| (date, DateSource::FolderCreated))
            .or_else(|| {
                // A shared launcher or installer can have been installed on a different day.
                let exe = uninstaller
                    .filter(|exe| actual_folder.is_some_and(|root| inventory::within(exe, root)))?;
                creation_day(exe).map(|date| (date, DateSource::ExecutableCreated))
            })
            .or_else(|| {
                let (exe, args, _) = command.as_ref()?;
                let resolved = inventory::plain_path(exe).ok()?;
                if !inventory::cached_bundle_command(record, &resolved, args) {
                    return None;
                }
                creation_day(exe).map(|date| (date, DateSource::ExecutableCreated))
            })
            .or_else(|| {
                executables
                    .first()
                    .and_then(|path| creation_day(path))
                    .map(|date| (date, DateSource::ExecutableCreated))
            });
        if let Some((date, source)) = estimate {
            record.display.installed_on = Some(date);
            record.display.date_source = Some(source);
        }
    }
    icons
}

pub(super) fn name_key(text: &str) -> String {
    text.split(['(', '（'])
        .next()
        .unwrap_or(text)
        .split_whitespace()
        .take_while(|word| {
            !(word.contains('.') && word.as_bytes().first().is_some_and(u8::is_ascii_digit))
        })
        .flat_map(str::chars)
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn executable_score(path: &Path, product: &str) -> u8 {
    let Some(stem) = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(name_key)
    else {
        return 0;
    };
    let app = name_key(product);
    if stem.is_empty()
        || stem.starts_with("unins")
        || ["setup", "update", "msiexec"].contains(&stem.as_str())
    {
        return 0;
    }
    if stem == app {
        return 3;
    }
    if stem.len().min(app.len()) >= 4 && (stem.starts_with(&app) || app.starts_with(&stem)) {
        return 2;
    }
    1
}

/// Navigation can use a common parent of verified MSI executables even when
/// their filenames don't resemble the product name (for example 7zFM.exe).
fn msi_program_folder(executables: &[PathBuf]) -> Option<PathBuf> {
    let (first, rest) = executables.split_first()?;
    let folder = inventory::derived_location(Some(first))?;
    if !sizes::private_measurement_root(&folder) {
        return None;
    }
    rest.iter()
        .all(|path| {
            path.parent()
                .is_some_and(|parent| inventory::same_path(&folder, parent))
        })
        .then_some(folder)
}

fn product_executables(root: &Path, product: &str) -> Vec<PathBuf> {
    if inventory::plain_path(root).is_err() {
        return Vec::new();
    }
    [root.to_path_buf(), root.join("bin")]
        .into_iter()
        .filter(|dir| inventory::plain_path(dir).is_ok())
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flat_map(|entries| entries.take(256).flatten())
        .filter_map(|entry| {
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                || executable_score(&path, product) < 2
                || !inventory::plain_path(&path).is_ok_and(|path| path.is_file())
            {
                return None;
            }
            Some(path)
        })
        .take(8)
        .collect()
}

pub(super) fn creation_day(path: &Path) -> Option<String> {
    inventory::plain_path(path).ok()?;
    let ticks = std::fs::symlink_metadata(path).ok()?.creation_time();
    local_file_time_day(FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    })
}

pub(super) fn local_file_time_day(time: FILETIME) -> Option<String> {
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    if unsafe { FileTimeToSystemTime(&time, &mut utc) } == 0
        || unsafe { SystemTimeToTzSpecificLocalTimeEx(null(), &utc, &mut local) } == 0
        || local.wYear < 1980
    {
        return None;
    }
    inventory::installation_day(&format!(
        "{:04}-{:02}-{:02}",
        local.wYear, local.wMonth, local.wDay
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msi_navigation_requires_a_single_private_program_folder() {
        let root = Path::new(r"C:\Program Files\Example App");
        let mut files = vec![root.join("app.exe"), root.join("helper.exe")];
        assert_eq!(msi_program_folder(&files).as_deref(), Some(root));
        files.push(PathBuf::from(r"C:\Program Files\Another App\app.exe"));
        assert!(msi_program_folder(&files).is_none());
        assert!(msi_program_folder(&[PathBuf::from(r"C:\Windows\System32\app.exe")]).is_none());
    }

    #[test]
    #[ignore = "reads the locally installed 7-Zip MSI product"]
    fn local_seven_zip_has_an_installation_folder_without_an_arp_location() {
        let mut record = inventory::desktop()
            .unwrap()
            .into_iter()
            .find(|app| app.name.starts_with("7-Zip ") && app.msi.is_some())
            .expect("installed 7-Zip MSI product");
        enrich(&mut record);
        let row = record.summary();
        let location = row.location.or(row.files_location).expect("7-Zip folder");
        assert!(location.join("7zFM.exe").is_file(), "{location:?}");
    }

    #[test]
    #[ignore = "reads the exact installed products shown in the local screenshot"]
    fn screenshot_apps_get_native_icons_and_source_labeled_dates() {
        let mut records = inventory::desktop().unwrap();
        for name in ["7-Zip 26.06 (x64 edition)", "AltServer"] {
            let record = records
                .iter_mut()
                .find(|record| record.name == name)
                .expect(name);
            let original = record.clone();
            let icons = enrich(record);
            assert!(
                icons.iter().any(|icon| icon.read().is_some()),
                "{name} should have an icon"
            );
            assert!(record.same_registration(&original));
        }
        let photoshop = records
            .iter_mut()
            .find(|record| record.name == "Adobe Photoshop 2026")
            .unwrap();
        enrich(photoshop);
        assert_eq!(
            photoshop.display.installed_on.as_deref(),
            Some("2026-10-29")
        );
        assert_eq!(photoshop.summary().date_source, Some(DateSource::Registry));

        for name in [
            "Adobe Creative Cloud",
            "Antigravity 2.36.0",
            "AnycubicSlicerNext 2.0.0.3",
            "AnyDesk",
        ] {
            let record = records
                .iter_mut()
                .find(|record| record.name == name)
                .expect(name);
            enrich(record);
            assert!(
                record.summary().installed_on.is_some(),
                "missing date for {name}"
            );
        }
    }
}
