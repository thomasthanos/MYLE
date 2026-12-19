//! OBS can have a Steam entry and an NSIS entry for the same folder, plus an
//! older install in Program Files after its single Windows entry was replaced.
use super::inventory::{self, Identity, Record, Scope, View};
use super::{cleanup, launchers, removal, revision, steam_cleanup, vendor_trust};
use serde::{Deserialize, Serialize};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;

pub(super) const STEAM_ID: u32 = 1905180;
pub(super) const NAME: &str = "OBS Studio";
const EXE: &str = r"bin\64bit\obs64.exe";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Companion {
    pub view: View,
    pub expected: String,
    #[serde(skip)]
    pub version: String,
}

pub(super) fn windows_key() -> String {
    format!("{}\\{NAME}", inventory::UNINSTALL)
}

fn is_obs_registration(record: &Record) -> bool {
    matches!(&record.identity, Identity::Desktop { scope: Scope::Machine, key, .. }
        if key.eq_ignore_ascii_case(&windows_key()))
        && !record.protected
        && !record.display.component
        && record.name.eq_ignore_ascii_case(NAME)
        && record.publisher.eq_ignore_ascii_case("OBS Project")
}

pub(super) fn registration_matches_folder(record: &Record, root: &Path) -> bool {
    let Some((uninstaller, args)) = record
        .command
        .as_deref()
        .and_then(inventory::parse_registered_command)
    else {
        return false;
    };
    is_obs_registration(record)
        && args.is_empty()
        && inventory::same_path(&uninstaller, &root.join("uninstall.exe"))
        && record
            .location
            .as_deref()
            .is_none_or(|location| inventory::same_path(location, root))
        && record
            .icon
            .as_deref()
            .is_some_and(|icon| inventory::same_path(icon, &root.join(EXE)))
}

pub(super) fn complete_inventory(records: &mut Vec<Record>) {
    if let [steam] = records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| {
            (launchers::steam_id(record) == Some(STEAM_ID)
                && matches!(
                    record.identity,
                    Identity::Desktop {
                        scope: Scope::Machine,
                        ..
                    }
                )
                && record.name.eq_ignore_ascii_case(NAME)
                && record.publisher.eq_ignore_ascii_case("OBS Project"))
            .then_some(index)
        })
        .collect::<Vec<_>>()
        .as_slice()
        && let Some(root) = steam_cleanup::location(&records[*steam])
        && let [(other, companion)] = records
            .iter()
            .enumerate()
            .filter_map(|(index, record)| {
                if !registration_matches_folder(record, root) {
                    return None;
                }
                let Identity::Desktop { view, .. } = record.identity else {
                    return None;
                };
                Some((
                    index,
                    Companion {
                        view,
                        expected: revision(record),
                        version: record.version.clone(),
                    },
                ))
            })
            .collect::<Vec<_>>()
            .as_slice()
    {
        records[*steam].display.obs_companion = Some(companion.clone());
        records.remove(*other);
    }
    if let Some(record) = folder_record(records) {
        records.push(record);
    }
}

fn default_folder() -> Option<PathBuf> {
    crate::storage::known_folder(&FOLDERID_ProgramFiles).map(|p| p.join("obs-studio"))
}

fn folder_record(records: &[Record]) -> Option<Record> {
    let root = default_folder()?;
    let icon = root.join(EXE);
    if records
        .iter()
        .any(|record| registration_matches_folder(record, &root))
        || cleanup::owned_by_other(&root, records)
        || ![icon.as_path(), &root.join("uninstall.exe")]
            .iter()
            .all(|path| inventory::plain_path(path).is_ok_and(|p| p.is_file()))
    {
        return None;
    }
    let version = file_version(&icon)?;
    Some(Record {
        identity: Identity::ObsFolder { root: root.clone() },
        name: NAME.into(),
        publisher: "OBS Project".into(),
        version,
        location: Some(root.clone()),
        icon: Some(icon.clone()),
        command: None,
        msi: None,
        winget: None,
        protected: false,
        display: inventory::DisplayDetails {
            installed_on: super::presentation::creation_day(&root),
            date_source: Some(super::presentation::DateSource::FolderCreated),
            icon: Some(super::icons::Source::File {
                path: icon,
                index: 0,
            }),
            ..Default::default()
        },
    })
}

pub(super) fn file_version(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 1_048_576 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut version = std::ptr::null_mut();
        let mut length = 0;
        if VerQueryValueW(
            data.as_ptr().cast(),
            [92u16, 0].as_ptr(),
            &mut version,
            &mut length,
        ) == 0
            || version.is_null()
            || length < size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return None;
        }
        let fields = version.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        Some(format!(
            "{}.{}.{}",
            fields.dwFileVersionMS >> 16,
            fields.dwFileVersionMS & 0xFFFF,
            fields.dwFileVersionLS >> 16
        ))
    }
}

pub(super) fn recycle(
    expected: cleanup::FileIdentity,
    expected_record: &str,
) -> Result<i32, String> {
    if try_recycle(expected, expected_record)? {
        Ok(0)
    } else {
        Err("Windows needs administrator rights to move the OBS installation.".into())
    }
}

pub(super) fn try_recycle(
    expected: cleanup::FileIdentity,
    expected_record: &str,
) -> Result<bool, String> {
    let all = inventory::desktop()?;
    let root = default_folder().ok_or("The OBS installation folder is unavailable.")?;
    let record = all
        .iter()
        .find(|r| {
            matches!(r.identity, Identity::ObsFolder { .. }) && revision(r) == expected_record
        })
        .ok_or("The OBS folder changed. Refresh Installed Apps.")?;
    let _signed = vendor_trust::pin_signed(&root.join(EXE), "OBS Project, LLC")?;
    drop(_signed); // The folder must be able to move into the Recycle Bin.
    let others: Vec<_> = all
        .iter()
        .filter(|r| r.identity != record.identity)
        .cloned()
        .collect();
    let expected_record = expected_record.to_owned();
    use removal::Outcome;
    match removal::remove_path_checked(
        &root,
        &expected,
        true,
        &super::leftovers::guard::Places::of_this_pc(),
        &others,
        move || {
            inventory::desktop().is_ok_and(|records| {
                records.iter().any(|r| {
                    matches!(r.identity, Identity::ObsFolder { .. })
                        && revision(r) == expected_record
                })
            })
        },
    )
    .outcome
    {
        Outcome::Recycled => Ok(true),
        Outcome::NeedsAdmin => Ok(false),
        Outcome::TooLargeForBin => Err("The OBS folder is too large for the Recycle Bin.".into()),
        Outcome::Failed(reason) => Err(reason),
        _ => Err("Windows could not move the OBS folder to the Recycle Bin.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obs_windows_registration_must_target_the_same_installation_root() {
        let steam = Path::new(r"D:\SteamLibrary\steamapps\common\OBS Studio");
        let separate = Path::new(r"C:\Program Files\obs-studio");
        let mut record = Record {
            identity: Identity::Desktop {
                scope: Scope::Machine,
                view: View::Registry32,
                key: windows_key(),
            },
            name: NAME.into(),
            publisher: "OBS Project".into(),
            version: "33.0.3".into(),
            location: None,
            icon: Some(steam.join(EXE)),
            command: Some(format!(r#""{}""#, steam.join("uninstall.exe").display())),
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        assert!(registration_matches_folder(&record, steam));
        assert!(!registration_matches_folder(&record, separate));
        record.icon = Some(separate.join(EXE));
        assert!(!registration_matches_folder(&record, steam));
    }
}
