//! Recoverable removal of leftovers that Windows won't recycle.
use super::cleanup::{self, FileIdentity};
use super::history::{self, Change};
use super::inventory::Record;
use super::leftovers::guard::{self, Places};
use crate::apps::custom::lock_directory;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_RENAME_INFO, FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfo, SetFileInformationByHandle,
};

pub(super) const MOVED: &str = "The Recycle Bin couldn't take this item. MYLE moved it to a local backup. Use Restore backup to put it back.";

fn backup(change: &Change, create: bool) -> Result<(PathBuf, Vec<File>), String> {
    let uid = |id: &str| uuid::Uuid::parse_str(id).map(|id| id.simple().to_string())
        .map_err(|_| "The backup record has an invalid ID.".to_owned());
    let root = history::backups_root()?;
    let dir = root.join(uid(&change.job_id)?);
    let path = dir.join(format!("leftover-{}", uid(&change.id)?));
    let mut held = cleanup::hold_parent_directories(&root)?;
    for folder in [&root, &dir] {
        if create {
            match std::fs::create_dir(folder) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("Couldn't create MYLE's backup folder: {error}")),
            }
        }
        held.push(lock_directory(folder)?);
    }
    Ok((path, held))
}

fn original(change: &Change) -> Result<(&Path, &FileIdentity), String> {
    change.file.as_ref().map(|(path, identity)| (path.as_path(), identity))
        .ok_or_else(|| "The backup record has no original file.".into())
}

pub(super) fn remove(
    change: &Change, places: &Places, others: &[Record], can_move: impl FnOnce(&Path) -> bool,
) -> Result<(), String> {
    let (path, identity) = original(change)?;
    let _parents = cleanup::hold_parent_directories(path)?;
    guard::check_path(path, places, None)?;
    if cleanup::owned_by_other(path, others) {
        return Err("Another installed app uses this item. MYLE kept it.".into());
    }
    let (to, _backup_dirs) = backup(change, true)?;
    if !can_move(path) {
        return Err("The app data changed since the scan. MYLE kept it.".into());
    }
    move_checked(path, &to, identity)
}

pub(super) fn contains(change: &Change) -> bool {
    let Ok((_, expected)) = original(change) else { return false };
    let Ok((path, _held)) = backup(change, false) else { return false };
    cleanup::file_identity(&path).is_ok_and(|found| found == *expected)
}

pub(super) fn restore(change: &Change, places: &Places) -> Result<(), String> {
    let (to, identity) = original(change)?;
    let _parents = cleanup::hold_parent_directories(to)?;
    guard::check_path(to, places, None)?;
    let (from, _backup_dirs) = backup(change, false)?;
    if cleanup::file_identity(to).is_ok_and(|found| found == *identity)
        && std::fs::symlink_metadata(&from).is_err_and(|error| error.kind() == ErrorKind::NotFound)
    {
        return Ok(());
    }
    move_checked(&from, to, identity)
}

/// Rename the inspected object itself, on the same volume, without overwriting.
/// The caller holds both sets of parent folders until this returns.
fn move_checked(from: &Path, to: &Path, identity: &FileIdentity) -> Result<(), String> {
    let opened = OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(from)
        .map_err(|error| format!("Windows couldn't open the item: {error}"))?;
    if cleanup::file_identity_of(&opened)? != *identity {
        return Err("A different item now uses this path. Scan again.".into());
    }
    let wide: Vec<u16> = to.as_os_str().encode_wide().collect();
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = offset + (wide.len() + 1) * size_of::<u16>();
    let mut buffer = vec![0u64; size.div_ceil(size_of::<u64>())];
    // SAFETY: the aligned buffer holds the header and the full UTF-16 destination.
    let renamed = unsafe {
        let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).RootDirectory = std::ptr::null_mut();
        (*info).FileNameLength = (wide.len() * size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), (&raw mut (*info).FileName).cast::<u16>(), wide.len());
        SetFileInformationByHandle(opened.as_raw_handle(), FileRenameInfo, buffer.as_ptr().cast(), size as u32)
    };
    if renamed == 0 {
        return Err(format!("Windows couldn't move the item without replacing anything: {}", io::Error::last_os_error()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_with_long_nested_paths_moves_and_restores_without_overwriting() {
        let root = super::super::leftovers::long_temp_dir().join(format!("myle-file-backup-{}", uuid::Uuid::new_v4().simple()));
        let source = root.join("app-profile");
        let backup = root.join("backup");
        let child = PathBuf::from("Partitions").join("a".repeat(90)).join("b".repeat(170));
        let long_file = source.join(&child);
        assert!(long_file.as_os_str().len() > 260);
        std::fs::create_dir_all(long_file.parent().unwrap()).unwrap();
        std::fs::write(&long_file, b"saved app data").unwrap();
        let identity = cleanup::file_identity(&source).unwrap();
        let _parents = cleanup::hold_parent_directories(&source).unwrap();

        move_checked(&source, &backup, &identity).unwrap();
        assert!(!source.exists());
        assert_eq!(std::fs::read(backup.join(&child)).unwrap(), b"saved app data");
        std::fs::create_dir(&source).unwrap();
        assert!(move_checked(&backup, &source, &identity).is_err());
        assert!(backup.join(&child).is_file());
        std::fs::remove_dir(&source).unwrap();
        move_checked(&backup, &source, &identity).unwrap();
        assert_eq!(std::fs::read(long_file).unwrap(), b"saved app data");
        assert!(!backup.exists());
        drop(_parents);
        std::fs::remove_dir_all(root).unwrap();
    }
}
