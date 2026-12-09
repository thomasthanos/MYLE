use super::{Finding, Target, scans::finding, sys};
use std::collections::{BTreeMap, HashSet};
use std::io::{self, ErrorKind};
use uuid::Uuid;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86,
};
use winreg::RegKey;
use winreg::enums::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

const INTERFACES: &str = r"Software\Classes\Interface";
const TYPE_LIBRARIES: &str = r"Software\Classes\TypeLib";
const VMWARE_DISK_LIBRARY: Uuid = Uuid::from_u128(0x68c57a6a_2f94_4d7a_a1f9_3433c46e6d0f);
const BRAVE_SETTINGS: &str = r"Software\BraveSoftware";

#[derive(Clone, Copy)]
struct View {
    hive: &'static str,
    flag: u32,
}

const VIEWS: [View; 4] = [
    View {
        hive: "HKLM",
        flag: KEY_WOW64_64KEY,
    },
    View {
        hive: "HKLM",
        flag: KEY_WOW64_32KEY,
    },
    View {
        hive: "HKCU",
        flag: KEY_WOW64_64KEY,
    },
    View {
        hive: "HKCU",
        flag: KEY_WOW64_32KEY,
    },
];

impl View {
    fn open(self, path: &str, access: u32) -> io::Result<RegKey> {
        sys::root(self.hive).open_subkey_with_flags(path, access | self.flag)
    }

    fn interface_path(self, iid: Uuid) -> String {
        let bits = if self.flag == KEY_WOW64_64KEY { 64 } else { 32 };
        format!(r"{} ({bits}-bit)\{INTERFACES}\{}", self.hive, iid.braced())
    }
}

struct Interface {
    name: String,
    path: String,
}

fn registry_guid(text: &str) -> Option<Uuid> {
    let text = text.trim();
    Uuid::try_parse(text.strip_prefix('{')?.strip_suffix('}')?).ok()
}

fn referenced_library(interfaces: &RegKey, view: View, key: &str) -> Option<Uuid> {
    let reference = interfaces
        .open_subkey_with_flags(format!(r"{key}\TypeLib"), KEY_QUERY_VALUE | view.flag)
        .ok()?;
    registry_guid(&sys::string(&reference, "")?)
}

fn missing_library(library: Uuid) -> bool {
    let path = format!(r"{TYPE_LIBRARIES}\{}", library.braced());
    // A type library available through either hive or bitness may still serve this interface.
    VIEWS.into_iter().all(|view| {
        view.open(&path, KEY_QUERY_VALUE)
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
    })
}

pub(super) fn vmware_interfaces() -> Option<(Finding, Target)> {
    if !missing_library(VMWARE_DISK_LIBRARY) {
        return None;
    }
    let mut matches = BTreeMap::new();
    for view in VIEWS {
        let Ok(interfaces) = view.open(INTERFACES, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE) else {
            continue;
        };
        let Ok(info) = interfaces.query_info() else {
            continue;
        };
        for key in interfaces
            .enum_keys()
            .take(info.sub_keys as usize)
            .flatten()
        {
            let Some(iid) = registry_guid(&key) else {
                continue;
            };
            if referenced_library(&interfaces, view, &key) != Some(VMWARE_DISK_LIBRARY) {
                continue;
            }
            matches.entry(iid).or_insert_with(|| {
                let name = interfaces
                    .open_subkey_with_flags(&key, KEY_QUERY_VALUE | view.flag)
                    .ok()
                    .and_then(|entry| sys::string(&entry, ""))
                    .map(|name| name.trim().chars().take(80).collect())
                    .unwrap_or_else(|| iid.braced().to_string());
                Interface {
                    name,
                    path: view.interface_path(iid),
                }
            });
        }
    }
    vmware_finding(matches)
}

fn vmware_finding(interfaces: BTreeMap<Uuid, Interface>) -> Option<(Finding, Target)> {
    let first = interfaces.values().next()?;
    let examples = interfaces
        .values()
        .take(3)
        .map(|item| item.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let count = interfaces.len();
    let mut item = finding("leftovers", "VMware Workstation COM interfaces");
    item.path = Some(first.path.clone());
    item.detail = format!(
        "The interfaces ({count} distinct IDs) refer to missing type library {}. Interfaces include {examples}.",
        VMWARE_DISK_LIBRARY.braced()
    );
    item.flags.push("Registry finding".into());
    item.review_reason = Some("The interface registrations are in a shared Windows Registry area. Removing them requires additional ownership evidence.".into());
    Some((item, Target::Info))
}

pub(super) fn brave_settings(active: &HashSet<String>) -> Option<(Finding, Target)> {
    if active.iter().any(|name| {
        name == "brave" || name.starts_with("bravebrowser") || name.starts_with("bravesoftware")
    }) {
        return None;
    }
    let roots: Vec<_> = [
        &FOLDERID_LocalAppData,
        &FOLDERID_ProgramFiles,
        &FOLDERID_ProgramFilesX86,
    ]
    .into_iter()
    .filter_map(crate::storage::known_folder)
    .map(|root| root.join("BraveSoftware"))
    .collect();
    if roots.is_empty()
        || roots.iter().any(|root| {
            [
                "Brave-Browser",
                "Brave-Browser-Beta",
                "Brave-Browser-Nightly",
                "Brave-Browser-Dev",
            ]
            .into_iter()
            .any(|channel| {
                sys::path_status(&root.join(channel).join(r"Application\brave.exe"), false)
                    != sys::Presence::Missing
            })
        })
    {
        return None;
    }
    let key = sys::root("HKCU")
        .open_subkey_with_flags(BRAVE_SETTINGS, KEY_QUERY_VALUE | KEY_WOW64_64KEY)
        .ok()?;
    let info = key.query_info().ok()?;
    let mut item = finding("leftovers", "Brave settings in the Registry");
    item.path = Some(format!(r"HKCU\{BRAVE_SETTINGS}"));
    item.detail = format!(
        "Brave settings remain in this Windows profile after checking its standard installation locations. The key holds {} direct subkeys and {} values. Browser channels can share these settings.",
        info.sub_keys, info.values
    );
    item.flags.push("Registry finding".into());
    Some((item, Target::Info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_com_library_is_reported_once_and_has_no_cleanup_action() {
        let iid = Uuid::from_u128(1);
        let interfaces = [
            (
                iid,
                Interface {
                    name: "IDiskLibPartition".into(),
                    path: VIEWS[0].interface_path(iid),
                },
            ),
            (
                Uuid::from_u128(2),
                Interface {
                    name: "IVMXCreator".into(),
                    path: VIEWS[0].interface_path(Uuid::from_u128(2)),
                },
            ),
        ]
        .into_iter()
        .collect();
        let (item, target) = vmware_finding(interfaces).expect("one library group");
        assert!(item.title.contains("VMware Workstation"));
        assert!(item.detail.contains("2 distinct IDs"));
        assert!(item.actions.is_empty() && item.cleanup_action.is_none());
        assert!(matches!(target, Target::Info));
    }
}
