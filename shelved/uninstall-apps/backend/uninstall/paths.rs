use super::inventory;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetVolumeNameForVolumeMountPointW, QueryDosDeviceW,
};

fn strip_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    text.get(..prefix.len())?
        .eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

fn remove_namespace(path: &str) -> (&str, bool) {
    [r"\??\", r"\\?\", r"\DosDevices\"]
        .iter()
        .find_map(|prefix| strip_prefix(path, prefix))
        .map_or((path, false), |plain| (plain, true))
}

fn native_volume(path: &str) -> bool {
    strip_prefix(path, r"\Device\HarddiskVolume")
        .and_then(|tail| tail.split('\\').next())
        .is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn volume_guid(path: &str) -> bool {
    strip_prefix(path, "Volume{")
        .and_then(|tail| tail.split_once('}'))
        .is_some_and(|(guid, tail)| uuid::Uuid::parse_str(guid).is_ok() && tail.starts_with('\\'))
}

/// A snapshot of volume aliases for local drives with drive letters. The first
/// entry returned by QueryDosDevice is the current mapping.
pub(super) fn drive_mappings() -> Vec<(String, char)> {
    let mut mappings = Vec::new();
    for drive in 'A'..='Z' {
        let mount = [drive as u16, ':' as u16, '\\' as u16, 0];
        // DRIVE_REMOVABLE and DRIVE_FIXED. Network and optical drives have no
        // place in the local filesystem aliases used for uninstall evidence.
        if !matches!(unsafe { GetDriveTypeW(mount.as_ptr()) }, 2 | 3) {
            continue;
        }
        let letter = [drive as u16, ':' as u16, 0];
        let mut target = [0u16; 512];
        // The name is NUL-terminated and the buffer length is in UTF-16 units.
        if unsafe { QueryDosDeviceW(letter.as_ptr(), target.as_mut_ptr(), target.len() as u32) }
            != 0
            && let Some(end) = target.iter().position(|&unit| unit == 0)
            && let Ok(device) = String::from_utf16(&target[..end])
            && native_volume(&device)
        {
            mappings.push((device, drive));
        }
        let mut volume = [0u16; 64];
        // Windows writes a NUL-terminated \\?\Volume{GUID}\ name on success.
        if unsafe {
            GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            )
        } != 0
            && let Some(end) = volume.iter().position(|&unit| unit == 0)
            && let Ok(volume) = String::from_utf16(&volume[..end])
            && let Some(alias) = strip_prefix(&volume, r"\\?\").filter(|alias| volume_guid(alias))
        {
            mappings.push((alias.trim_end_matches('\\').to_owned(), drive));
        }
    }
    mappings
}

pub(super) fn normalize(path: &str, mappings: &[(String, char)]) -> Option<PathBuf> {
    if path.contains(['\0', '\r', '\n']) || path.split(['\\', '/']).any(|part| part == "..") {
        return None;
    }
    let (path, namespaced) = remove_namespace(path);
    if let Some(path) = inventory::local_path(Path::new(path)) {
        return Some(path);
    }
    if !native_volume(path) && !(namespaced && volume_guid(path)) {
        return None;
    }
    mappings.iter().find_map(|(alias, letter)| {
        let tail = strip_prefix(path, alias)?.strip_prefix('\\')?;
        inventory::local_path(Path::new(&format!(r"{letter}:\{tail}")))
    })
}

pub(super) fn normalize_on_this_pc(path: &str) -> Option<PathBuf> {
    normalize(path, &[]).or_else(|| {
        let (alias, namespaced) = remove_namespace(path);
        (native_volume(alias) || namespaced && volume_guid(alias))
            .then(|| normalize(path, &drive_mappings()))
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_windows_aliases_on_their_own_volume() {
        let aliases = [
            (r"\Device\HarddiskVolume4".into(), 'C'),
            (r"\Device\HarddiskVolume42".into(), 'D'),
            ("Volume{894d6bc0-94c3-478d-befe-66619d414a82}".into(), 'D'),
        ];
        for path in [
            r"\device\harddiskvolume42\Example\filter.sys",
            r"\??\Volume{894d6bc0-94c3-478d-befe-66619d414a82}\Example\filter.sys",
            r"\\?\D:\Example\filter.sys",
            r"\DosDevices\D:\Example\filter.sys",
        ] {
            assert_eq!(
                normalize(path, &aliases),
                Some(PathBuf::from(r"D:\Example\filter.sys")),
                "{path}"
            );
        }
        for path in [
            r"\Device\HarddiskVolume420\Example\filter.sys",
            r"\Device\HarddiskVolume42\Example\..\filter.sys",
            r"\\?\GLOBALROOT\Device\HarddiskVolume42\filter.sys",
            r"\\?\UNC\server\share\Example\filter.sys",
            r"D:\Example\filter.sys:stream",
            r"Volume{894d6bc0-94c3-478d-befe-66619d414a82}\Example\filter.sys",
        ] {
            assert_eq!(normalize(path, &aliases), None, "{path}");
        }
    }
}
