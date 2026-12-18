//! Moves a group of app-owned files before giving its paths to any reader or writer.
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

struct Group {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

const PASSWORDS: Group = Group {
    name: "passwords",
    files: &[
        ("passwords.vault", "passwords.vault"),
        ("passwords-icons.bin", "passwords-icons.bin"),
        ("passwords.tmp", "passwords.vault.legacy-tmp"),
        ("passwords-icons.tmp", "passwords-icons.bin.legacy-tmp"),
    ],
};
const ACCOUNT: Group = Group {
    name: "account",
    files: &[
        ("account.bin", "account.bin"),
        ("account-access.bin", "account-access.bin"),
        ("account.tmp", "account.bin.legacy-tmp"),
        ("account-access.tmp", "account-access.bin.legacy-tmp"),
    ],
};
const CLEANUP: Group = Group {
    name: "cleanup",
    files: &[("pending-cleanup.json", "pending-cleanup.json")],
};

pub(super) const JOURNALS: &str = ".storage-layout-v1";

pub(super) fn passwords_dir() -> Result<PathBuf, String> {
    static PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    group_dir(&PATH, &PASSWORDS)
}

pub(super) fn account_dir() -> Result<PathBuf, String> {
    static PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    group_dir(&PATH, &ACCOUNT)
}

pub(super) fn cleanup_file() -> Result<PathBuf, String> {
    static PATH: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    group_dir(&PATH, &CLEANUP).map(|dir| dir.join("pending-cleanup.json"))
}

fn group_dir(path: &OnceLock<Result<PathBuf, String>>, group: &Group) -> Result<PathBuf, String> {
    path.get_or_init(|| {
        let root = super::roaming_dir()?;
        migrate(&root, group).map_err(|error| {
            format!("MYLE could not move its {} data in {}. {error} Close MYLE before resolving this and reopen it to retry.", group.name, root.display())
        })?;
        Ok(root.join(super::INTERNAL))
    }).clone()
}

fn migrate(root: &Path, group: &Group) -> io::Result<()> {
    // The Windows API below can use the extended-length path returned by canonicalize.
    let root = root.canonicalize()?;
    let internal = root.join(super::INTERNAL);
    ensure_directory(&internal)?;
    super::hide(&internal);
    let journals = internal.join(JOURNALS);
    ensure_directory(&journals)?;
    let lock = journals.join(format!("{}.lock", group.name));
    present(&lock)?;
    // This handle is released on process exit, including an interrupted upgrade.
    let _locked = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(lock)?;

    let pending = journals.join(format!("{}.pending", group.name));
    let done = journals.join(format!("{}.done", group.name));
    if present(&done)? {
        if present(&pending)? {
            return Err(io::Error::other(
                "Both the pending and completed storage journals exist.",
            ));
        }
        // A downgraded or older copy may have written to the root again.
        // Never import it over a completed layout, even after sign-out.
        for (old, new) in group.files {
            if present(&root.join(old))? {
                return Err(conflict(old));
            }
            present(&internal.join(new))?;
        }
        return Ok(());
    }

    let plan: Vec<String> = if present(&pending)? {
        let plan: Vec<String> = serde_json::from_slice(&fs::read(&pending)?)?;
        if plan.iter().enumerate().any(|(index, name)| {
            plan[..index].contains(name) || !group.files.iter().any(|(old, _)| old == name)
        }) {
            return Err(io::Error::other(
                "The storage migration journal is invalid.",
            ));
        }
        plan
    } else {
        let mut plan = Vec::new();
        for (old, new) in group.files {
            let source = present(&root.join(old))?;
            let target = present(&internal.join(new))?;
            if source && target {
                return Err(conflict(old));
            }
            if source {
                // A failed previous save can leave the only copy in a temp file.
                // Keep it intact and require recovery before creating a new store.
                if let Some(primary) = new.strip_suffix(".legacy-tmp")
                    && !present(&root.join(primary))?
                    && !present(&internal.join(primary))?
                {
                    return Err(io::Error::other(format!(
                        "An unfinished save remains in {old}."
                    )));
                }
                plan.push((*old).to_owned());
            }
        }
        write_plan(&pending, &plan)?;
        plan
    };

    // Check the whole group before moving anything else. A file in the plan
    // is accounted for at exactly one location, even after a crash mid-move.
    for (old, new) in group.files {
        let source = present(&root.join(old))?;
        let target = present(&internal.join(new))?;
        if plan.iter().any(|name| name == old) {
            if source && target {
                return Err(conflict(old));
            }
            if !source && !target {
                return Err(io::Error::other(format!(
                    "The saved file {old} is missing from both locations."
                )));
            }
        } else if source {
            return Err(conflict(old));
        }
    }
    for (old, new) in group.files {
        let source = root.join(old);
        if plan.iter().any(|name| name == old) && present(&source)? {
            move_new(&source, &internal.join(new))?;
        }
    }
    move_new(&pending, &done)
}

fn conflict(name: &str) -> io::Error {
    io::Error::other(format!(
        "A legacy copy of {name} is still in the AppData root. Existing data was preserved. Back up both locations before choosing which copy to keep."
    ))
}

fn checked_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {
            Ok(Some(metadata))
        }
        Ok(_) => Err(io::Error::other(format!(
            "Unexpected redirected storage path: {}.",
            path.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn present(path: &Path) -> io::Result<bool> {
    match checked_metadata(path)? {
        Some(metadata) if metadata.is_file() => Ok(true),
        Some(_) => Err(io::Error::other(format!(
            "Expected a file at {}.",
            path.display()
        ))),
        None => Ok(false),
    }
}

pub(super) fn ensure_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if checked_metadata(path)?.is_some_and(|metadata| metadata.is_dir()) {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Expected a directory at {}.",
            path.display()
        )))
    }
}

fn write_plan(path: &Path, plan: &[String]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    if present(&temp)? {
        // Only a draft journal can remain here. No files are moved before it is published.
        fs::remove_file(&temp)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    file.write_all(&serde_json::to_vec(plan)?)?;
    file.sync_all()?;
    drop(file);
    move_new(&temp, path)
}

fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both paths are NUL-terminated. No replace or cross-volume copy is enabled.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_files_move_as_groups_and_old_temporary_saves_are_preserved() {
        let root = crate::test_dirs::temp_dir("roaming-layout");
        let files = [
            ("passwords.vault", "passwords.vault"),
            ("passwords-icons.bin", "passwords-icons.bin"),
            ("passwords.tmp", "passwords.vault.legacy-tmp"),
            ("account.bin", "account.bin"),
            ("account-access.bin", "account-access.bin"),
            ("pending-cleanup.json", "pending-cleanup.json"),
        ];
        for (old, _) in files {
            fs::write(root.join(old), old).unwrap();
        }
        fs::write(root.join("appsettings.json"), b"legacy").unwrap();
        for group in [&PASSWORDS, &ACCOUNT, &CLEANUP] {
            migrate(&root, group).unwrap();
            migrate(&root, group).unwrap();
        }
        for (old, new) in files {
            assert!(!root.join(old).exists());
            assert_eq!(
                fs::read(root.join(super::super::INTERNAL).join(new)).unwrap(),
                old.as_bytes()
            );
        }
        assert_eq!(fs::read(root.join("appsettings.json")).unwrap(), b"legacy");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_lock_during_the_second_move_leaves_the_group_resumable() {
        let root = crate::test_dirs::temp_dir("roaming-layout-interrupted");
        let internal = root.join(super::super::INTERNAL);
        fs::write(root.join("passwords.vault"), b"vault").unwrap();
        let icons = root.join("passwords-icons.bin");
        fs::write(&icons, b"cache").unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(&icons)
            .unwrap();

        assert!(migrate(&root, &PASSWORDS).is_err());
        assert_eq!(
            fs::read(internal.join("passwords.vault")).unwrap(),
            b"vault"
        );
        assert!(internal.join(JOURNALS).join("passwords.pending").is_file());
        assert!(icons.is_file());

        drop(lock);
        migrate(&root, &PASSWORDS).unwrap();
        assert_eq!(
            fs::read(internal.join("passwords-icons.bin")).unwrap(),
            b"cache"
        );
        assert!(!icons.exists());
        assert!(internal.join(JOURNALS).join("passwords.done").is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn conflicting_copies_are_preserved_before_any_other_move() {
        let root = crate::test_dirs::temp_dir("roaming-layout-conflict");
        let internal = root.join(super::super::INTERNAL);
        fs::create_dir(&internal).unwrap();
        fs::write(root.join("account.bin"), b"old").unwrap();
        fs::write(internal.join("account.bin"), b"new").unwrap();
        fs::write(root.join("account-access.bin"), b"verdict").unwrap();

        assert!(migrate(&root, &ACCOUNT).is_err());
        assert_eq!(fs::read(root.join("account.bin")).unwrap(), b"old");
        assert_eq!(fs::read(internal.join("account.bin")).unwrap(), b"new");
        assert!(root.join("account-access.bin").is_file());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn completed_layout_does_not_restore_an_account_after_sign_out() {
        let root = crate::test_dirs::temp_dir("roaming-layout-account-removed");
        let old = root.join("account.bin");
        let new = root.join(super::super::INTERNAL).join("account.bin");
        fs::write(&old, b"account").unwrap();
        migrate(&root, &ACCOUNT).unwrap();
        fs::remove_file(&new).unwrap();
        migrate(&root, &ACCOUNT).unwrap();
        fs::write(&old, b"old version wrote a session").unwrap();

        assert!(migrate(&root, &ACCOUNT).is_err());
        assert!(old.is_file());
        assert!(!new.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_temporary_save_without_the_primary_is_preserved_in_place() {
        let root = crate::test_dirs::temp_dir("roaming-layout-unfinished");
        let temp = root.join("passwords.tmp");
        fs::write(&temp, b"unfinished").unwrap();
        assert!(migrate(&root, &PASSWORDS).is_err());
        assert_eq!(fs::read(temp).unwrap(), b"unfinished");
        let _ = fs::remove_dir_all(root);
    }
}
