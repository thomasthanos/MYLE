//! Removing what the leftover scan found, as the signed-in user, and putting it
//! back.
//!
//! - Files and folders go to the Recycle Bin. When it cannot take an item,
//!   reviewed cleanup can move it to a local backup. An item held open names the
//!   program holding it (the Restart Manager).
//! - A per-user Registry key is read whole, every value exactly as stored, and
//!   written as a `KeyBackup` file into the job's backups folder, then deleted
//!   with everything below it, all in one Registry transaction: all of it goes,
//!   or nothing does. `restore_as_user` writes it back exactly. (`reg export`
//!   is not used: it loses multi-line text and anything after an embedded NUL.)
//! - A per-user Registry value goes only while it holds exactly the data the
//!   scan read, and keeps the transactional `cleanup::Backup::Value` (its exact
//!   type and bytes), so a restore puts back that one value. Neither compares
//!   the values beside it (R37): busy lists such as MuiCache or Run change all
//!   the time. A restore never overwrites a newer value of the same name.
//! - Machine-wide keys and values, services, drivers, scheduled tasks and
//!   firewall rules, and files the user may not delete, need the administrator
//!   helper (`NeedsAdmin`; `remove_as_admin` and `restore_as_admin` ask it).
//!   It runs the same Registry code (`remove_key_in`, `remove_value_in` and
//!   their restores) with its own backups folder (`Backups`).
//!
//! Deleting the wrong thing is the worst failure, so every item is checked
//! again right before it goes: the deny list, and that it is still the very
//! item the scan saw. Anything that changed is kept, with "… changed. Scan again."
// Task 10 calls these from the uninstall flow.
#![allow(dead_code)]

use super::cleanup::{self, Backup, FileIdentity, StoredValue, Target, file_identity};
use super::history::{self, Restore};
use super::inventory::{self, Record, Scope, View};
use super::leftovers::guard::{self, Places};
use crate::disk_analyzer::delete;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use winreg::enums::{KEY_READ, KEY_SET_VALUE};
use winreg::transaction::Transaction;

/// What happened to one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Deleted from the Registry; `Removal` holds what puts it back.
    Removed,
    /// Moved to the Recycle Bin.
    Recycled,
    /// Deleted when Windows next starts (the administrator helper, Task 9).
    Scheduled,
    /// Only the administrator helper can remove it. Nothing was changed.
    NeedsAdmin,
    /// The Recycle Bin cannot take it, so it is still there. Deleting it for
    /// good is the user's own choice, never automatic.
    TooLargeForBin,
    /// Kept, for the reason given; MYLE changed nothing. `Removal::restore` is
    /// set only after a key's removal failed to commit and the key was then
    /// found gone (removed by something other than MYLE's transaction) or its
    /// state could not be checked: the backup is kept for History, and a later
    /// restore either finds the key already back (Ok), refuses a newer one, or,
    /// when the key is still absent, writes it back.
    Failed(String),
}

/// What `remove_as_user` did, and what undoes it.
#[derive(Debug)]
pub struct Removal {
    pub outcome: Outcome,
    /// For `Change.restore`: the exact backup of a removed key
    /// (`Restore::KeyTree`; `restore_as_user` writes it back).
    pub restore: Option<Restore>,
    /// For `Change.backup`: the transactional backup of a removed value
    /// (`Backup::restore` puts it back).
    pub backup: Option<Backup>,
}

impl Removal {
    pub(super) fn done(outcome: Outcome) -> Self {
        Self { outcome, restore: None, backup: None }
    }

    pub(super) fn failed(message: impl Into<String>) -> Self {
        Self::done(Outcome::Failed(message.into()))
    }

    /// Kept because it is no longer what the scan saw.
    fn changed(what: &str, why: &str) -> Self {
        Self::failed(format!("{what} changed. Scan again. {why}").trim_end().to_string())
    }
}

/// Removes one finding as the signed-in user (MYLE runs without administrator
/// rights). The other installed apps are read from Windows, so this must only
/// run once the app being cleaned up is gone from Windows' list; while it is
/// still listed (a forced uninstall), use `remove_as_user_among` without it.
///
/// `job_id` names the backups folder (`history::backups_dir`). `places` is the
/// deny list's view of this PC (`Places::of_this_pc`, gathered once per job).
pub fn remove_as_user(target: &Target, job_id: &str, places: &Places) -> Removal {
    match target {
        Target::Path { .. } => match inventory::desktop() {
            Ok(installed) => remove_as_user_among(target, job_id, places, &installed),
            Err(e) => Removal::failed(format!("Could not check the installed apps, so it was kept: {e}")),
        },
        _ => remove_as_user_among(target, job_id, places, &[]),
    }
}

/// `remove_as_user` with the installed apps given: `others` are every installed
/// app except the one being cleaned up. A file or folder any of them claims is kept.
pub fn remove_as_user_among(target: &Target, job_id: &str, places: &Places, others: &[Record]) -> Removal {
    match target {
        Target::Path { path, identity, dir } => remove_path(path, identity, *dir, places, others),
        Target::Key { hive: Scope::User, view, key } => remove_key(*view, key, job_id, places),
        Target::Value { hive: Scope::User, view, key, name, data } => remove_value(*view, key, name, data, places),
        Target::Key { hive: Scope::Machine, .. }
        | Target::Value { hive: Scope::Machine, .. }
        | Target::Service { .. }
        | Target::Task { .. }
        | Target::FirewallRule { .. } => Removal::done(Outcome::NeedsAdmin),
        // The earlier cleanup removes these itself (`cleanup::recycle_target`, `Backup::remove`).
        Target::File { .. } | Target::Registry(_) => Removal::failed("This item is removed by the earlier cleanup."),
    }
}

/// Puts back what `remove_as_user` removed and recorded in `Change.restore`.
/// Only a per-user key backup can be restored without administrator rights.
pub fn restore_as_user(restore: &Restore) -> Result<(), String> {
    match restore {
        Restore::KeyTree { file, hive: Scope::User, view, key } => restore_user_key(file, *view, key.as_deref()),
        Restore::Value { file, hive: Scope::User, view } => {
            restore_value_in(Scope::User, file, *view, &UserBackups { job_id: None }, |_| Ok(()))
        }
        Restore::KeyTree { .. } | Restore::Value { .. } | Restore::TaskXml { .. } | Restore::FirewallRule { .. } => {
            Err("needs administrator".into())
        }
        Restore::MovedFile => Err("Use the file's History entry to restore it.".into()),
        Restore::Unsupported => Err("This backup was made by an earlier version and cannot be restored.".into()),
    }
}

// Files and folders.

fn remove_path(path: &Path, identity: &FileIdentity, dir: bool, places: &Places, others: &[Record]) -> Removal {
    remove_path_checked(path, identity, dir, places, others, || true)
}

pub(super) fn remove_path_checked(
    path: &Path, identity: &FileIdentity, dir: bool, places: &Places, others: &[Record],
    still_unclaimed: impl Fn() -> bool + Send + Sync + 'static,
) -> Removal {
    let what = if dir { "The folder" } else { "The file" };
    if let Err(why) = guard::check_path(path, places, None) {
        return Removal::changed(what, &why);
    }
    if let Err(why) = still_the_same(path, identity) {
        return Removal::changed(what, &why);
    }
    if cleanup::owned_by_other(path, others) {
        let kind = if dir { "folder" } else { "file" };
        return Removal::failed(format!("Another installed app uses this {kind}. It was kept."));
    }
    match may_delete(path) {
        Ok(true) => {}
        Ok(false) => return Removal::done(Outcome::NeedsAdmin),
        Err(e) if in_use_error(&e) => return Removal::done(in_use(path, dir)),
        Err(e) => return Removal::failed(format!("Windows could not open it: {e}")),
    }
    // Hold every folder above it open while the shell works; the shell's
    // callback checks the item and every folder above it again, last.
    let _parents = match pin_parents(path) {
        Ok(parents) => parents,
        Err(e) => return Removal::failed(e),
    };
    let (checked, expected) = (path.to_path_buf(), identity.clone());
    Removal::done(recycle_now(path, dir, Arc::new(move || {
        still_the_same(&checked, &expected).is_ok() && still_unclaimed()
    })))
}

/// `cleanup::hold_parent_directories`, worded for this flow.
fn pin_parents(path: &Path) -> Result<Vec<std::fs::File>, String> {
    // `cleanup::hold_parent_directories` opens to read attributes only, which
    // holds nothing: Windows leaves such handles out of its sharing checks.
    hold_parents(path)
}

/// Hands the item to the shell for the Recycle Bin. `check` runs right before
/// the shell moves it; when it refuses, the item changed since the scan.
fn recycle_now(path: &Path, dir: bool, check: Arc<dyn Fn() -> bool + Send + Sync>) -> Outcome {
    let refused = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&refused);
    let _com = delete::Com::init();
    let result = delete::recycle_checked(
        path,
        Arc::new(move || {
            let same = check();
            if !same {
                seen.store(true, Ordering::SeqCst);
            }
            same
        }),
    );
    if refused.load(Ordering::SeqCst) {
        return Outcome::Failed("The item changed since the scan. Scan again.".into());
    }
    after_recycle(result, path, dir)
}

/// Whether the item is still the one the scan saw: there, reached through no
/// junction or link (it or any folder above it), and with the same file
/// identity (which a file and a folder never share).
fn still_the_same(path: &Path, identity: &FileIdentity) -> Result<(), String> {
    for part in path.ancestors().filter(|p| p.has_root()) {
        let meta = std::fs::symlink_metadata(part).map_err(|e| match e.kind() {
            ErrorKind::NotFound => "It is no longer there.".to_string(),
            _ => e.to_string(),
        })?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("It is now reached through a junction or link.".into());
        }
    }
    if file_identity(path)? != *identity {
        return Err("Another item now has its name.".into());
    }
    Ok(())
}

fn open_with(path: &Path, access: u32) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .access_mode(access)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn is_access_denied(e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
}

fn in_use_error(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(code) if code == ERROR_SHARING_VIOLATION as i32 || code == ERROR_LOCK_VIOLATION as i32)
}

/// Whether the signed-in user may delete (or move) the item: the right to
/// delete it, or to delete what its folder holds. Asked before the shell is,
/// so the shell never needs to ask for administrator rights itself.
fn may_delete(path: &Path) -> std::io::Result<bool> {
    match open_with(path, DELETE) {
        Ok(_) => Ok(true),
        Err(e) if is_access_denied(&e) => {
            let Some(parent) = path.parent() else { return Ok(false) };
            match open_with(parent, FILE_DELETE_CHILD) {
                Ok(_) => Ok(true),
                Err(e) if is_access_denied(&e) => Ok(false),
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}

/// What the shell's answer means. A folder that holds an open file is "in use"
/// too, so the files inside it are asked about.
fn after_recycle(result: Result<(), String>, path: &Path, dir: bool) -> Outcome {
    match result {
        Ok(()) => Outcome::Recycled,
        Err(e) if e == delete::NO_BIN => Outcome::TooLargeForBin,
        Err(e) if e == delete::IN_USE => in_use(path, dir),
        Err(e) if e == delete::ADMIN => Outcome::NeedsAdmin,
        Err(e) => Outcome::Failed(e),
    }
}

fn in_use(path: &Path, dir: bool) -> Outcome {
    let names = holders(&files_in(path, dir));
    Outcome::Failed(if names.is_empty() { delete::IN_USE.into() } else { format!("In use by {}", names.join(", ")) })
}

/// Files the Restart Manager is asked about: the file itself, or the first
/// ones in the folder (links are not followed).
const MAX_HELD_FILES: usize = 1000;

fn files_in(path: &Path, dir: bool) -> Vec<PathBuf> {
    if !dir {
        return vec![path.to_path_buf()];
    }
    let mut files = Vec::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            if meta.is_dir() {
                pending.push(entry.path());
            } else if files.len() < MAX_HELD_FILES {
                files.push(entry.path());
            } else {
                return files;
            }
        }
    }
    files
}

/// The programs holding any of these files open, by the names Windows shows
/// (the Restart Manager), each once.
fn holders(files: &[PathBuf]) -> Vec<String> {
    use windows_sys::Win32::Foundation::ERROR_MORE_DATA;
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
    };
    struct Session(u32);
    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: a session this thread started.
            unsafe { RmEndSession(self.0) };
        }
    }
    if files.is_empty() {
        return Vec::new();
    }
    let mut handle = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: `key` holds CCH_RM_SESSION_KEY characters and the terminating NUL.
    if unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) } != 0 {
        return Vec::new();
    }
    let session = Session(handle);
    let wide: Vec<Vec<u16>> = files.iter().map(|f| f.as_os_str().encode_wide().chain([0]).collect()).collect();
    let names: Vec<*const u16> = wide.iter().map(|w| w.as_ptr()).collect();
    // SAFETY: `names` points at NUL-terminated strings that outlive the call.
    let registered = unsafe {
        RmRegisterResources(session.0, names.len() as u32, names.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null())
    };
    if registered != 0 {
        return Vec::new();
    }
    let mut list: Vec<RM_PROCESS_INFO> = Vec::new();
    for _ in 0..3 {
        let (mut needed, mut count, mut reasons) = (0u32, list.len() as u32, 0u32);
        let buffer = if list.is_empty() { std::ptr::null_mut() } else { list.as_mut_ptr() };
        // SAFETY: `buffer` holds `count` entries (or is null with a count of 0).
        match unsafe { RmGetList(session.0, &mut needed, &mut count, buffer, &mut reasons) } {
            0 => {
                list.truncate(count as usize);
                let mut shown: Vec<String> = Vec::new();
                for info in &list {
                    let length = info.strAppName.iter().position(|&c| c == 0).unwrap_or(info.strAppName.len());
                    let name = String::from_utf16_lossy(&info.strAppName[..length]).trim().to_string();
                    let name = if name.is_empty() { format!("process {}", info.Process.dwProcessId) } else { name };
                    if !shown.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
                        shown.push(name);
                    }
                }
                return shown;
            }
            ERROR_MORE_DATA => list = vec![RM_PROCESS_INFO::default(); needed as usize + 4],
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

// Registry keys.

/// How much one key removal (or a restore's check) may read.
struct Limits {
    /// Keys in the whole tree.
    keys: usize,
    /// Values in any one key.
    values: u32,
    /// Value data in the whole tree, in bytes.
    bytes: u64,
    /// The backup file, in bytes: never larger than a restore reads.
    backup_bytes: u64,
}

const LIMITS: Limits = Limits { keys: 10_000, values: 10_000, bytes: 64 << 20, backup_bytes: MAX_BACKUP_BYTES };

/// The largest key backup file: a removal never writes a larger one, and a
/// restore never reads one (value bytes take 2–4 characters each in JSON).
pub(super) const MAX_BACKUP_BYTES: u64 = 128 << 20;

const CHANGED_DURING: &str = "The key changed during removal. Scan again.";
const CANNOT_LOCK: &str = "MYLE cannot lock this key to remove it safely, so it was kept.";

/// A transaction error (6700–6899): a write from outside to a key this
/// transaction holds aborted it.
fn aborted(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(6700..=6899))
}

/// A Registry key exactly as it was: every value as stored (its type and its
/// bytes, so multi-line text, embedded NULs and binary data survive) and every
/// key below it. Values and keys are sorted by name, case-folded, so two
/// readings of the same key compare equal. A key's permissions and class name
/// are not kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyTree {
    pub name: String,
    pub values: Vec<(String, StoredValue)>,
    pub children: Vec<KeyTree>,
}

/// A key backup file (`Restore::KeyTree` names it): where the key was and what
/// it held. The administrator helper writes the same format for machine-wide
/// keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackup {
    pub hive: Scope,
    pub view: View,
    /// The key's path below its hive.
    pub key: String,
    pub tree: KeyTree,
}

const LINKED: &str = "The Registry key holds a link to another key. It was kept.";
/// A name Windows' own functions cannot write back (an embedded NUL).
const NOT_EXACT: &str = "This key cannot be backed up exactly.";
const TOO_BIG: &str = "The Registry key holds too much to remove safely. It was kept.";

/// How `read_tree` reads.
enum Reading<'a> {
    /// Outside any transaction (checking a restored key).
    Plain,
    /// Inside a transaction, changing nothing.
    In(&'a Transaction),
    /// Inside a transaction that first writes to every key it reads (a value
    /// set and deleted again). Windows isolates only keys a transaction has
    /// written to, so a write from outside after this makes the commit fail
    /// instead of being lost.
    Locking(&'a Transaction),
}

/// A Registry key: its hive, its WOW64 view and its path below the hive.
#[derive(Clone, Copy, Debug)]
pub(super) struct KeyAt<'a> {
    pub hive: Scope,
    pub view: View,
    pub key: &'a str,
}

// Registry paths, one level at a time (E1).

/// Refused: a key on the way that is a link to another key. Any key a user may
/// write to could be made one, and the path would then lead somewhere else.
pub(super) const LINK_ON_THE_WAY: &str = "A Registry key on the way to it is a link to another key. Nothing was changed.";

/// Why a key could not be opened as itself.
pub(super) enum KeyError {
    /// A link (the key, or one on the way): the message says which.
    Linked(&'static str),
    Os(std::io::Error),
}

impl KeyError {
    /// The message: a link's own, or `os` for Windows' error.
    fn text(self, os: impl FnOnce(std::io::Error) -> String) -> String {
        match self {
            KeyError::Linked(message) => message.into(),
            KeyError::Os(e) => os(e),
        }
    }
}

/// A key opened through every level of its path (`open_key`), never through
/// a link: its handle, its parent's (it is deleted and created through that),
/// its name there, and Windows' own name for it.
pub(super) struct OpenKey {
    pub key: winreg::RegKey,
    pub parent: winreg::RegKey,
    pub leaf: String,
    pub real: String,
}

/// The current user's SID ("S-1-5-21-…"): whose hive `HKEY_CURRENT_USER` is.
fn own_sid() -> Result<String, String> {
    static SID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    SID.get_or_init(|| crate::elevated_pipe::process_account(std::process::id()))
        .clone()
        .ok_or_else(|| "Your Windows account could not be read.".to_string())
}

/// Where a key's path really starts, Windows' own links on the way resolved
/// first: HKLM `SYSTEM\CurrentControlSet` (the control set `SYSTEM\Select`
/// names as current) and HKCU `Software\Classes` (the user's
/// `HKEY_USERS\<SID>_Classes`). The root, Windows' name for it, and the levels
/// to open below it; every one of them is then opened as itself.
fn start_of(hive: Scope, key: &str) -> Result<(winreg::RegKey, String, Vec<String>), KeyError> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, HKEY_USERS};
    let mut parts: Vec<String> = key.split('\\').map(str::to_string).collect();
    if parts.iter().any(|part| part.is_empty()) {
        return Err(KeyError::Os(std::io::Error::new(ErrorKind::InvalidInput, "This is not a valid Registry key path.")));
    }
    let is = |index: usize, name: &str| parts.get(index).is_some_and(|part| part.eq_ignore_ascii_case(name));
    match hive {
        Scope::Machine => {
            if is(0, "SYSTEM") && is(1, "CurrentControlSet") {
                parts[1] = format!("ControlSet{:03}", current_control_set()?);
            }
            Ok((winreg::RegKey::predef(HKEY_LOCAL_MACHINE), r"\REGISTRY\MACHINE".into(), parts))
        }
        Scope::User => {
            let sid = own_sid().map_err(|e| KeyError::Os(std::io::Error::other(e)))?;
            let mut walked = if is(0, "Software") && is(1, "Classes") {
                parts.drain(..2);
                vec![format!("{sid}_Classes")]
            } else {
                vec![sid]
            };
            walked.extend(parts);
            Ok((winreg::RegKey::predef(HKEY_USERS), r"\REGISTRY\USER".into(), walked))
        }
    }
}

/// The control set Windows runs with (`SYSTEM\Select` `Current`).
fn current_control_set() -> Result<u32, KeyError> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let parts = ["SYSTEM".to_string(), "Select".to_string()];
    let select = walk(winreg::RegKey::predef(HKEY_LOCAL_MACHINE), r"\REGISTRY\MACHINE".into(), &parts, View::Registry64, None, KEY_READ)?
        .ok_or_else(|| KeyError::Os(std::io::Error::from(ErrorKind::NotFound)))?;
    let current: u32 = select.key.get_value("Current").map_err(KeyError::Os)?;
    if (1..=999).contains(&current) { Ok(current) } else { Err(KeyError::Os(std::io::Error::from(ErrorKind::InvalidData))) }
}

/// Opens one level below `parent` as itself (`REG_OPTION_OPEN_LINK`).
fn open_level(parent: &winreg::RegKey, part: &str, view: View, tx: Option<&Transaction>, access: u32) -> std::io::Result<winreg::RegKey> {
    use windows_sys::Win32::System::Registry::REG_OPTION_OPEN_LINK;
    match tx {
        None => parent.open_subkey_with_options_flags(part, REG_OPTION_OPEN_LINK, access | view.flag()),
        Some(tx) => parent.open_subkey_transacted_with_options_flags(part, tx, REG_OPTION_OPEN_LINK, access | view.flag()),
    }
}

/// Creates `name` below `parent` inside `tx` as itself (G1:
/// `REG_OPTION_NON_VOLATILE | REG_OPTION_OPEN_LINK`): a link already at that
/// name is opened as the link, never followed, and reads as there already
/// (`false`); `true` only for a key Windows has just created.
fn create_level(parent: &winreg::RegKey, name: &str, tx: &Transaction, access: u32) -> std::io::Result<(winreg::RegKey, bool)> {
    use windows_sys::Win32::System::Registry::{
        REG_CREATED_NEW_KEY, REG_OPTION_NON_VOLATILE, REG_OPTION_OPEN_LINK, RegCreateKeyTransactedW,
    };
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut handle = std::ptr::null_mut();
    let mut disposition = 0;
    // SAFETY: `wide` is NUL-terminated; `handle` receives a key owned below; the
    // transaction's handle is open for the call.
    let status = unsafe {
        RegCreateKeyTransactedW(
            parent.raw_handle() as _,
            wide.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE | REG_OPTION_OPEN_LINK,
            access,
            std::ptr::null(),
            &mut handle,
            &mut disposition,
            tx.handle as _,
            std::ptr::null(),
        )
    };
    if status != 0 {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    // A real (not predefined) handle: closed when dropped.
    Ok((winreg::RegKey::predef(handle as _), disposition == REG_CREATED_NEW_KEY))
}

/// Deletes the key an open handle names (G1: `NtDeleteKey`, never by name
/// below its parent, so no link put in its place is ever followed). The handle
/// needs `DELETE`; one opened in a transaction deletes inside it.
fn delete_own(key: &winreg::RegKey) -> std::io::Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type Delete = unsafe extern "system" fn(*mut std::ffi::c_void) -> i32;
    type ToDos = unsafe extern "system" fn(i32) -> u32;
    static FOUND: std::sync::OnceLock<Option<(Delete, ToDos)>> = std::sync::OnceLock::new();
    let found = FOUND.get_or_init(|| {
        let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain([0]).collect();
        // SAFETY: ntdll is in every process; these have these signatures.
        unsafe {
            let module = GetModuleHandleW(ntdll.as_ptr());
            let delete = GetProcAddress(module, c"NtDeleteKey".as_ptr().cast())?;
            let to_dos = GetProcAddress(module, c"RtlNtStatusToDosError".as_ptr().cast())?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Delete>(delete),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, ToDos>(to_dos),
            ))
        }
    });
    let (delete, to_dos) = found.ok_or_else(|| std::io::Error::other("Windows could not delete the Registry key."))?;
    // SAFETY: an open key handle.
    let status = unsafe { delete(key.raw_handle() as _) };
    if status < 0 {
        // SAFETY: a plain conversion of a status code.
        return Err(std::io::Error::from_raw_os_error(unsafe { to_dos(status) } as i32));
    }
    Ok(())
}

/// Whether an opened key is a link (it holds `SymbolicLinkValue`).
fn is_link_key(key: &winreg::RegKey) -> bool {
    key.get_raw_value("SymbolicLinkValue").is_ok_and(|value| value.vtype == winreg::enums::RegType::REG_LINK)
}

/// Windows' own name for an open key (`NtQueryKey`, `KeyNameInformation`):
/// `\REGISTRY\MACHINE\SOFTWARE\…`.
pub(super) fn real_name(key: &winreg::RegKey) -> std::io::Result<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    type QueryKey = unsafe extern "system" fn(*mut std::ffi::c_void, u32, *mut std::ffi::c_void, u32, *mut u32) -> i32;
    static QUERY: std::sync::OnceLock<Option<QueryKey>> = std::sync::OnceLock::new();
    let query = QUERY.get_or_init(|| {
        let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain([0]).collect();
        // SAFETY: ntdll is in every process; NtQueryKey has this signature.
        unsafe {
            GetProcAddress(GetModuleHandleW(ntdll.as_ptr()), c"NtQueryKey".as_ptr().cast())
                .map(|found| std::mem::transmute::<unsafe extern "system" fn() -> isize, QueryKey>(found))
        }
    });
    let query = query.ok_or_else(|| std::io::Error::other("Windows could not name the Registry key."))?;
    // KEY_NAME_INFORMATION: the name's length in bytes, then the name.
    let mut buffer = vec![0u32; 256];
    for _ in 0..4 {
        let mut needed = 0u32;
        let size = (buffer.len() * 4) as u32;
        // SAFETY: the buffer holds `size` bytes, u32-aligned; the handle is open.
        let status = unsafe { query(key.raw_handle() as _, 3, buffer.as_mut_ptr().cast(), size, &mut needed) };
        // STATUS_BUFFER_OVERFLOW and STATUS_BUFFER_TOO_SMALL: larger.
        if status as u32 == 0x8000_0005 || status as u32 == 0xC000_0023 {
            buffer = vec![0u32; (needed as usize).div_ceil(4) + 1];
            continue;
        }
        if status < 0 {
            return Err(std::io::Error::other(format!("Windows could not name the Registry key ({:#x}).", status as u32)));
        }
        let bytes = (buffer[0] as usize).min((buffer.len() - 1) * 4);
        // SAFETY: the name follows the length, inside the buffer.
        let units = unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<u16>(), bytes / 2) };
        return Ok(String::from_utf16_lossy(units));
    }
    Err(std::io::Error::other("Windows could not name the Registry key."))
}

/// Whether `child` is Windows' name for `part` opened below `parent`: the two
/// joined, or in the 32-bit view with the WOW64 redirection Windows applies
/// (`…\part\WOW6432Node` or `…\WOW6432Node\part`).
pub(super) fn expected_level(parent: &str, part: &str, child: &str, view: View) -> bool {
    let joined = format!(r"{parent}\{part}");
    child.eq_ignore_ascii_case(&joined)
        || (view == View::Registry32
            && (child.eq_ignore_ascii_case(&format!(r"{joined}\WOW6432Node"))
                || child.eq_ignore_ascii_case(&format!(r"{parent}\WOW6432Node\{part}"))))
}

/// Windows' own Registry links a walk follows (G3), by the link's own name and
/// the name it leads to, exactly. In the 32-bit view `SOFTWARE` is
/// `SOFTWARE\WOW6432Node`, whose `Classes` Windows itself resolves to the shared
/// `SOFTWARE\Classes`, and whose `App Paths` is a link to the 64-bit one (as
/// probed on Windows 11). Any other link is refused.
const WINDOWS_LINKS: &[(&str, &str)] = &[
    (r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Classes", r"\REGISTRY\MACHINE\SOFTWARE\Classes"),
    (
        r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
        r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
    ),
];

/// Whether `source` → `target` is one of `WINDOWS_LINKS`.
fn windows_link(source: &str, target: &str) -> bool {
    WINDOWS_LINKS
        .iter()
        .any(|(from, to)| from.eq_ignore_ascii_case(source) && to.eq_ignore_ascii_case(target))
}

/// Where a link key leads (its `SymbolicLinkValue`); `None` for a key that is
/// not a link.
fn link_target(key: &winreg::RegKey) -> Option<String> {
    let value = key.get_raw_value("SymbolicLinkValue").ok()?;
    (value.vtype == winreg::enums::RegType::REG_LINK).then(|| {
        let units: Vec<u16> = value.bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
    })
}

/// What a walk does at one level, from Windows' names for it: `Ok(None)` goes
/// on with the key as opened; `Ok(Some(target))` follows one of Windows' own
/// links (`WINDOWS_LINKS`) to `target`; anything else is refused. `real` is
/// Windows' name for the level opened as itself, `link` where it leads when it
/// is a link. A level Windows itself resolved through one of its own links
/// (its name is that link's target) goes on. The key the walk ends at is
/// never followed.
pub(super) fn level_decision(
    parent_real: &str,
    part: &str,
    view: View,
    real: &str,
    link: Option<&str>,
    last: bool,
) -> Result<Option<String>, &'static str> {
    let named = format!(r"{parent_real}\{part}");
    if link.is_none() && !last && windows_link(&named, real) {
        return Ok(None);
    }
    if !expected_level(parent_real, part, real, view) {
        return Err(LINK_ON_THE_WAY);
    }
    let Some(target) = link else { return Ok(None) };
    if last {
        return Err(LINKED);
    }
    if windows_link(real, target) { Ok(Some(target.to_string())) } else { Err(LINK_ON_THE_WAY) }
}

/// Opens one level below `parent` through it (one of Windows' own links,
/// `level_decision`): to read only, outside any transaction.
fn open_followed(parent: &winreg::RegKey, part: &str, view: View, access: u32) -> std::io::Result<winreg::RegKey> {
    parent.open_subkey_with_flags(part, access | view.flag())
}

/// Opens `parts` below `root` (whose Windows name is `root_real`) one level at
/// a time, each as itself: a level that is a link (other than Windows' own
/// links on the way, `level_decision`), or that Windows names otherwise than
/// its parent's name plus its own, is refused. The last level is opened with
/// `access` (in `tx` when given), the ones above to read. `None` when a level
/// is not there.
fn walk(
    root: winreg::RegKey,
    root_real: String,
    parts: &[String],
    view: View,
    tx: Option<&Transaction>,
    access: u32,
) -> Result<Option<OpenKey>, KeyError> {
    use winreg::enums::KEY_QUERY_VALUE;
    let (mut parent, mut parent_real) = (root, root_real);
    for (index, part) in parts.iter().enumerate() {
        let last = index + 1 == parts.len();
        let (level_tx, level_access) = if last { (tx, access | KEY_QUERY_VALUE) } else { (None, KEY_READ) };
        let mut open = match open_level(&parent, part, view, level_tx, level_access) {
            Ok(open) => open,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(KeyError::Os(e)),
        };
        let mut real = real_name(&open).map_err(KeyError::Os)?;
        let target = link_target(&open);
        match level_decision(&parent_real, part, view, &real, target.as_deref(), last).map_err(KeyError::Linked)? {
            None => {}
            // G3: one of Windows' own links: followed, and only to its target.
            Some(target) => {
                open = open_followed(&parent, part, view, level_access).map_err(KeyError::Os)?;
                real = real_name(&open).map_err(KeyError::Os)?;
                if !real.eq_ignore_ascii_case(&target) || is_link_key(&open) {
                    return Err(KeyError::Linked(LINK_ON_THE_WAY));
                }
            }
        }
        if last {
            return Ok(Some(OpenKey { key: open, parent, leaf: part.clone(), real }));
        }
        (parent, parent_real) = (open, real);
    }
    Err(KeyError::Os(std::io::Error::new(ErrorKind::InvalidInput, "This is not a valid Registry key path.")))
}

/// Opens a key through every level of its path, as itself (`walk`), with
/// `access` (in `tx` when given); `None` when it is not there.
pub(super) fn open_key(at: KeyAt, tx: Option<&Transaction>, access: u32) -> Result<Option<OpenKey>, KeyError> {
    let (root, real, parts) = start_of(at.hive, at.key)?;
    walk(root, real, &parts, at.view, tx, access)
}

/// Where a removal keeps its backup files, and the only place a restore takes
/// one from: the signed-in user's own backups folder (`UserBackups`), or the
/// administrator helper's admin-only folder (`elevated::AdminBackups`), which
/// no program of the user's can change.
pub(super) trait Backups {
    /// Writes `bytes` as a new file named `<uuid>.<extension>` and returns its path.
    fn create(&self, extension: &str, bytes: &[u8]) -> Result<PathBuf, String>;
    /// The bytes of a backup file this store keeps; refused when it is not
    /// one, or when it is larger than `max`.
    fn read(&self, file: &Path, max: u64) -> Result<Vec<u8>, String>;
    /// Deletes a backup this store wrote, after the removal it was for did not
    /// happen.
    fn discard(&self, file: &Path);
}

/// The signed-in user's backups: written into `history::backups_dir(job_id)`,
/// read from any job's folder under `history::backups_root()`.
pub(super) struct UserBackups<'a> {
    /// The job a removal writes for; `None` for a restore.
    pub job_id: Option<&'a str>,
}

impl Backups for UserBackups<'_> {
    fn create(&self, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        use std::io::Write;
        let job_id = self.job_id.ok_or("There is no job to keep the backup with.")?;
        let file = history::backups_dir(job_id)?.join(format!("{}.{extension}", uuid::Uuid::new_v4().simple()));
        let mut out = std::fs::File::create_new(&file).map_err(|e| e.to_string())?;
        if let Err(e) = out.write_all(bytes).and_then(|()| out.sync_all()) {
            drop(out);
            let _ = std::fs::remove_file(&file);
            return Err(e.to_string());
        }
        Ok(file)
    }

    /// Only from MYLE's own backups folder, a plain file.
    fn read(&self, file: &Path, max: u64) -> Result<Vec<u8>, String> {
        let root = history::backups_root()?;
        let inside = match (std::fs::canonicalize(file), std::fs::canonicalize(&root)) {
            (Ok(real), Ok(root)) => inventory::within(&real, &root) && !inventory::same_path(&real, &root),
            _ => false,
        };
        let plain =
            std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
        if !inside || !plain {
            return Err("The backup is not in MYLE's backups folder. It was not used.".into());
        }
        if std::fs::metadata(file).map_err(|e| format!("Could not read the backup: {e}"))?.len() > max {
            return Err("The backup is too large to restore.".into());
        }
        std::fs::read(file).map_err(|e| format!("Could not read the backup: {e}"))
    }

    /// The user's own file in the user's own folder, deleted as the user.
    fn discard(&self, file: &Path) {
        let _ = std::fs::remove_file(file);
    }
}

/// Removes a key and everything below it, all in one Registry transaction:
/// every key is opened as itself, locked and read whole, the keys are deleted
/// deepest first, each through its own handle, the exact backup is written and
/// read back, and only then is the transaction committed. All of it goes, or
/// nothing does. The same for a per-user key (as the user) and a machine-wide
/// one (the administrator helper, `remove_machine_key`).
///
/// No link anywhere is followed: the key is reached through every level of its
/// path as itself (`open_key`, Windows' own links on the way resolved), each
/// key below it through the handle of the one above, and each is deleted
/// through its own handle (G1), so a key renamed and replaced by a link after
/// it was opened is never the one deleted.
fn remove_key(view: View, key: &str, job_id: &str, places: &Places) -> Removal {
    remove_key_with(view, key, job_id, places, &LIMITS, || {}, || {})
}

/// `remove_key` with the limits given; `after_read` runs once the tree is read
/// and `before_commit` right before the commit (tests write from outside there).
fn remove_key_with(
    view: View,
    key: &str,
    job_id: &str,
    places: &Places,
    limits: &Limits,
    after_read: impl FnOnce(),
    before_commit: impl FnOnce(),
) -> Removal {
    let at = KeyAt { hive: Scope::User, view, key };
    let hooks = Hooks { after_read: Some(Box::new(after_read)), before_commit: Some(Box::new(before_commit)), ..Hooks::default() };
    remove_key_in(at, places, &UserBackups { job_id: Some(job_id) }, limits, hooks)
}

/// For the administrator helper: a machine-wide key, its backup kept in
/// `backups` (the helper's admin-only folder).
pub(super) fn remove_machine_key(view: View, key: &str, places: &Places, backups: &dyn Backups) -> Removal {
    remove_key_in(KeyAt { hive: Scope::Machine, view, key }, places, backups, &LIMITS, Hooks::default())
}

/// Where tests change the Registry from outside during a key removal:
/// `after_open` once the key itself is opened (before its lock),
/// `after_read` once the tree is read, `before_commit` right before the commit.
#[derive(Default)]
struct Hooks<'a> {
    after_open: Option<Box<dyn FnOnce() + 'a>>,
    after_read: Option<Box<dyn FnOnce() + 'a>>,
    before_commit: Option<Box<dyn FnOnce() + 'a>>,
}

/// `remove_key_with` for any hive and backups folder.
fn remove_key_in(at: KeyAt, places: &Places, backups: &dyn Backups, limits: &Limits, mut hooks: Hooks) -> Removal {
    const WHAT: &str = "The Registry key";
    let KeyAt { hive: scope, view, key } = at;
    if key.split('\\').any(str::is_empty) {
        return Removal::failed("This is not a valid Registry key path. It was kept.");
    }
    if let Err(why) = guard::check_key(scope, key, places) {
        return Removal::changed(WHAT, &why);
    }
    let tx = match Transaction::new() {
        Ok(tx) => tx,
        Err(e) => return Removal::failed(format!("Windows could not start the Registry change: {e}")),
    };
    let read = match read_tree_hooked(at, &Reading::Locking(&tx), limits, hooks.after_open.take()) {
        Ok(Some(read)) => read,
        Ok(None) => return Removal::changed(WHAT, "It is no longer there."),
        Err(e) => return Removal::failed(e),
    };
    if let Some(after_read) = hooks.after_read.take() {
        after_read();
    }
    // Deleted inside the transaction, deepest first, each through its own
    // handle (opened and locked in it; never by its name again); nothing is
    // final before the commit.
    for (open, _, _) in read.keys.iter().rev() {
        match delete_own(open) {
            Ok(()) => {}
            // A write from outside to a key this transaction locked aborts it.
            Err(e) if aborted(&e) => return Removal::failed(CHANGED_DURING),
            // A key that gained a subkey since it was read cannot be deleted.
            Err(e) if is_access_denied(&e) && holds_subkeys(open) => return Removal::failed(CHANGED_DURING),
            Err(e) => return Removal::failed(format!("Windows could not delete the Registry key, so nothing was removed: {e}")),
        }
    }
    let tree = read.tree;
    let backup = KeyBackup { hive: scope, view, key: key.to_string(), tree };
    let bytes = match serde_json::to_vec(&backup) {
        Ok(bytes) => bytes,
        Err(e) => return Removal::failed(format!("No backup could be made, so it was kept: {e}")),
    };
    // A restore reads no larger backup, so `write_backup` writes none.
    let file = match write_backup(backups, &bytes, &backup, limits.backup_bytes) {
        Ok(file) => file,
        Err(e) if e == BACKUP_TOO_LARGE => return Removal::failed(e),
        Err(e) => return Removal::failed(format!("No backup could be made, so it was kept: {e}")),
    };
    if let Some(before_commit) = hooks.before_commit.take() {
        before_commit();
    }
    let restore = Restore::KeyTree { file: file.clone(), hive: scope, view, key: Some(key.to_string()) };
    if tx.commit().is_ok() {
        return Removal { outcome: Outcome::Removed, restore: Some(restore), backup: None };
    }
    // The commit failed, so the transaction changed nothing. The backup goes
    // only once the key is known to be there still.
    if key_present(at) == Ok(true) {
        backups.discard(&file);
        return Removal::failed(CHANGED_DURING);
    }
    Removal {
        outcome: Outcome::Failed("Windows did not confirm removing the Registry key. Its backup was kept. Scan again.".into()),
        restore: Some(restore),
        backup: None,
    }
}

/// Whether the key holds a subkey, as its handle in the transaction sees it
/// (the ones the transaction deleted are gone there).
fn holds_subkeys(open: &winreg::RegKey) -> bool {
    open.query_info().is_ok_and(|info| info.sub_keys > 0)
}

fn key_present(at: KeyAt) -> Result<bool, String> {
    match open_key(at, None, KEY_READ) {
        Ok(found) => Ok(found.is_some()),
        Err(e) => Err(e.text(|e| e.to_string())),
    }
}

/// A key read whole (`read_tree`), with the handles it was read through.
struct ReadTree {
    tree: KeyTree,
    /// Every key read, each after the key above it: its handle (opened, when
    /// locking, to delete it too), its name, and the index of the key above it
    /// (`None`: the key itself).
    keys: Vec<(winreg::RegKey, String, Option<usize>)>,
}

/// `read_tree_hooked` with no hook.
fn read_tree(at: KeyAt, reading: &Reading, limits: &Limits) -> Result<Option<ReadTree>, String> {
    read_tree_hooked(at, reading, limits, None)
}

/// Reads a key and everything below it as `reading` says; `None` when the key
/// is not there. Every key is opened as itself, the key through every level of
/// its path (`open_key`) and each below it through the handle of the one
/// above, so no link anywhere is followed. Refused: a key that is a Registry
/// link or is reached through one, a name with a NUL in it or one that is not
/// valid text, a value type Windows does not define, a value name too long to
/// read safely, and more than `limits` allow. Locking, every key is opened to
/// be deleted too (`DELETE`) and locked through that same handle before it is
/// read; `after_open` runs once the key itself is opened, before its lock.
fn read_tree_hooked(
    at: KeyAt,
    reading: &Reading,
    limits: &Limits,
    after_open: Option<Box<dyn FnOnce() + '_>>,
) -> Result<Option<ReadTree>, String> {
    use winreg::enums::{KEY_SET_VALUE, RegType};
    const DELETE: u32 = 0x1_0000;
    struct Node {
        name: String,
        values: Vec<(String, StoredValue)>,
        children: Vec<usize>,
        handle: winreg::RegKey,
        parent: Option<usize>,
    }
    let unreadable = |e: std::io::Error| {
        if aborted(&e) {
            CHANGED_DURING.to_string()
        } else {
            format!("Could not read the Registry key, so it was kept: {e}")
        }
    };
    let locking = matches!(reading, Reading::Locking(_));
    let tx = match reading {
        Reading::Plain => None,
        Reading::In(tx) | Reading::Locking(tx) => Some(*tx),
    };
    let view = at.view;
    let lock = format!("MYLE-lock-{}", uuid::Uuid::new_v4().simple());
    let access = KEY_READ | if locking { KEY_SET_VALUE | DELETE } else { 0 };
    let root = match open_key(at, tx, access) {
        Ok(Some(root)) => root,
        Ok(None) => return Ok(None),
        // Opened to write to it (the lock) and delete it, which the user may not.
        Err(KeyError::Os(e)) if locking && is_access_denied(&e) => return Err(CANNOT_LOCK.into()),
        Err(e) => return Err(e.text(unreadable)),
    };
    if let Some(after_open) = after_open {
        after_open();
    }
    let mut nodes: Vec<Node> = Vec::new();
    let mut pending: Vec<(winreg::RegKey, String, String, Option<usize>)> = vec![(root.key, root.real, root.leaf, None)];
    let mut data: u64 = 0;
    while let Some((open, real, name, parent)) = pending.pop() {
        if locking {
            let marker = winreg::RegValue { bytes: Vec::new().into(), vtype: RegType::REG_NONE };
            open.set_raw_value(&lock, &marker).and_then(|()| open.delete_value(&lock)).map_err(|e| {
                if is_access_denied(&e) {
                    CANNOT_LOCK.to_string()
                } else if aborted(&e) {
                    CHANGED_DURING.to_string()
                } else {
                    format!("Could not prepare the Registry key for removal, so it was kept: {e}")
                }
            })?;
        }
        let info = open.query_info().map_err(unreadable)?;
        if info.values > limits.values || u64::from(info.max_value_len) > limits.bytes {
            return Err(TOO_BIG.into());
        }
        let mut values = Vec::new();
        for value in super::leftovers::safe_values(&open).map_err(|e| format!("{e} It was kept."))? {
            let (name, raw) = value.map_err(unreadable)?;
            if name.contains('\0') {
                return Err(NOT_EXACT.into());
            }
            data += raw.bytes.len() as u64;
            if data > limits.bytes {
                return Err(TOO_BIG.into());
            }
            values.push((name, StoredValue::from(raw)));
        }
        values.sort_by_key(|(name, _)| name.to_lowercase());
        let index = nodes.len();
        let children: Vec<String> = open.enum_keys().collect::<Result<_, _>>().map_err(unreadable)?;
        for child in children {
            if child.contains('\0') {
                return Err(NOT_EXACT.into());
            }
            // This key, the ones read before it, the ones waiting, and this one.
            if nodes.len() + 1 + pending.len() + 1 > limits.keys {
                return Err(TOO_BIG.into());
            }
            // Opened through this key's own handle, as itself.
            let below = match open_level(&open, &child, view, tx, access) {
                Ok(below) => below,
                Err(e) if locking && is_access_denied(&e) => return Err(CANNOT_LOCK.into()),
                Err(e) => return Err(unreadable(e)),
            };
            if below.get_raw_value("SymbolicLinkValue").is_ok_and(|value| value.vtype == RegType::REG_LINK) {
                return Err(LINKED.into());
            }
            let below_real = real_name(&below).map_err(unreadable)?;
            if !expected_level(&real, &child, &below_real, view) {
                return Err(LINK_ON_THE_WAY.into());
            }
            pending.push((below, below_real, child, Some(index)));
        }
        nodes.push(Node { name, values, children: Vec::new(), handle: open, parent });
        if let Some(parent) = parent {
            nodes[parent].children.push(index);
        }
    }
    // Every key comes after its parent in `nodes`, so backwards is deepest first.
    let mut built: Vec<Option<KeyTree>> = (0..nodes.len()).map(|_| None).collect();
    for index in (0..nodes.len()).rev() {
        let node = &mut nodes[index];
        let mut children: Vec<KeyTree> =
            node.children.iter().filter_map(|&child| built[child].take()).collect();
        children.sort_by_key(|child| child.name.to_lowercase());
        built[index] = Some(KeyTree { name: node.name.clone(), values: std::mem::take(&mut node.values), children });
    }
    let Some(tree) = built.into_iter().next().flatten() else { return Ok(None) };
    let keys = nodes.into_iter().map(|node| (node.handle, node.name, node.parent)).collect();
    Ok(Some(ReadTree { tree, keys }))
}

/// Whether every name in the tree can be written back as it is: no NUL, and
/// key names that are one non-empty level each.
fn exact_names(tree: &KeyTree) -> bool {
    !tree.name.is_empty()
        && !tree.name.contains(['\0', '\\'])
        && tree.values.iter().all(|(name, _)| !name.contains('\0'))
        && tree.children.iter().all(exact_names)
}

/// Whether the key itself (not one on the way to it) is a Registry link; a key
/// that is not there is not one.
fn is_link(view: View, key: &str) -> Result<bool, String> {
    is_registry_link(Scope::User, view, key)
}

pub(super) fn is_registry_link(scope: Scope, view: View, key: &str) -> Result<bool, String> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, REG_LINK, REG_OPTION_OPEN_LINK, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    let path: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: `path` is NUL-terminated; `handle` receives a key closed below.
    let hive = match scope { Scope::User => HKEY_CURRENT_USER, Scope::Machine => HKEY_LOCAL_MACHINE };
    let opened =
        unsafe { RegOpenKeyExW(hive, path.as_ptr(), REG_OPTION_OPEN_LINK, KEY_QUERY_VALUE | view.flag(), &mut handle) };
    if opened == ERROR_FILE_NOT_FOUND || opened == ERROR_PATH_NOT_FOUND {
        return Ok(false);
    }
    if opened != 0 {
        return Err(format!(
            "Could not read the Registry key, so it was kept: {}",
            std::io::Error::from_raw_os_error(opened as i32)
        ));
    }
    let name: Vec<u16> = "SymbolicLinkValue".encode_utf16().chain([0]).collect();
    let mut kind = 0u32;
    // SAFETY: only the type is asked for; `handle` is open.
    let found = unsafe {
        let found =
            RegQueryValueExW(handle, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), std::ptr::null_mut());
        RegCloseKey(handle);
        found
    };
    Ok(found == 0 && kind == REG_LINK)
}

const BACKUP_TOO_LARGE: &str = "This key is too large to back up safely, so it was kept.";

/// Writes a backup (`bytes`, the JSON of `backup`) into `backups`, makes sure
/// it is on disk, and reads it back: it must be exactly what was read from the
/// Registry. None larger than `max` is written: a restore would not read it.
fn write_backup<T: PartialEq + DeserializeOwned>(
    backups: &dyn Backups,
    bytes: &[u8],
    backup: &T,
    max: u64,
) -> Result<PathBuf, String> {
    if bytes.len() as u64 > max {
        return Err(BACKUP_TOO_LARGE.into());
    }
    let file = backups.create("json", bytes)?;
    let back = backups
        .read(&file, max)
        .and_then(|bytes| serde_json::from_slice::<T>(&bytes).map_err(|e| e.to_string()));
    match back {
        Ok(back) if back == *backup => Ok(file),
        other => {
            backups.discard(&file);
            Err(other.err().unwrap_or_else(|| "The backup did not read back as written.".into()))
        }
    }
}

/// Writes `backup` (as JSON) into `backups` the way every removal does
/// (`write_backup`); its path.
pub(super) fn keep_backup<T: Serialize + PartialEq + DeserializeOwned>(backups: &dyn Backups, backup: &T) -> Result<PathBuf, String> {
    let bytes = serde_json::to_vec(backup).map_err(|e| e.to_string())?;
    write_backup(backups, &bytes, backup, MAX_BACKUP_BYTES)
}

/// Backs a key up as it is now (read whole, outside any transaction, as
/// `read_tree` reads) without removing it: for a service, which Windows' own
/// service manager deletes. The keys directly below it named in `leave_out`
/// (a service's volatile `Enum`) are not kept.
pub(super) fn back_up_key(at: KeyAt, leave_out: &[&str], backups: &dyn Backups) -> Result<PathBuf, String> {
    if at.key.split('\\').any(str::is_empty) {
        return Err("This is not a valid Registry key path. It was kept.".into());
    }
    let mut tree = read_tree(at, &Reading::Plain, &LIMITS)?.ok_or("The Registry key is no longer there. Scan again.")?.tree;
    tree.children.retain(|child| !leave_out.iter().any(|name| child.name.eq_ignore_ascii_case(name)));
    keep_backup(backups, &KeyBackup { hive: at.hive, view: at.view, key: at.key.to_string(), tree })
}

/// A backup file from `backups`, refused when it is not one MYLE made.
fn read_backup<T: DeserializeOwned>(backups: &dyn Backups, file: &Path) -> Result<T, String> {
    let bytes = backups.read(file, MAX_BACKUP_BYTES)?;
    serde_json::from_slice(&bytes).map_err(|_| "The backup is not one MYLE made. It was not used.".into())
}

/// Puts a per-user key back exactly as it was (`restore_key_in`).
fn restore_user_key(file: &Path, view: View, key: Option<&str>) -> Result<(), String> {
    restore_key_in(Scope::User, file, view, key, &UserBackups { job_id: None }, |_| Ok(()))
}

/// Puts a key of `hive` back exactly as it was, from a backup file `backups`
/// keeps, in one Registry transaction. A key that is there already and holds
/// exactly the backup means it is back; one that holds anything else is newer
/// and is kept, and nothing is written. `check` judges the backup's contents
/// before anything is written (the administrator helper's deny list); it may
/// leave out what is never written back (a service's volatile `Enum`).
/// `expected` (`Restore::KeyTree`'s own `key`, recorded when it was removed)
/// must be the backup's key when given.
pub(super) fn restore_key_in(
    hive: Scope,
    file: &Path,
    view: View,
    expected: Option<&str>,
    backups: &dyn Backups,
    check: impl FnOnce(&mut KeyBackup) -> Result<(), String>,
) -> Result<(), String> {
    let mut backup: KeyBackup = read_backup(backups, file)?;
    let leaf = backup.key.rsplit('\\').next().unwrap_or_default();
    if backup.hive != hive
        || backup.view != view
        || backup.key.split('\\').any(str::is_empty)
        || !backup.tree.name.eq_ignore_ascii_case(leaf)
        || !exact_names(&backup.tree)
    {
        return Err("The backup does not match the key it was made for. It was not used.".into());
    }
    if expected.is_some_and(|expected| expected != backup.key) {
        return Err("The backup is not the one made for this key. It was not used.".into());
    }
    check(&mut backup)?;
    let at = KeyAt { hive, view, key: &backup.key };
    let tx = Transaction::new().map_err(|e| format!("Windows could not start the Registry change: {e}"))?;
    match read_tree(at, &Reading::In(&tx), &LIMITS)? {
        Some(now) if now.tree == backup.tree => return Ok(()),
        Some(_) => return Err("A newer Registry key is present. It was kept.".into()),
        None => {}
    }
    write_tree(at, &tx, &backup.tree)?;
    tx.commit().map_err(|e| format!("Windows could not complete the restore. The backup was kept: {e}"))?;
    match read_tree(at, &Reading::Plain, &LIMITS)? {
        Some(now) if now.tree == backup.tree => Ok(()),
        _ => Err("Windows could not verify the restored Registry key. The backup was kept.".into()),
    }
}

/// Creates the key and every key below it, each new, with its exact values:
/// the key above it is opened through every level of its path as itself
/// (`open_key`), and each key is created through the handle of the one above
/// it, as itself (`create_level`, G1: a link at the name is opened, never
/// followed). Anything already at a name, a key or a link, means a newer key:
/// nothing is written, and the transaction is never committed.
fn write_tree(at: KeyAt, tx: &Transaction, tree: &KeyTree) -> Result<(), String> {
    use winreg::enums::{KEY_CREATE_SUB_KEY, KEY_WRITE};
    let failed = |e: std::io::Error| format!("Restore stopped, nothing was changed. The backup was kept: {e}");
    let (above, leaf) = at.key.rsplit_once('\\').ok_or("This is not a valid Registry key path. It was kept.")?;
    let parent = match open_key(KeyAt { key: above, ..at }, None, KEY_READ | KEY_CREATE_SUB_KEY) {
        Ok(Some(parent)) => parent.key,
        Ok(None) => return Err("The Registry key it was in is gone, so it was not restored. The backup was kept.".into()),
        Err(e) => return Err(e.text(failed)),
    };
    let mut handles = vec![parent];
    let mut pending: Vec<(usize, &str, &KeyTree)> = vec![(0, leaf, tree)];
    while let Some((above, name, node)) = pending.pop() {
        let (created, new) = create_level(&handles[above], name, tx, KEY_READ | KEY_WRITE | at.view.flag()).map_err(failed)?;
        if !new {
            return Err("A newer Registry key is present. It was kept.".into());
        }
        for (name, value) in &node.values {
            created.set_raw_value(name, &value.raw_value()?).map_err(failed)?;
        }
        handles.push(created);
        let index = handles.len() - 1;
        for child in &node.children {
            pending.push((index, &child.name, child));
        }
    }
    Ok(())
}

// Registry values.

/// R37: a value goes while it holds exactly the data the scan read. The values
/// beside it are not compared: lists such as MuiCache, UserAssist and Run
/// change all the time, and the backup restores this one value only.
fn remove_value(view: View, key: &str, name: &str, scanned: &StoredValue, places: &Places) -> Removal {
    const WHAT: &str = "The Registry value";
    if let Err(why) = guard::check_value(Scope::User, key, name, places) {
        return Removal::changed(WHAT, &why);
    }
    // The key, and every key on the way to it, as itself: no link (E1).
    match open_key(KeyAt { hive: Scope::User, view, key }, None, KEY_READ) {
        Ok(Some(_)) => {}
        Ok(None) => return Removal::changed(WHAT, "It is no longer there."),
        Err(KeyError::Linked(_)) => return Removal::failed("The Registry key is a link to another key. The value was kept."),
        Err(KeyError::Os(e)) => return Removal::failed(format!("Could not read the Registry key, so it was kept: {e}")),
    }
    let backup = match Backup::of_cleanup_value(view, key, name) {
        Ok(Some(backup)) => backup,
        Ok(None) => return Removal::changed(WHAT, "It is no longer there."),
        Err(e) => return Removal::failed(e),
    };
    if !matches!(&backup, Backup::Value { before, .. } if before == scanned) {
        return Removal::changed(WHAT, "It holds other data than the scan saw.");
    }
    // Transactional: the value goes only if it still holds that data.
    match backup.remove_if_unchanged() {
        Ok(()) => Removal { outcome: Outcome::Removed, restore: None, backup: Some(backup) },
        Err(e) => Removal::failed(e),
    }
}

/// A value backup file (`Restore::Value` and `Restore::FirewallRule` name it):
/// where the value was and its exact type and bytes. The administrator helper
/// writes these for machine-wide values and firewall rules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueBackup {
    pub hive: Scope,
    pub view: View,
    pub key: String,
    pub name: String,
    pub value: StoredValue,
}

/// The most text a value's name may hold to be removed or put back (as
/// `leftovers::safe_values` reads them).
const LONGEST_VALUE_NAME: usize = 2047;

/// R37 with its backup kept as a file: the value goes while it holds exactly
/// the data the scan read (the values beside it are not compared), all in one
/// Registry transaction that first writes to the key, so a write from outside
/// makes the commit fail instead of being lost. The backup is written and read
/// back before the commit. For the administrator helper's machine-wide values;
/// the same code for any hive.
pub(super) fn remove_value_in(at: KeyAt, name: &str, scanned: &StoredValue, places: &Places, backups: &dyn Backups) -> Removal {
    const WHAT: &str = "The Registry value";
    const CHANGED: &str = "The value changed during removal. Scan again.";
    let KeyAt { hive: scope, view, key } = at;
    if key.split('\\').any(str::is_empty) || name.contains('\0') || name.chars().count() > LONGEST_VALUE_NAME {
        return Removal::failed("This is not a Registry value MYLE can remove. It was kept.");
    }
    if let Err(why) = guard::check_value(scope, key, name, places) {
        return Removal::changed(WHAT, &why);
    }
    if cleanup::is_compatibility_key(key) && !inventory::missing_on_local_drive(Path::new(name)) {
        return Removal::failed(cleanup::COMPATIBILITY_BLOCKED);
    }
    let tx = match Transaction::new() {
        Ok(tx) => tx,
        Err(e) => return Removal::failed(format!("Windows could not start the Registry change: {e}")),
    };
    // The key, and every key on the way to it, as itself (E1).
    let open = match open_key(at, Some(&tx), KEY_READ | KEY_SET_VALUE) {
        Ok(Some(open)) => open.key,
        Ok(None) => return Removal::changed(WHAT, "It is no longer there."),
        Err(KeyError::Linked(message)) => return Removal::failed(message),
        Err(KeyError::Os(e)) if is_access_denied(&e) => return Removal::failed(CANNOT_LOCK),
        Err(KeyError::Os(e)) => return Removal::failed(format!("Could not read the Registry key, so it was kept: {e}")),
    };
    if let Err(e) = lock_key(&open) {
        return Removal::failed(e);
    }
    match open.get_raw_value(name).map(StoredValue::from) {
        Ok(now) if now == *scanned => {}
        Ok(_) => return Removal::changed(WHAT, "It holds other data than the scan saw."),
        Err(e) if e.kind() == ErrorKind::NotFound => return Removal::changed(WHAT, "It is no longer there."),
        Err(e) if aborted(&e) => return Removal::failed(CHANGED),
        Err(e) => return Removal::failed(format!("Could not read the Registry value, so it was kept: {e}")),
    }
    let backup = ValueBackup { hive: scope, view, key: key.to_string(), name: name.to_string(), value: scanned.clone() };
    let file = match serde_json::to_vec(&backup).map_err(|e| e.to_string()).and_then(|bytes| {
        write_backup(backups, &bytes, &backup, MAX_BACKUP_BYTES)
    }) {
        Ok(file) => file,
        Err(e) => return Removal::failed(format!("No backup could be made, so it was kept: {e}")),
    };
    let discard = |message: &str| {
        backups.discard(&file);
        Removal::failed(message)
    };
    match open.delete_value(name) {
        Ok(()) => {}
        Err(e) if aborted(&e) => return discard(CHANGED),
        Err(e) => return discard(&format!("Windows could not delete the Registry value, so it was kept: {e}")),
    }
    if open.get_raw_value(name).is_ok() {
        return discard("Windows still reports the Registry value. It was kept.");
    }
    drop(open);
    let restore = Restore::Value { file: file.clone(), hive: scope, view };
    if tx.commit().is_ok() {
        return Removal { outcome: Outcome::Removed, restore: Some(restore), backup: None };
    }
    // Not committed, so nothing changed. The backup goes once the value is
    // known to be there still.
    match value_now(at, name) {
        Ok(Some(_)) => discard(CHANGED),
        _ => Removal {
            outcome: Outcome::Failed(
                "Windows did not confirm removing the Registry value. Its backup was kept. Scan again.".into(),
            ),
            restore: Some(restore),
            backup: None,
        },
    }
}

/// Writes to the key inside its transaction (a value set and deleted again),
/// so a write from outside from now on makes the commit fail.
fn lock_key(open: &winreg::RegKey) -> Result<(), String> {
    let lock = format!("MYLE-lock-{}", uuid::Uuid::new_v4().simple());
    let marker = winreg::RegValue { bytes: Vec::new().into(), vtype: winreg::enums::RegType::REG_NONE };
    open.set_raw_value(&lock, &marker).and_then(|()| open.delete_value(&lock)).map_err(|e| {
        if is_access_denied(&e) {
            CANNOT_LOCK.to_string()
        } else if aborted(&e) {
            CHANGED_DURING.to_string()
        } else {
            format!("Could not prepare the Registry key for removal, so it was kept: {e}")
        }
    })
}

/// The value as it is now, outside any transaction; `None` when it is not there.
fn value_now(at: KeyAt, name: &str) -> Result<Option<StoredValue>, String> {
    let open = match open_key(at, None, KEY_READ) {
        Ok(Some(open)) => open.key,
        Ok(None) => return Ok(None),
        Err(e) => return Err(e.text(|e| e.to_string())),
    };
    match open.get_raw_value(name).map(StoredValue::from) {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Puts one value back from a backup file `backups` keeps (R37): written while
/// no value of that name is there; one with the same data means it is already
/// back, and one with other data is newer and kept. The values beside it are
/// not compared. `check` judges the backup's contents before anything is
/// written (the administrator helper's deny list).
pub(super) fn restore_value_in(
    hive: Scope,
    file: &Path,
    view: View,
    backups: &dyn Backups,
    check: impl FnOnce(&ValueBackup) -> Result<(), String>,
) -> Result<(), String> {
    let backup: ValueBackup = read_backup(backups, file)?;
    if backup.hive != hive
        || backup.view != view
        || backup.key.split('\\').any(str::is_empty)
        || backup.name.is_empty()
        || backup.name.contains('\0')
        || backup.name.chars().count() > LONGEST_VALUE_NAME
    {
        return Err("The backup does not match the value it was made for. It was not used.".into());
    }
    check(&backup)?;
    let raw = backup.value.raw_value()?;
    let tx = Transaction::new().map_err(|e| format!("Windows could not start the Registry change: {e}"))?;
    // The key, and every key on the way to it, as itself (E1).
    let open = match open_key(KeyAt { hive, view, key: &backup.key }, Some(&tx), KEY_READ | KEY_SET_VALUE) {
        Ok(Some(open)) => open.key,
        Ok(None) => return Err("The Registry key the value was in is gone. The backup was kept.".into()),
        Err(KeyError::Linked(_)) => return Err("A Registry key on the way to it is a link to another key. Nothing was restored.".into()),
        Err(KeyError::Os(e)) => return Err(format!("Could not open the Registry key. The backup was kept: {e}")),
    };
    match open.get_raw_value(&backup.name).map(StoredValue::from) {
        Ok(now) if now == backup.value => return Ok(()),
        Ok(_) => return Err("A newer value is present. It was kept.".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Could not read the Registry value. The backup was kept: {e}")),
    }
    open.set_raw_value(&backup.name, &raw).map_err(|e| format!("Restore stopped. The backup was kept: {e}"))?;
    if open.get_raw_value(&backup.name).map(StoredValue::from).ok().as_ref() != Some(&backup.value) {
        return Err("Windows could not verify the restored value. The backup was kept.".into());
    }
    drop(open);
    tx.commit().map_err(|e| format!("Windows could not complete the restore. The backup was kept: {e}"))
}

// The administrator helper's files and folders.

/// Opens a folder itself (never through a link) to list it, sharing all but
/// deletion: while the handle is open nobody can rename or delete the folder.
/// (A handle that may only read attributes, as `cleanup::hold_parent_directories`
/// opens, would not do: Windows leaves such handles out of its sharing checks.)
/// `None` when it is not a plain folder or cannot be opened so.
pub(super) fn hold_folder(folder: &Path) -> Option<std::fs::File> {
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
        GetFileInformationByHandle,
    };
    let held = std::fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(folder)
        .ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open; `info` receives the answer.
    let read = unsafe { GetFileInformationByHandle(std::os::windows::io::AsRawHandle::as_raw_handle(&held), &mut info) } != 0;
    let plain = info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) == FILE_ATTRIBUTE_DIRECTORY;
    (read && plain).then_some(held)
}

/// Every folder above `path` held (`hold_folder`), from the drive down: none
/// can be renamed, deleted or replaced by a link while the administrator
/// helper works on what is inside.
fn hold_parents(path: &Path) -> Result<Vec<std::fs::File>, String> {
    let parents: Vec<&Path> = path.ancestors().skip(1).filter(|p| p.has_root()).collect();
    parents
        .into_iter()
        .rev()
        .map(|folder| hold_folder(folder).ok_or_else(|| "A folder above this item could not be locked. Scan again.".to_string()))
        .collect()
}

/// The administrator helper's Recycle: a file or folder the user may not
/// delete. Checked again as the user's own removal is (the deny list, that it
/// is still the very item the scan saw, reached through no link), every folder
/// above it held while the shell works (`hold_parents`). Which installed app
/// uses it was checked by the app before it asked: the helper may run as
/// another account.
pub(super) fn recycle_as_admin(path: &Path, identity: &FileIdentity, dir: bool, places: &Places) -> Outcome {
    let what = if dir { "The folder" } else { "The file" };
    let changed = |why: &str| Removal::changed(what, why).outcome;
    if let Err(why) = guard::check_path(path, places, None) {
        return changed(&why);
    }
    // Held first, so what is checked next stays so until the shell is done.
    let _parents = match hold_parents(path) {
        Ok(parents) => parents,
        Err(e) => return Outcome::Failed(e),
    };
    if let Err(why) = still_the_same(path, identity) {
        return changed(&why);
    }
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() != dir) {
        return changed("It is no longer the same kind of item.");
    }
    let (checked, expected) = (path.to_path_buf(), identity.clone());
    match recycle_now(path, dir, Arc::new(move || still_the_same(&checked, &expected).is_ok())) {
        Outcome::NeedsAdmin => Outcome::Failed("Windows refused to remove it even with administrator rights.".into()),
        outcome => outcome,
    }
}

/// Deletes a file (or an empty folder) when Windows next starts
/// (`MOVEFILE_DELAY_UNTIL_REBOOT`): for one that is in use and cannot be
/// recycled now. Asked for on its own, never instead of the Recycle Bin. Windows
/// deletes it by its path then, so the administrator helper asks this only for
/// a path no one but an administrator can change on the way
/// (`elevated::protected::only_administrators_can_move`).
pub(super) fn delete_on_restart(path: &Path, identity: &FileIdentity, places: &Places) -> Outcome {
    let changed = |why: &str| Removal::changed("The item", why).outcome;
    if let Err(why) = guard::check_path(path, places, None) {
        return changed(&why);
    }
    let _parents = match hold_parents(path) {
        Ok(parents) => parents,
        Err(e) => return Outcome::Failed(e),
    };
    if let Err(why) = still_the_same(path, identity) {
        return changed(&why);
    }
    if std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
        && std::fs::read_dir(path).map_or(true, |mut entries| entries.next().is_some())
    {
        return Outcome::Failed("Only a file or an empty folder can be removed when Windows restarts. It was kept.".into());
    }
    match schedule_delete(path) {
        Ok(()) => Outcome::Scheduled,
        Err(e) => Outcome::Failed(format!("Windows could not schedule it for removal: {e}")),
    }
}

/// `MoveFileExW(path, NULL, MOVEFILE_DELAY_UNTIL_REBOOT)`: needs administrator rights.
pub(super) fn schedule_delete(path: &Path) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call; a null new name means "delete".
    if unsafe { MoveFileExW(wide.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

// Through the administrator helper (`elevated`), from the app.

/// Removes one finding through the administrator helper (one UAC prompt per
/// session): machine-wide keys and values, services and drivers, scheduled
/// tasks, firewall rules, and files the user may not delete. The helper checks
/// everything again itself and keeps the backups in its admin-only folder
/// (`%ProgramData%\MYLE\uninstall-backups\<SID>\<job_id>`). What puts it back is
/// returned with the outcome. A request too large for the helper to read is
/// never sent (G6).
pub(super) async fn remove_as_admin(
    target: &Target,
    job_id: &str,
    approval: &mut super::elevated::CleanupApproval,
) -> (Outcome, Option<Restore>) {
    use super::elevated::Request;
    let job_id = job_id.to_string();
    let request = match target {
        Target::Key { hive: Scope::Machine, view, key } => Request::DeleteKey { view: *view, key: key.clone(), job_id },
        Target::Value { hive: Scope::Machine, view, key, name, data } => {
            Request::DeleteValue { view: *view, key: key.clone(), name: name.clone(), data: data.clone(), job_id }
        }
        Target::Path { path, identity, dir } => {
            Request::DeletePath { path: path.clone(), identity: identity.clone(), dir: *dir }
        }
        Target::Service { name, driver } => Request::DeleteService { name: name.clone(), driver: *driver, job_id },
        Target::Task { path } => Request::DeleteTask { path: path.clone(), job_id },
        Target::FirewallRule { id } => Request::RemoveFirewallRule { id: id.clone(), job_id },
        Target::Key { hive: Scope::User, .. } | Target::Value { hive: Scope::User, .. } => {
            return (Outcome::Failed("The current user's own items are removed without administrator rights.".into()), None);
        }
        Target::File { .. } | Target::Registry(_) => {
            return (Outcome::Failed("This item is removed by the earlier cleanup.".into()), None);
        }
    };
    // G6: the helper ends a session on a request over its line limit.
    if let Err(e) = super::elevated::fits(&request) {
        return (Outcome::Failed(e), None);
    }
    match approval.ask(&request).await {
        Ok(reply) => reply.into_outcome(),
        Err(e) => (Outcome::Failed(e), None),
    }
}

/// Deletes a file the Recycle Bin could not take because it is in use, when
/// Windows next starts (the administrator helper). Only on the user's own
/// choice, never automatically.
pub async fn delete_on_restart_as_admin(path: &Path, identity: &FileIdentity) -> Outcome {
    let request = super::elevated::Request::DeleteOnRestart { path: path.to_path_buf(), identity: identity.clone() };
    match super::elevated::ask(&request).await {
        Ok(reply) => reply.into_outcome().0,
        Err(e) => Outcome::Failed(e),
    }
}

/// Puts back what `remove_as_admin` removed, through the administrator helper,
/// which takes only backups it wrote itself. A firewall rule (and a service)
/// put back takes effect after Windows restarts (`history::Restore` says so).
pub async fn restore_as_admin(restore: &Restore) -> Result<(), String> {
    use super::elevated::{Reply, Request};
    let request = match restore {
        // The key recorded when it was removed (E1), never one read from the file.
        Restore::KeyTree { file, hive: Scope::Machine, view, key: Some(key) } => {
            Request::ImportKeyTree { file: file.clone(), expected_key: key.clone(), view: *view }
        }
        Restore::KeyTree { hive: Scope::Machine, key: None, .. } => {
            return Err("This backup does not name its Registry key, so it cannot be restored.".into());
        }
        Restore::Value { file, hive: Scope::Machine, view } => Request::RestoreValue { file: file.clone(), view: *view },
        Restore::TaskXml { path, file } => Request::CreateTask { path: path.clone(), file: file.clone() },
        Restore::FirewallRule { id, data, file: Some(file) } => {
            Request::AddFirewallRule { id: id.clone(), data: data.clone(), file: file.clone() }
        }
        Restore::FirewallRule { file: None, .. } => {
            return Err("This firewall rule was removed without a backup MYLE can restore.".into());
        }
        Restore::KeyTree { hive: Scope::User, .. } | Restore::Value { hive: Scope::User, .. } => return restore_as_user(restore),
        Restore::MovedFile => return Err("Use the file's History entry to restore it.".into()),
        Restore::Unsupported => return Err("This backup was made by an earlier version and cannot be restored.".into()),
    };
    match super::elevated::ask(&request).await? {
        Reply::Done => Ok(()),
        Reply::Refused { message } | Reply::Failed { message, .. } => Err(message),
        _ => Err("The administrator helper gave an unexpected answer.".into()),
    }
}

/// Takes effect after Windows restarts: a firewall rule, or a service, put back.
pub(crate) const AFTER_RESTART: &str = "Takes effect after Windows restarts.";

/// History's message for a change put back (G7): the restore's note, if any
/// (`restore_note`), else none.
pub fn restored_message(restore: Option<&Restore>) -> Option<String> {
    restore.and_then(restore_note).map(str::to_string)
}

/// What History says beside a restore that worked (E8): a firewall rule, or a
/// service's key, written back takes effect only after Windows restarts.
pub fn restore_note(restore: &Restore) -> Option<&'static str> {
    let service = |key: &str| {
        let parts: Vec<&str> = key.split('\\').collect();
        parts.len() == 4
            && parts[0].eq_ignore_ascii_case("SYSTEM")
            && parts[2].eq_ignore_ascii_case("Services")
            && !parts[3].eq_ignore_ascii_case("EventLog")
    };
    match restore {
        Restore::FirewallRule { .. } => Some(AFTER_RESTART),
        Restore::KeyTree { hive: Scope::Machine, key: Some(key), .. } if service(key) => Some(AFTER_RESTART),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk_analyzer::delete;
    use crate::uninstall::cleanup::file_identity;
    use crate::uninstall::history;
    use crate::uninstall::inventory::{Identity, Scope, View};
    use crate::uninstall::leftovers::long_temp_dir;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use winreg::enums::{KEY_ALL_ACCESS, KEY_READ};

    /// This PC's places, gathered once for all these tests (each gathering asks
    /// Windows for every known folder; many at once slow the other tests down).
    fn this_pc() -> &'static Places {
        static PLACES: std::sync::OnceLock<Places> = std::sync::OnceLock::new();
        PLACES.get_or_init(Places::of_this_pc)
    }

    /// A test folder by its long name, removed with everything in it at the end.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = long_temp_dir().join(format!("myle-removal-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A test key in the current user's hive, removed in its view at the end.
    struct Key {
        path: String,
        view: View,
    }
    impl Key {
        /// `<parent>\MYLE-test-<uuid>` in the 64-bit view, created.
        fn new(parent: &str) -> Self {
            let key = Self { path: format!(r"{parent}\MYLE-test-{}", uuid::Uuid::new_v4().simple()), view: View::Registry64 };
            key.create("");
            key
        }
        /// A key below it (or itself, for `""`), created.
        fn create(&self, below: &str) -> winreg::RegKey {
            let path = if below.is_empty() { self.path.clone() } else { format!(r"{}\{below}", self.path) };
            Scope::User.key().create_subkey_with_flags(path, KEY_ALL_ACCESS | self.view.flag()).unwrap().0
        }
        fn at(&self, below: &str) -> String {
            format!(r"{}\{below}", self.path)
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            let (parent, leaf) = self.path.rsplit_once('\\').unwrap();
            if let Ok(parent) = Scope::User.key().open_subkey_with_flags(parent, KEY_ALL_ACCESS | self.view.flag()) {
                let _ = parent.delete_subkey_all(leaf);
            }
        }
    }

    /// A job id whose backups folder is removed at the end.
    struct Job(String);
    impl Job {
        fn new() -> Self {
            Self(format!("myle-test-{}", uuid::Uuid::new_v4().simple()))
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            if let Ok(root) = history::backups_root() {
                let _ = std::fs::remove_dir_all(root.join(&self.0));
            }
        }
    }

    fn exists(view: View, key: &str) -> bool {
        Scope::User.key().open_subkey_with_flags(key, KEY_READ | view.flag()).is_ok()
    }

    /// Every key below `key` (itself included) with its values: name, type, bytes.
    #[allow(clippy::type_complexity)]
    fn snapshot(view: View, key: &str) -> Vec<(String, Vec<(String, u32, Vec<u8>)>)> {
        let mut found = Vec::new();
        let mut pending = vec![key.to_string()];
        while let Some(path) = pending.pop() {
            let open = Scope::User.key().open_subkey_with_flags(&path, KEY_READ | view.flag()).unwrap();
            let mut values: Vec<_> = open
                .enum_values()
                .map(|value| {
                    let (name, value) = value.unwrap();
                    (name, value.vtype as u32, value.bytes.to_vec())
                })
                .collect();
            values.sort();
            for name in open.enum_keys() {
                pending.push(format!(r"{path}\{}", name.unwrap()));
            }
            found.push((path, values));
        }
        found.sort();
        found
    }

    /// Removes what a test put in the Recycle Bin (as `disk_analyzer::delete`'s
    /// tests do): `$I…` names the original path, `$R…` is the item itself.
    fn purge_from_bin(original: &Path) {
        let text = original.to_string_lossy().to_string();
        let wanted: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let bin = PathBuf::from(&text[..3]).join("$Recycle.Bin");
        let Ok(users) = std::fs::read_dir(&bin) else { return };
        for user in users.flatten() {
            let Ok(entries) = std::fs::read_dir(user.path()) else { continue };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Some(suffix) = name.strip_prefix("$I") else { continue };
                let Ok(info) = std::fs::read(entry.path()) else { continue };
                if info.windows(wanted.len()).any(|w| w == wanted.as_slice()) {
                    let item = user.path().join(format!("$R{suffix}"));
                    let _ = std::fs::remove_dir_all(&item).or_else(|_| std::fs::remove_file(&item));
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }

    fn path_target(path: &Path, dir: bool) -> Target {
        Target::Path { path: path.to_path_buf(), identity: file_identity(path).unwrap(), dir }
    }

    fn failure(removal: &Removal) -> &str {
        match &removal.outcome {
            Outcome::Failed(message) => message,
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    /// A per-user value as the scan finds it: its target, with the data it holds now.
    fn scanned_value(key: &str, name: &str) -> Target {
        let data = Scope::User.key().open_subkey_with_flags(key, KEY_READ).unwrap().get_raw_value(name).unwrap().into();
        Target::Value { hive: Scope::User, view: View::Registry64, key: key.into(), name: name.into(), data }
    }

    fn text_data(text: &str) -> StoredValue {
        let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        winreg::RegValue { bytes: bytes.into(), vtype: winreg::enums::RegType::REG_SZ }.into()
    }

    fn installed_at(location: &Path) -> Record {
        Record {
            identity: Identity::Desktop { scope: Scope::User, view: View::Registry64, key: "Other".into() },
            name: "Other Tool".into(),
            publisher: "Elsewhere".into(),
            version: "1.0".into(),
            location: Some(location.to_path_buf()),
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        }
    }

    // (a)
    #[test]
    fn a_folder_and_a_file_go_to_the_recycle_bin_and_are_gone() {
        let base = Folder::new();
        let wand = base.0.join("Wand");
        std::fs::create_dir_all(wand.join("cache")).unwrap();
        std::fs::write(wand.join("cache").join("a.bin"), b"123").unwrap();
        let log = base.0.join("Wand.log");
        std::fs::write(&log, b"log").unwrap();
        let places = this_pc();
        let folder = remove_as_user_among(&path_target(&wand, true), "unused", places, &[]);
        let file = remove_as_user_among(&path_target(&log, false), "unused", places, &[]);
        purge_from_bin(&wand);
        purge_from_bin(&log);
        assert_eq!(folder.outcome, Outcome::Recycled);
        assert_eq!(file.outcome, Outcome::Recycled);
        assert!(folder.restore.is_none() && folder.backup.is_none());
        assert!(std::fs::symlink_metadata(&wand).is_err());
        assert!(std::fs::symlink_metadata(&log).is_err());
    }

    // (b)
    #[test]
    fn a_user_key_is_exported_deleted_and_restored_with_identical_values() {
        let job = Job::new();
        let key = Key::new("Software");
        let wand = key.create("Wand");
        wand.set_value("Path", &r"C:\Program Files\Wand\wand.exe").unwrap();
        wand.set_value("Runs", &7u32).unwrap();
        key.create(r"Wand\Settings").set_value("Theme", &"dark").unwrap();
        drop(wand);
        let at = key.at("Wand");
        let before = snapshot(View::Registry64, &at);
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(removal.backup.is_none());
        let Some(restore @ Restore::KeyTree { file, hive: Scope::User, view: View::Registry64, .. }) = &removal.restore else {
            panic!("expected a key backup, got {:?}", removal.restore);
        };
        assert!(file.starts_with(history::backups_dir(&job.0).unwrap()), "{}", file.display());
        assert!(!exists(View::Registry64, &at));
        assert!(exists(View::Registry64, &key.path), "the parent key stays");
        restore_as_user(restore).unwrap();
        assert_eq!(snapshot(View::Registry64, &at), before);
    }

    fn raw(vtype: winreg::enums::RegType, bytes: Vec<u8>) -> winreg::RegValue<'static> {
        winreg::RegValue { bytes: bytes.into(), vtype }
    }

    fn utf16z(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    // AA1: what `reg export` loses comes back exactly.
    #[test]
    fn every_kind_of_value_and_a_deep_subtree_come_back_exactly() {
        use winreg::enums::RegType::{REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ};
        let job = Job::new();
        let key = Key::new("Software");
        let at = key.at("Wand");
        let wand = key.create("Wand");
        wand.set_raw_value("Lines", &raw(REG_SZ, utf16z("line1\r\nline2"))).unwrap();
        wand.set_raw_value("Nul", &raw(REG_SZ, utf16z("left\0right"))).unwrap();
        wand.set_raw_value("List", &raw(REG_MULTI_SZ, utf16z("a\0b\0"))).unwrap();
        wand.set_raw_value("Bytes", &raw(REG_BINARY, vec![0, 1, 2, 0xFF])).unwrap();
        wand.set_raw_value("", &raw(REG_SZ, Vec::new())).unwrap();
        wand.set_raw_value("Expand", &raw(REG_EXPAND_SZ, utf16z(r"%LOCALAPPDATA%\Wand"))).unwrap();
        wand.set_raw_value("Big", &raw(REG_QWORD, u64::MAX.to_le_bytes().to_vec())).unwrap();
        // Text that looks like a section of a `.reg` file.
        let fake = format!("x\r\n[HKEY_CURRENT_USER\\{at}\\Fake]\r\n\"v\"=\"w\"");
        wand.set_raw_value("Header", &raw(REG_SZ, utf16z(&fake))).unwrap();
        key.create(r"Wand\A\B\C\D\E\F").set_value("Deep", &"bottom").unwrap();
        key.create(r"Wand\A\Side").set_value("Twig", &1u32).unwrap();
        drop(wand);
        let before = snapshot(View::Registry64, &at);
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(!exists(View::Registry64, &at));
        let restore = removal.restore.unwrap();
        restore_as_user(&restore).unwrap();
        assert_eq!(snapshot(View::Registry64, &at), before);
        // A second restore finds it back already.
        restore_as_user(&restore).unwrap();
        assert_eq!(snapshot(View::Registry64, &at), before);
    }

    #[test]
    fn a_32_bit_user_key_comes_back_in_its_own_view() {
        let job = Job::new();
        let key = Key { path: format!(r"Software\Classes\CLSID\{{{}}}", uuid::Uuid::new_v4()), view: View::Registry32 };
        key.create("").set_value("", &"Wand class").unwrap();
        key.create("InprocServer32").set_value("", &r"C:\Program Files\MYLE-test\wand.dll").unwrap();
        assert!(!exists(View::Registry64, &key.path));
        let before = snapshot(View::Registry32, &key.path);
        let target = Target::Key { hive: Scope::User, view: View::Registry32, key: key.path.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(matches!(removal.restore, Some(Restore::KeyTree { view: View::Registry32, .. })));
        assert!(!exists(View::Registry32, &key.path));
        restore_as_user(removal.restore.as_ref().unwrap()).unwrap();
        assert_eq!(snapshot(View::Registry32, &key.path), before);
        assert!(!exists(View::Registry64, &key.path), "restored into the 32-bit view only");
    }

    #[test]
    fn a_user_value_is_removed_and_restored_beside_its_neighbors() {
        let job = Job::new();
        let key = Key::new("Software");
        let open = key.create("");
        open.set_value("Wand", &r#""C:\Program Files\Wand\wand.exe" --tray"#).unwrap();
        open.set_value("Other", &"keep").unwrap();
        open.set_value("Count", &3u32).unwrap();
        let before = snapshot(View::Registry64, &key.path);
        let target = scanned_value(&key.path, "Wand");
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(removal.restore.is_none(), "a value is never restored from a whole-key export");
        let Some(backup @ Backup::Value { .. }) = &removal.backup else {
            panic!("expected a value backup, got {:?}", removal.backup);
        };
        assert!(open.get_raw_value("Wand").is_err());
        assert_eq!(open.get_value::<String, _>("Other").unwrap(), "keep");
        assert_eq!(open.get_value::<u32, _>("Count").unwrap(), 3);
        backup.restore().unwrap();
        assert_eq!(snapshot(View::Registry64, &key.path), before);
    }

    /// `Software\MYLE-test-<uuid>` holding `Wand` and two neighbors.
    fn busy_list() -> Key {
        let key = Key::new("Software");
        let open = key.create("");
        open.set_value("Wand", &r#""C:\Program Files\Wand\wand.exe" --tray"#).unwrap();
        open.set_value("Other", &"keep").unwrap();
        open.set_value("Count", &3u32).unwrap();
        key
    }

    // R37
    #[test]
    fn a_user_value_goes_when_a_neighbor_changed_since_the_scan() {
        let job = Job::new();
        let key = busy_list();
        let target = scanned_value(&key.path, "Wand");
        let open = key.create("");
        open.set_value("Other", &"changed").unwrap();
        open.set_value("Newcomer", &1u32).unwrap();
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(open.get_raw_value("Wand").is_err());
        assert_eq!(open.get_value::<String, _>("Other").unwrap(), "changed");
        assert_eq!(open.get_value::<u32, _>("Newcomer").unwrap(), 1);
    }

    // R37
    #[test]
    fn a_user_value_whose_data_changed_since_the_scan_is_kept() {
        let job = Job::new();
        let key = busy_list();
        let target = scanned_value(&key.path, "Wand");
        key.create("").set_value("Wand", &r"C:\Program Files\Other\other.exe").unwrap();
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert!(failure(&removal).contains("changed. Scan again."), "{removal:?}");
        assert!(removal.backup.is_none());
        assert_eq!(key.create("").get_value::<String, _>("Wand").unwrap(), r"C:\Program Files\Other\other.exe");
    }

    // R37
    #[test]
    fn a_removed_value_comes_back_when_a_neighbor_changed() {
        let job = Job::new();
        let key = busy_list();
        let wand = key.create("").get_raw_value("Wand").unwrap();
        let removal = remove_as_user_among(&scanned_value(&key.path, "Wand"), &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        let open = key.create("");
        open.set_value("Other", &"changed").unwrap();
        open.set_value("Newcomer", &1u32).unwrap();
        removal.backup.as_ref().unwrap().restore().unwrap();
        assert_eq!(open.get_raw_value("Wand").unwrap(), wand);
        assert_eq!(open.get_value::<String, _>("Other").unwrap(), "changed");
        assert_eq!(open.get_value::<u32, _>("Newcomer").unwrap(), 1);
    }

    // R37
    #[test]
    fn restore_keeps_a_different_value_of_the_same_name() {
        let job = Job::new();
        let key = busy_list();
        let wand = key.create("").get_raw_value("Wand").unwrap();
        let removal = remove_as_user_among(&scanned_value(&key.path, "Wand"), &job.0, this_pc(), &[]);
        let backup = removal.backup.unwrap();
        let open = key.create("");
        open.set_value("Wand", &"newer").unwrap();
        assert_eq!(backup.restore().unwrap_err(), "A newer value is present. It was kept.");
        assert_eq!(open.get_value::<String, _>("Wand").unwrap(), "newer");
        // The same data again: it is already back.
        open.set_raw_value("Wand", &wand).unwrap();
        backup.restore().unwrap();
        assert_eq!(open.get_raw_value("Wand").unwrap(), wand);
    }

    // (c)
    #[test]
    fn a_folder_replaced_since_the_scan_is_refused() {
        let base = Folder::new();
        let wand = base.0.join("Wand");
        std::fs::create_dir(&wand).unwrap();
        let target = path_target(&wand, true);
        let other = base.0.join("Wand-new");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("new.txt"), b"someone else's").unwrap();
        std::fs::remove_dir(&wand).unwrap();
        std::fs::rename(&other, &wand).unwrap();
        let removal = remove_as_user_among(&target, "unused", this_pc(), &[]);
        assert!(failure(&removal).contains("changed. Scan again."), "{removal:?}");
        assert!(wand.join("new.txt").exists());
    }

    // (d)
    #[test]
    fn a_folder_whose_parent_became_a_junction_is_refused() {
        let base = Folder::new();
        let parent = base.0.join("Parent");
        let wand = parent.join("Wand");
        std::fs::create_dir_all(&wand).unwrap();
        std::fs::write(wand.join("a.bin"), b"x").unwrap();
        let target = path_target(&wand, true);
        // The same folder, now reached through a junction: its identity still matches.
        let real = base.0.join("Real");
        std::fs::rename(&parent, &real).unwrap();
        let cmd = crate::apps::process::system32("cmd.exe");
        let made = Command::new(&cmd).args(["/c", "mklink", "/J"]).arg(&parent).arg(&real).output().unwrap();
        assert!(made.status.success());
        let Target::Path { identity, .. } = &target else { unreachable!() };
        assert_eq!(&file_identity(&wand).unwrap(), identity);
        let removal = remove_as_user_among(&target, "unused", this_pc(), &[]);
        let _ = Command::new(&cmd).args(["/c", "rmdir"]).arg(&parent).output();
        assert!(failure(&removal).contains("changed. Scan again."), "{removal:?}");
        assert!(real.join("Wand").join("a.bin").exists());
    }

    #[test]
    fn the_deny_list_is_asked_again_at_removal_time() {
        let job = Job::new();
        // A folder the deny list now refuses (here: named as MYLE's own).
        let base = Folder::new();
        let wand = base.0.join("Wand");
        std::fs::create_dir(&wand).unwrap();
        let places = Places { windows: vec![PathBuf::from(r"C:\Windows")], myle: vec![base.0.clone()], ..Default::default() };
        let removal = remove_as_user_among(&path_target(&wand, true), "unused", &places, &[]);
        assert!(failure(&removal).contains("Scan again."), "{removal:?}");
        assert!(wand.exists());
        // A key and a value below `Software\Microsoft`, which the deny list refuses.
        let key = Key::new(r"Software\Microsoft");
        key.create("").set_value("Wand", &"x").unwrap();
        let places = this_pc();
        let as_key = Target::Key { hive: Scope::User, view: View::Registry64, key: key.path.clone() };
        let as_value = scanned_value(&key.path, "Wand");
        for target in [as_key, as_value] {
            let removal = remove_as_user_among(&target, &job.0, places, &[]);
            assert!(failure(&removal).contains("Scan again."), "{removal:?}");
            assert!(removal.restore.is_none() && removal.backup.is_none());
        }
        assert_eq!(key.create("").get_value::<String, _>("Wand").unwrap(), "x");
    }

    /// A Registry link at `at` to `to` (both in the current user's hive), deleted
    /// at the end. Volatile, so it would not outlive the session either way.
    struct Link(windows_sys::Win32::System::Registry::HKEY);
    impl Link {
        fn new(at: &str, to: &str) -> Self {
            use windows_sys::Win32::System::Registry::{
                HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_CREATE_LINK, REG_LINK, REG_OPTION_CREATE_LINK,
                REG_OPTION_VOLATILE, RegCreateKeyExW, RegSetValueExW,
            };
            let out = Command::new(crate::apps::process::system32("whoami.exe")).args(["/user", "/fo", "csv", "/nh"]).output().unwrap();
            let sid = String::from_utf8_lossy(&out.stdout).trim().rsplit(',').next().unwrap().trim_matches('"').to_string();
            assert!(sid.starts_with("S-1-"), "{sid}");
            let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let target: Vec<u8> = format!(r"\REGISTRY\USER\{sid}\{to}").encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut handle = std::ptr::null_mut();
            // SAFETY: NUL-terminated names; `target` is the link's path without a NUL, as Windows wants it.
            unsafe {
                let created = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(at).as_ptr(),
                    0,
                    std::ptr::null(),
                    REG_OPTION_CREATE_LINK | REG_OPTION_VOLATILE,
                    KEY_ALL_ACCESS | KEY_CREATE_LINK,
                    std::ptr::null(),
                    &mut handle,
                    std::ptr::null_mut(),
                );
                assert_eq!(created, 0);
                let set = RegSetValueExW(handle, wide("SymbolicLinkValue").as_ptr(), 0, REG_LINK, target.as_ptr(), target.len() as u32);
                assert_eq!(set, 0);
            }
            Self(handle)
        }
    }
    impl Drop for Link {
        fn drop(&mut self) {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
            use windows_sys::Win32::System::Registry::RegCloseKey;
            let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain([0]).collect();
            // SAFETY: NtDeleteKey takes the open key handle; deleting through it removes the link itself.
            unsafe {
                if let Some(delete) = GetProcAddress(GetModuleHandleW(ntdll.as_ptr()), c"NtDeleteKey".as_ptr().cast()) {
                    let delete: unsafe extern "system" fn(*mut std::ffi::c_void) -> i32 = std::mem::transmute(delete);
                    delete(self.0);
                }
                RegCloseKey(self.0);
            }
        }
    }

    /// Replaces a test key's permissions (SDDL) and gives everyone full access back at the end.
    struct Permissions(String);
    impl Permissions {
        fn set(key: &str, sddl: &str) -> Self {
            set_permissions(key, sddl);
            Self(key.to_string())
        }
    }
    impl Drop for Permissions {
        fn drop(&mut self) {
            set_permissions(&self.0, "D:P(A;;KA;;;WD)");
        }
    }

    fn set_permissions(key: &str, sddl: &str) {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegSetKeySecurity};
        const WRITE_DAC: u32 = 0x0004_0000;
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        // SAFETY: NUL-terminated strings; the descriptor Windows allocates is freed, the key closed.
        unsafe {
            let mut handle = std::ptr::null_mut();
            assert_eq!(RegOpenKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, KEY_READ | WRITE_DAC, &mut handle), 0);
            let mut descriptor = std::ptr::null_mut();
            assert_ne!(
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    wide(sddl).as_ptr(),
                    SDDL_REVISION_1,
                    &mut descriptor,
                    std::ptr::null_mut()
                ),
                0
            );
            let set = RegSetKeySecurity(handle, DACL_SECURITY_INFORMATION, descriptor);
            LocalFree(descriptor);
            RegCloseKey(handle);
            assert_eq!(set, 0);
        }
    }

    #[test]
    fn a_key_that_cannot_be_deleted_whole_is_kept_whole() {
        let job = Job::new();
        let key = Key::new("Software");
        key.create(r"Wand\A").set_value("a", &"1").unwrap();
        key.create(r"Wand\B").set_value("b", &"2").unwrap();
        let at = key.at("Wand");
        let before = snapshot(View::Registry64, &at);
        // Everyone may read `B`, nobody may delete it.
        let locked = Permissions::set(&key.at(r"Wand\B"), "D:P(D;;SD;;;WD)(A;;KA;;;WD)");
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        drop(locked);
        // Windows can enforce the delete restriction while opening the key or during deletion.
        let reason = failure(&removal);
        assert!(
            reason == CANNOT_LOCK || reason.starts_with("Windows could not delete the Registry key, so nothing was removed:"),
            "{removal:?}"
        );
        assert!(removal.restore.is_none());
        assert_eq!(snapshot(View::Registry64, &at), before, "all of it stays, `A` included");
        let backups = history::backups_root().unwrap().join(&job.0);
        assert!(std::fs::read_dir(&backups).map_or(true, |mut entries| entries.next().is_none()));
    }

    #[test]
    fn a_registry_link_is_never_followed() {
        let job = Job::new();
        let key = Key::new("Software");
        key.create("Victim").set_value("Keep", &"me").unwrap();
        key.create("Wand").set_value("Path", &"x").unwrap();
        let places = this_pc();
        let _inside = Link::new(&key.at(r"Wand\Link"), &key.at("Victim"));
        let _itself = Link::new(&key.at("Shortcut"), &key.at("Victim"));
        for target in [
            // A key that holds a link, a key that is one, and a value read through one.
            Target::Key { hive: Scope::User, view: View::Registry64, key: key.at("Wand") },
            Target::Key { hive: Scope::User, view: View::Registry64, key: key.at("Shortcut") },
            scanned_value(&key.at("Shortcut"), "Keep"),
        ] {
            let removal = remove_as_user_among(&target, &job.0, places, &[]);
            assert!(failure(&removal).contains("link"), "{removal:?}");
        }
        assert_eq!(key.create("Victim").get_value::<String, _>("Keep").unwrap(), "me");
        assert!(exists(View::Registry64, &key.at("Wand")));
    }

    #[test]
    fn a_key_or_value_that_is_gone_is_reported_and_nothing_is_backed_up() {
        let job = Job::new();
        let key = Key::new("Software");
        key.create("").set_value("Other", &"keep").unwrap();
        let places = this_pc();
        let missing_key = Target::Key { hive: Scope::User, view: View::Registry64, key: key.at("Wand") };
        let missing_value = Target::Value {
            hive: Scope::User,
            view: View::Registry64,
            key: key.path.clone(),
            name: "Wand".into(),
            data: text_data("x"),
        };
        for target in [missing_key, missing_value] {
            let removal = remove_as_user_among(&target, &job.0, places, &[]);
            assert!(failure(&removal).contains("Scan again."), "{removal:?}");
            assert!(removal.restore.is_none() && removal.backup.is_none());
        }
        let backups = history::backups_root().unwrap().join(&job.0);
        assert!(std::fs::read_dir(&backups).map_or(true, |mut entries| entries.next().is_none()));
    }

    #[test]
    fn a_folder_another_installed_app_now_uses_is_kept() {
        let base = Folder::new();
        let wand = base.0.join("Wand");
        std::fs::create_dir_all(wand.join("Plugin")).unwrap();
        let others = [installed_at(&wand.join("Plugin"))];
        let removal = remove_as_user_among(&path_target(&wand, true), "unused", this_pc(), &others);
        assert!(failure(&removal).contains("Another installed app"), "{removal:?}");
        assert!(wand.join("Plugin").exists());
    }

    #[test]
    fn machine_wide_items_services_tasks_and_rules_need_administrator() {
        let job = Job::new();
        let key = format!(r"SOFTWARE\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let places = this_pc();
        for target in [
            Target::Key { hive: Scope::Machine, view: View::Registry64, key: key.clone() },
            Target::Value { hive: Scope::Machine, view: View::Registry32, key, name: "Wand".into(), data: text_data("x") },
            Target::Service { name: "MYLE-test".into(), driver: false },
            Target::Task { path: r"\MYLE-test".into() },
            Target::FirewallRule { id: "{MYLE-test}".into() },
        ] {
            assert_eq!(remove_as_user_among(&target, &job.0, places, &[]).outcome, Outcome::NeedsAdmin);
        }
    }

    fn icacls(path: &Path, args: &[&str]) {
        let done = Command::new(crate::apps::process::system32("icacls.exe")).arg(path).args(args).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
    }

    /// Takes the test's "deny everyone" entries off these folders at the end.
    struct Denied(Vec<PathBuf>);
    impl Drop for Denied {
        fn drop(&mut self) {
            for path in &self.0 {
                let _ = Command::new(crate::apps::process::system32("icacls.exe")).arg(path).args(["/remove:d", "*S-1-1-0"]).output();
            }
        }
    }

    #[test]
    fn a_folder_the_user_may_not_delete_needs_administrator() {
        let base = Folder::new();
        let locked = base.0.join("Locked");
        let wand = locked.join("Wand");
        std::fs::create_dir_all(&wand).unwrap();
        let target = path_target(&wand, true);
        // Everyone is denied deleting it, and deleting what its folder holds.
        assert!(may_delete(&wand).unwrap());
        let denied = Denied(vec![wand.clone(), locked.clone()]);
        icacls(&locked, &["/deny", "*S-1-1-0:(DC)"]);
        icacls(&wand, &["/deny", "*S-1-1-0:(DE)"]);
        // Known before the shell is asked, so it never has to ask for administrator rights.
        assert!(!may_delete(&wand).unwrap());
        let removal = remove_as_user_among(&target, "unused", this_pc(), &[]);
        drop(denied);
        purge_from_bin(&wand);
        assert_eq!(removal.outcome, Outcome::NeedsAdmin);
        assert!(wand.exists());
    }

    #[test]
    fn a_file_held_open_names_the_program_holding_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = Folder::new();
        let log = base.0.join("Wand.log");
        std::fs::write(&log, b"log").unwrap();
        let target = path_target(&log, false);
        // Held without letting anyone delete it, as a running program does.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&log).unwrap();
        let removal = remove_as_user_among(&target, "unused", this_pc(), &[]);
        drop(held);
        purge_from_bin(&log);
        assert_names_this_program(failure(&removal));
        assert!(log.exists());
    }

    /// Restart Manager may report the executable's name with or without its extension.
    fn assert_names_this_program(message: &str) {
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_string_lossy();
        let stem = exe.file_stem().unwrap().to_string_lossy();
        assert!(message == format!("In use by {name}") || message == format!("In use by {stem}"), "{message}");
    }

    #[test]
    fn a_folder_with_a_file_held_open_names_the_program_holding_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = Folder::new();
        let wand = base.0.join("Wand");
        std::fs::create_dir(&wand).unwrap();
        std::fs::write(wand.join("Wand.log"), b"log").unwrap();
        let target = path_target(&wand, true);
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(wand.join("Wand.log")).unwrap();
        let removal = remove_as_user_among(&target, "unused", this_pc(), &[]);
        drop(held);
        purge_from_bin(&wand);
        assert_names_this_program(failure(&removal));
        assert!(wand.join("Wand.log").exists());
    }

    #[test]
    fn what_the_recycle_bin_refuses_reads_as_an_outcome() {
        let base = Folder::new();
        let file = base.0.join("a.bin");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(after_recycle(Ok(()), &file, false), Outcome::Recycled);
        assert_eq!(after_recycle(Err(delete::NO_BIN.into()), &file, false), Outcome::TooLargeForBin);
        assert_eq!(after_recycle(Err(delete::ADMIN.into()), &file, false), Outcome::NeedsAdmin);
        // Nothing holds it, so the shell's own words stand.
        assert_eq!(after_recycle(Err(delete::IN_USE.into()), &file, false), Outcome::Failed(delete::IN_USE.into()));
        assert_eq!(after_recycle(Err("Odd.".into()), &file, false), Outcome::Failed("Odd.".into()));
    }

    /// A key backup file for `key` holding one text value `Path` = "x".
    fn backup_of(key: &str, name: &str, hive: Scope, view: View) -> KeyBackup {
        let value: StoredValue = raw(winreg::enums::RegType::REG_SZ, utf16z("x")).into();
        KeyBackup {
            hive,
            view,
            key: key.to_string(),
            tree: KeyTree { name: name.to_string(), values: vec![("Path".into(), value)], children: Vec::new() },
        }
    }

    fn write_json(file: &Path, backup: &KeyBackup) {
        std::fs::write(file, serde_json::to_vec(backup).unwrap()).unwrap();
    }

    #[test]
    fn restore_takes_only_a_current_user_backup_from_myles_own_folder() {
        let job = Job::new();
        let key = Key::new("Software");
        let wand = key.at("Wand");
        let restore = |file: PathBuf, view| restore_as_user(&Restore::KeyTree { file, hive: Scope::User, view, key: None });
        let valid = backup_of(&wand, "Wand", Scope::User, View::Registry64);
        // Outside MYLE's backups.
        let base = Folder::new();
        let outside = base.0.join("wand.json");
        write_json(&outside, &valid);
        assert!(restore(outside, View::Registry64).is_err());
        let dir = history::backups_dir(&job.0).unwrap();
        // A tree that is not the key's, a backup of another hive, or of another view.
        for (name, backup, view) in [
            ("other.json", backup_of(&wand, "Other", Scope::User, View::Registry64), View::Registry64),
            ("machine.json", backup_of(&wand, "Wand", Scope::Machine, View::Registry64), View::Registry64),
            ("view.json", valid.clone(), View::Registry32),
        ] {
            let file = dir.join(name);
            write_json(&file, &backup);
            assert!(restore(file, view).is_err(), "{name}");
        }
        assert!(!exists(View::Registry64, &wand));
        assert!(!exists(View::Registry32, &wand));
        // Something that is not a backup at all.
        let junk = dir.join("junk.json");
        std::fs::write(&junk, b"[HKEY_CURRENT_USER\\Software]").unwrap();
        assert!(restore(junk, View::Registry64).is_err());
        // The machine hive needs the administrator helper.
        let file = dir.join("wand.json");
        write_json(&file, &valid);
        let machine = Restore::KeyTree { file: file.clone(), hive: Scope::Machine, view: View::Registry64, key: None };
        assert!(restore_as_user(&machine).is_err());
        assert!(!exists(View::Registry64, &wand));
        // The same file, for the current user, from MYLE's backups.
        restore(file, View::Registry64).unwrap();
        assert_eq!(key.create("Wand").get_value::<String, _>("Path").unwrap(), "x");
    }

    #[test]
    fn restore_over_a_changed_key_is_refused_and_writes_nothing() {
        let job = Job::new();
        let key = Key::new("Software");
        key.create("Wand").set_value("Path", &"old").unwrap();
        key.create(r"Wand\Settings").set_value("Theme", &"dark").unwrap();
        let at = key.at("Wand");
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(removal.outcome, Outcome::Removed);
        let restore = removal.restore.unwrap();
        // The app came back and wrote its key anew, without `Settings`.
        key.create("Wand").set_value("Path", &"new").unwrap();
        let newer = snapshot(View::Registry64, &at);
        assert_eq!(restore_as_user(&restore).unwrap_err(), "A newer Registry key is present. It was kept.");
        assert_eq!(snapshot(View::Registry64, &at), newer, "nothing was written");
        Scope::User.key().delete_subkey_all(&at).unwrap();
        restore_as_user(&restore).unwrap();
        assert_eq!(key.create("Wand").get_value::<String, _>("Path").unwrap(), "old");
        assert_eq!(key.create(r"Wand\Settings").get_value::<String, _>("Theme").unwrap(), "dark");
    }

    // AA2
    #[test]
    fn an_item_the_shell_time_check_refuses_reads_as_changed() {
        let base = Folder::new();
        let log = base.0.join("Wand.log");
        std::fs::write(&log, b"log").unwrap();
        let outcome = recycle_now(&log, false, Arc::new(|| false));
        assert_eq!(outcome, Outcome::Failed("The item changed since the scan. Scan again.".into()));
        assert!(log.exists());
    }

    // AA2
    #[test]
    fn a_folder_above_that_cannot_be_held_reads_as_scan_again() {
        let base = Folder::new();
        std::fs::create_dir(base.0.join("Wand")).unwrap();
        assert_eq!(pin_parents(&base.0.join("Wand")).unwrap().len(), base.0.ancestors().count());
        // A folder above that is gone cannot be held.
        let gone = base.0.join("Gone").join("Wand");
        assert_eq!(pin_parents(&gone).unwrap_err(), "A folder above this item could not be locked. Scan again.");
    }

    /// No backup file was left for this job.
    fn no_backups(job: &Job) -> bool {
        let backups = history::backups_root().unwrap().join(&job.0);
        std::fs::read_dir(&backups).map_or(true, |mut entries| entries.next().is_none())
    }

    /// `Software\MYLE-test-<uuid>\Wand` holding a value and a subkey.
    fn wand_key() -> (Key, String) {
        let key = Key::new("Software");
        key.create("Wand").set_value("Path", &"x").unwrap();
        key.create(r"Wand\Settings").set_value("Theme", &"dark").unwrap();
        let at = key.at("Wand");
        (key, at)
    }

    /// Writes a value into the key from outside the removal's transaction.
    fn write_late(at: &str) -> bool {
        let outside = Scope::User.key().open_subkey_with_flags(at, KEY_ALL_ACCESS).unwrap();
        outside.set_value("Late", &"written").is_ok()
    }

    /// The removal failed as changed, left no backup, and the key holds all it
    /// held before plus what was written from outside.
    #[allow(clippy::type_complexity)]
    fn kept_with_late(removal: &Removal, job: &Job, at: &str, before: &[(String, Vec<(String, u32, Vec<u8>)>)]) {
        assert_eq!(failure(removal), "The key changed during removal. Scan again.");
        assert!(removal.restore.is_none());
        assert!(no_backups(job));
        // Exactly what it held, plus `Late` (no lock value left behind).
        let mut expected = before.to_vec();
        let root = expected.iter_mut().find(|(path, _)| path == at).unwrap();
        root.1.push(("Late".into(), winreg::enums::RegType::REG_SZ as u32, utf16z("written")));
        root.1.sort();
        assert_eq!(snapshot(View::Registry64, at), expected);
    }

    // AB1: between reading the keys and deleting them.
    #[test]
    fn a_write_from_outside_while_the_key_is_read_keeps_the_key() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        let mut wrote = false;
        let removal =
            remove_key_with(View::Registry64, &at, &job.0, this_pc(), &LIMITS, || wrote = write_late(&at), || {});
        assert!(wrote);
        kept_with_late(&removal, &job, &at, &before);
    }

    // AB1: right before the commit.
    #[test]
    fn a_write_from_outside_during_removal_keeps_the_key() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        let mut wrote = false;
        let removal =
            remove_key_with(View::Registry64, &at, &job.0, this_pc(), &LIMITS, || {}, || wrote = write_late(&at));
        assert!(wrote);
        kept_with_late(&removal, &job, &at, &before);
    }

    // AB5: the commit failed and the key is gone: its backup stays, for History.
    #[test]
    fn a_key_deleted_from_outside_during_removal_keeps_its_backup() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        let removal = remove_key_with(View::Registry64, &at, &job.0, this_pc(), &LIMITS, || {}, || {
            Scope::User.key().delete_subkey_all(&at).unwrap();
        });
        assert_eq!(
            failure(&removal),
            "Windows did not confirm removing the Registry key. Its backup was kept. Scan again."
        );
        assert!(!exists(View::Registry64, &at));
        let Some(restore @ Restore::KeyTree { file, .. }) = &removal.restore else {
            panic!("expected the backup, got {:?}", removal.restore);
        };
        assert!(file.is_file());
        restore_as_user(restore).unwrap();
        assert_eq!(snapshot(View::Registry64, &at), before);
    }

    /// Writes a value with `NtSetValueKey`, which takes names Windows' other
    /// functions cannot (one with a NUL in it).
    fn set_native_value(key: &str, name: &[u16], data: &[u8]) {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW};
        #[repr(C)]
        struct UnicodeString {
            length: u16,
            maximum: u16,
            buffer: *const u16,
        }
        type SetValue =
            unsafe extern "system" fn(*mut std::ffi::c_void, *const UnicodeString, u32, u32, *const std::ffi::c_void, u32) -> i32;
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let bytes = (name.len() * 2) as u16;
        let unicode = UnicodeString { length: bytes, maximum: bytes, buffer: name.as_ptr() };
        // SAFETY: NUL-terminated key path; `unicode` points at `name`, which outlives the call; the key is closed.
        unsafe {
            let mut handle = std::ptr::null_mut();
            assert_eq!(RegOpenKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, KEY_SET_VALUE, &mut handle), 0);
            let set = GetProcAddress(GetModuleHandleW(wide("ntdll.dll").as_ptr()), c"NtSetValueKey".as_ptr().cast()).unwrap();
            let set: SetValue = std::mem::transmute(set);
            let status = set(handle, &unicode, 0, REG_SZ, data.as_ptr().cast(), data.len() as u32);
            RegCloseKey(handle);
            assert_eq!(status, 0);
        }
    }

    // AB2
    #[test]
    fn a_key_with_a_nul_in_a_value_name_is_kept() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let name: Vec<u16> = "a\0b".encode_utf16().collect();
        set_native_value(&at, &name, &utf16z("odd"));
        let before = snapshot(View::Registry64, &at);
        assert!(before[0].1.iter().any(|(name, ..)| name == "a\0b"));
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert_eq!(failure(&removal), "This key cannot be backed up exactly.");
        assert_eq!(snapshot(View::Registry64, &at), before);
        assert!(no_backups(&job));
    }

    // AB3
    #[test]
    fn a_key_with_a_value_name_too_long_to_read_safely_is_kept() {
        let job = Job::new();
        let (key, at) = wand_key();
        let long = "n".repeat(2048);
        key.create("Wand").set_value(&long, &"x").unwrap();
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        assert!(failure(&removal).contains("too long"), "{removal:?}");
        assert_eq!(key.create("Wand").get_value::<String, _>(&long).unwrap(), "x");
        assert!(no_backups(&job));
    }

    // AB4
    #[test]
    fn a_key_over_the_limits_is_kept_whole() {
        let job = Job::new();
        let key = Key::new("Software");
        let wand = key.create("Wand");
        for name in ["A", "B", "C"] {
            wand.set_raw_value(name, &raw(winreg::enums::RegType::REG_SZ, utf16z("abc"))).unwrap();
        }
        key.create(r"Wand\One").set_raw_value("v", &raw(winreg::enums::RegType::REG_SZ, utf16z("abc"))).unwrap();
        key.create(r"Wand\Two").set_raw_value("v", &raw(winreg::enums::RegType::REG_SZ, utf16z("abc"))).unwrap();
        let at = key.at("Wand");
        let before = snapshot(View::Registry64, &at);
        // Each value holds 8 bytes; the tree holds 3 keys, 5 values, 40 bytes.
        for (what, limits) in [
            ("values in one key", Limits { keys: 100, values: 2, bytes: 1 << 20, ..LIMITS }),
            ("keys", Limits { keys: 2, values: 100, bytes: 1 << 20, ..LIMITS }),
            ("one value's data", Limits { keys: 100, values: 100, bytes: 7, ..LIMITS }),
            ("all the data", Limits { keys: 100, values: 100, bytes: 20, ..LIMITS }),
        ] {
            let removal = remove_key_with(View::Registry64, &at, &job.0, this_pc(), &limits, || {}, || {});
            assert_eq!(failure(&removal), TOO_BIG, "{what}");
            assert_eq!(snapshot(View::Registry64, &at), before, "{what}");
        }
        assert!(no_backups(&job));
        // Within the limits it goes.
        let limits = Limits { keys: 3, values: 3, bytes: 40, ..LIMITS };
        let removal = remove_key_with(View::Registry64, &at, &job.0, this_pc(), &limits, || {}, || {});
        assert_eq!(removal.outcome, Outcome::Removed);
    }

    // AB4
    #[test]
    fn restore_refuses_a_backup_file_too_large_to_be_ours() {
        let job = Job::new();
        let file = history::backups_dir(&job.0).unwrap().join("large.json");
        std::fs::File::create(&file).unwrap().set_len(MAX_BACKUP_BYTES + 1).unwrap();
        let restore = Restore::KeyTree { file, hive: Scope::User, view: View::Registry64, key: None };
        assert_eq!(restore_as_user(&restore).unwrap_err(), "The backup is too large to restore.");
    }

    // AC1: a removal never writes a backup the restore would refuse.
    #[test]
    fn a_key_whose_backup_would_be_too_large_is_kept_whole() {
        let job = Job::new();
        let (key, at) = wand_key();
        let big = raw(winreg::enums::RegType::REG_BINARY, vec![200; 100]);
        key.create("Wand").set_raw_value("Blob", &big).unwrap();
        let before = snapshot(View::Registry64, &at);
        let limits = Limits { backup_bytes: 300, ..LIMITS };
        let removal = remove_key_with(View::Registry64, &at, &job.0, this_pc(), &limits, || {}, || {});
        assert_eq!(failure(&removal), "This key is too large to back up safely, so it was kept.");
        assert_eq!(snapshot(View::Registry64, &at), before);
        assert!(no_backups(&job));
        // The production cap is the one a restore reads up to.
        assert_eq!(LIMITS.backup_bytes, MAX_BACKUP_BYTES);
    }

    /// A backups store in a test folder of its own (as the administrator
    /// helper's is the app account's folder, not MYLE's own).
    struct FolderBackups(Folder);
    impl FolderBackups {
        fn new() -> Self {
            Self(Folder::new())
        }
        fn files(&self) -> usize {
            std::fs::read_dir(&self.0.0).unwrap().count()
        }
    }
    impl Backups for FolderBackups {
        fn create(&self, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
            let file = self.0.0.join(format!("{}.{extension}", uuid::Uuid::new_v4().simple()));
            std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
            Ok(file)
        }
        fn read(&self, file: &Path, max: u64) -> Result<Vec<u8>, String> {
            if file.parent() != Some(self.0.0.as_path()) {
                return Err("not this store's".into());
            }
            let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
            if bytes.len() as u64 > max { Err("too large".into()) } else { Ok(bytes) }
        }
        fn discard(&self, file: &Path) {
            let _ = std::fs::remove_file(file);
        }
    }

    // B1: the key code is the same for every hive; its backups go where the
    // caller's store keeps them, and a restore takes them only from there.
    #[test]
    fn a_key_removed_into_another_store_comes_back_only_through_it() {
        let store = FolderBackups::new();
        let (_key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        let removal = remove_key_in(
            KeyAt { hive: Scope::User, view: View::Registry64, key: &at },
            this_pc(),
            &store,
            &LIMITS,
            Hooks::default(),
        );
        assert_eq!(removal.outcome, Outcome::Removed);
        let Some(Restore::KeyTree { file, hive: Scope::User, view: View::Registry64, key: Some(recorded) }) = &removal.restore else {
            panic!("expected a key backup, got {:?}", removal.restore);
        };
        assert_eq!(file.parent(), Some(store.0.0.as_path()));
        assert!(!exists(View::Registry64, &at));
        // MYLE's own folder does not hold it, so the user's restore refuses it.
        assert!(restore_as_user(removal.restore.as_ref().unwrap()).is_err());
        assert!(!exists(View::Registry64, &at));
        // A check that refuses the backup writes nothing.
        let refused = restore_key_in(Scope::User, file, View::Registry64, None, &store, |_| Err("refused".into()));
        assert_eq!(refused.unwrap_err(), "refused");
        assert!(!exists(View::Registry64, &at));
        // The backup of one hive never goes into another.
        assert!(restore_key_in(Scope::Machine, file, View::Registry64, None, &store, |_| Ok(())).is_err());
        let mut seen = None;
        restore_key_in(Scope::User, file, View::Registry64, Some(recorded), &store, |backup| {
            seen = Some(backup.key.clone());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen.as_deref(), Some(at.as_str()));
        assert_eq!(snapshot(View::Registry64, &at), before);
        // A service's key is backed up as it is, without being removed.
        let file = back_up_key(KeyAt { hive: Scope::User, view: View::Registry64, key: &at }, &[], &store).unwrap();
        let kept: KeyBackup = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(kept.key, at);
        assert_eq!(snapshot(View::Registry64, &at), before);
    }

    // B1 (values, R37): the value goes with its backup kept as a file, while
    // it holds the data the scan read; the values beside it may change.
    #[test]
    fn a_value_backed_up_to_a_file_goes_and_comes_back_beside_its_neighbors() {
        let store = FolderBackups::new();
        let key = busy_list();
        let at = KeyAt { hive: Scope::User, view: View::Registry64, key: &key.path };
        let Target::Value { data, .. } = scanned_value(&key.path, "Wand") else { unreachable!() };
        let open = key.create("");
        open.set_value("Other", &"changed").unwrap();
        let removal = remove_value_in(at, "Wand", &data, this_pc(), &store);
        assert_eq!(removal.outcome, Outcome::Removed);
        assert!(removal.backup.is_none());
        let Some(restore @ Restore::Value { file, hive: Scope::User, view: View::Registry64 }) = &removal.restore else {
            panic!("expected a value backup, got {:?}", removal.restore);
        };
        let kept: ValueBackup = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!((kept.key.as_str(), kept.name.as_str(), &kept.value), (key.path.as_str(), "Wand", &data));
        assert!(open.get_raw_value("Wand").is_err());
        assert!(open.enum_values().flatten().all(|(name, _)| !name.starts_with("MYLE-lock")), "no lock value is left");
        assert_eq!(open.get_value::<String, _>("Other").unwrap(), "changed");
        open.set_value("Newcomer", &1u32).unwrap();
        // Not from MYLE's own folder, so only through this store.
        assert!(restore_as_user(restore).is_err());
        restore_value_in(Scope::User, file, View::Registry64, &store, |_| Ok(())).unwrap();
        assert_eq!(StoredValue::from(open.get_raw_value("Wand").unwrap()), data);
        assert_eq!(open.get_value::<u32, _>("Newcomer").unwrap(), 1);
        // Back already: a second restore changes nothing.
        restore_value_in(Scope::User, file, View::Registry64, &store, |_| Ok(())).unwrap();
        // A newer value of that name is kept.
        open.set_value("Wand", &"newer").unwrap();
        assert_eq!(
            restore_value_in(Scope::User, file, View::Registry64, &store, |_| Ok(())).unwrap_err(),
            "A newer value is present. It was kept."
        );
        assert_eq!(open.get_value::<String, _>("Wand").unwrap(), "newer");
        // The check judges the backup before anything is written.
        open.delete_value("Wand").unwrap();
        assert!(restore_value_in(Scope::User, file, View::Registry64, &store, |_| Err("no".into())).is_err());
        assert!(open.get_raw_value("Wand").is_err());
    }

    // R37 with a file backup.
    #[test]
    fn a_value_whose_data_changed_since_the_scan_is_kept_with_no_backup_file() {
        let store = FolderBackups::new();
        let key = busy_list();
        let Target::Value { data, .. } = scanned_value(&key.path, "Wand") else { unreachable!() };
        key.create("").set_value("Wand", &"other").unwrap();
        let at = KeyAt { hive: Scope::User, view: View::Registry64, key: &key.path };
        let removal = remove_value_in(at, "Wand", &data, this_pc(), &store);
        assert!(failure(&removal).contains("changed. Scan again."), "{removal:?}");
        assert_eq!(store.files(), 0);
        assert_eq!(key.create("").get_value::<String, _>("Wand").unwrap(), "other");
        // Gone since the scan, or refused by the deny list: nothing either.
        key.create("").delete_value("Wand").unwrap();
        assert!(failure(&remove_value_in(at, "Wand", &data, this_pc(), &store)).contains("Scan again."));
        let windows = Key::new(r"Software\Microsoft");
        windows.create("").set_value("Wand", &"x").unwrap();
        let Target::Value { data, .. } = scanned_value(&windows.path, "Wand") else { unreachable!() };
        let at = KeyAt { hive: Scope::User, view: View::Registry64, key: &windows.path };
        assert!(failure(&remove_value_in(at, "Wand", &data, this_pc(), &store)).contains("Scan again."));
        assert_eq!(store.files(), 0);
    }

    // The administrator helper works on what the user may not delete: while it
    // does, no folder above the item can be renamed or swapped for a link.
    #[test]
    fn the_folders_above_an_administrator_removal_are_held_firmly() {
        let base = Folder::new();
        let parent = base.0.join("Parent");
        std::fs::create_dir_all(parent.join("Wand")).unwrap();
        let held = hold_parents(&parent.join("Wand")).unwrap();
        assert_eq!(held.len(), parent.ancestors().count());
        assert!(std::fs::rename(&parent, base.0.join("Moved")).is_err(), "a held folder cannot be renamed");
        // What is inside may still change: only the folders above are held.
        std::fs::write(parent.join("Wand").join("a.bin"), b"x").unwrap();
        drop(held);
        std::fs::rename(&parent, base.0.join("Moved")).unwrap();
        // A link above it is refused.
        let cmd = crate::apps::process::system32("cmd.exe");
        let made = Command::new(&cmd).args(["/c", "mklink", "/J"]).arg(&parent).arg(base.0.join("Moved")).output().unwrap();
        assert!(made.status.success());
        let refused = hold_parents(&parent.join("Wand"));
        let _ = Command::new(&cmd).args(["/c", "rmdir"]).arg(&parent).output();
        assert_eq!(refused.unwrap_err(), "A folder above this item could not be locked. Scan again.");
    }

    // E1: a link anywhere on the way is never followed: not by a removal, a
    // value's removal (the helper's or the user's), or a restore.
    #[test]
    fn a_link_above_the_key_is_never_followed() {
        let job = Job::new();
        let store = FolderBackups::new();
        let key = Key::new("Software");
        key.create(r"Victim\Wand").set_value("Path", &"keep").unwrap();
        let _link = Link::new(&key.at("L"), &key.at("Victim"));
        let through = key.at(r"L\Wand");
        // Windows itself would follow it: the key is reached through it.
        assert!(Scope::User.key().open_subkey(&through).is_ok());
        let removal = remove_key_with(View::Registry64, &through, &job.0, this_pc(), &LIMITS, || {}, || {});
        assert_eq!(failure(&removal), LINK_ON_THE_WAY);
        let data = text_data("keep");
        let at = KeyAt { hive: Scope::User, view: View::Registry64, key: &through };
        assert_eq!(failure(&remove_value_in(at, "Path", &data, this_pc(), &store)), LINK_ON_THE_WAY);
        let value = Target::Value { hive: Scope::User, view: View::Registry64, key: through.clone(), name: "Path".into(), data };
        assert!(failure(&remove_as_user_among(&value, &job.0, this_pc(), &[])).contains("link"));
        assert_eq!(key.create(r"Victim\Wand").get_value::<String, _>("Path").unwrap(), "keep");
        assert!(no_backups(&job));
        assert_eq!(store.files(), 0);
        // A restore through it writes nothing: a key, or a value.
        let leaf = KeyTree { name: "Planted".into(), values: Vec::new(), children: Vec::new() };
        let planted = KeyBackup { hive: Scope::User, view: View::Registry64, key: key.at(r"L\Planted"), tree: leaf };
        let file = store.create("json", &serde_json::to_vec(&planted).unwrap()).unwrap();
        assert!(restore_key_in(Scope::User, &file, View::Registry64, None, &store, |_| Ok(())).unwrap_err().contains("link"));
        assert!(!exists(View::Registry64, &key.at(r"Victim\Planted")));
        let value = ValueBackup { hive: Scope::User, view: View::Registry64, key: through.clone(), name: "New".into(), value: text_data("x") };
        let file = store.create("json", &serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(restore_value_in(Scope::User, &file, View::Registry64, &store, |_| Ok(())).unwrap_err().contains("link"));
        assert!(key.create(r"Victim\Wand").get_raw_value("New").is_err());
    }

    // G1: a restore creates each key as itself: a dangling link already at the
    // key's name is never followed (Windows would create its target).
    #[test]
    fn a_restore_never_creates_through_a_link_at_the_keys_name() {
        let key = Key::new("Software");
        let _link = Link::new(&key.at("Wand"), &key.at("Target"));
        let at = key.at("Wand");
        let leaf = KeyTree { name: "Wand".into(), values: vec![("Path".into(), text_data("x"))], children: Vec::new() };
        let tx = Transaction::new().unwrap();
        let written = write_tree(KeyAt { hive: Scope::User, view: View::Registry64, key: &at }, &tx, &leaf);
        assert_eq!(written.unwrap_err(), "A newer Registry key is present. It was kept.");
        drop(tx);
        assert!(!exists(View::Registry64, &key.at("Target")), "the link's target was never created");
    }

    // G1: the key is deleted through its own handle, so one renamed and
    // replaced by a link after it was opened (before its lock) never makes the
    // link's target go.
    #[test]
    fn a_key_swapped_for_a_link_after_it_was_opened_never_deletes_the_links_target() {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegRenameKey};
        let job = Job::new();
        let key = Key::new("Software");
        key.create("Wand").set_value("Path", &"x").unwrap();
        key.create("Victim").set_value("Keep", &"me").unwrap();
        let at = key.at("Wand");
        let link = std::cell::RefCell::new(None);
        let swap = || {
            let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
            // SAFETY: NUL-terminated names below the current user's hive.
            let renamed = unsafe { RegRenameKey(HKEY_CURRENT_USER, wide(&at).as_ptr(), wide("Wand-moved").as_ptr()) };
            assert_eq!(renamed, 0);
            *link.borrow_mut() = Some(Link::new(&at, &key.at("Victim")));
        };
        let hooks = Hooks { after_open: Some(Box::new(swap)), ..Hooks::default() };
        let target = KeyAt { hive: Scope::User, view: View::Registry64, key: &at };
        let removal = remove_key_in(target, this_pc(), &UserBackups { job_id: Some(&job.0) }, &LIMITS, hooks);
        assert!(link.borrow().is_some(), "the swap happened");
        assert_eq!(key.create("Victim").get_value::<String, _>("Keep").unwrap(), "me", "{removal:?}");
        // What went is the key that was opened, locked and backed up.
        assert!(!exists(View::Registry64, &key.at("Wand-moved")), "{removal:?}");
    }

    // E1: Windows' own links on the way are resolved first; every other level
    // is named by Windows as its parent's name plus its own.
    #[test]
    fn windows_own_links_are_resolved_and_every_level_is_itself() {
        let services = KeyAt { hive: Scope::Machine, view: View::Registry64, key: r"SYSTEM\CurrentControlSet\Services\EventLog" };
        let Ok(Some(open)) = open_key(services, None, KEY_READ) else { panic!("the event log's key") };
        let real = open.real.to_lowercase();
        assert!(real.starts_with(r"\registry\machine\system\controlset0") && real.ends_with(r"\services\eventlog"), "{real}");
        let sid = own_sid().unwrap().to_lowercase();
        let classes = KeyAt { hive: Scope::User, view: View::Registry64, key: r"Software\Classes\CLSID" };
        let Ok(Some(open)) = open_key(classes, None, KEY_READ) else { panic!("the user's classes") };
        assert_eq!(open.real.to_lowercase(), format!(r"\registry\user\{sid}_classes\clsid"));
        let wow = KeyAt { hive: Scope::Machine, view: View::Registry32, key: r"SOFTWARE\Microsoft\Windows\CurrentVersion" };
        let Ok(Some(open)) = open_key(wow, None, KEY_READ) else { panic!("the 32-bit view") };
        assert_eq!(open.real.to_lowercase(), r"\registry\machine\software\wow6432node\microsoft\windows\currentversion");
        let parent = r"\REGISTRY\MACHINE\SOFTWARE";
        assert!(expected_level(parent, "Wand", r"\REGISTRY\MACHINE\SOFTWARE\wand", View::Registry64));
        assert!(!expected_level(parent, "Wand", r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon", View::Registry64));
        assert!(!expected_level(parent, "Wand", r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Wand", View::Registry64));
        assert!(expected_level(parent, "Wand", r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Wand", View::Registry32));
        assert!(expected_level(r"\REGISTRY\MACHINE", "SOFTWARE", r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node", View::Registry32));
        assert!(!expected_level(parent, "Wand", r"\REGISTRY\MACHINE\SOFTWARE\Other\Wand", View::Registry32));
    }

    // G3: Windows' own links on the way are followed, only to their own
    // targets; every other link is refused.
    #[test]
    fn only_windows_own_links_are_followed() {
        // The probe's names (Windows 11, 32-bit view): `SOFTWARE` is
        // `SOFTWARE\WOW6432Node`; its `Classes` Windows itself opens as the shared
        // `SOFTWARE\Classes`; its `…\CurrentVersion\App Paths` is a link to the
        // 64-bit one.
        let wow = r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node";
        let shared = r"\REGISTRY\MACHINE\SOFTWARE\Classes";
        let r32 = View::Registry32;
        assert_eq!(level_decision(wow, "Classes", r32, shared, None, false), Ok(None));
        assert_eq!(level_decision(wow, "Classes", View::Registry64, shared, None, false), Ok(None), "the names decide");
        let winlogon = r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon";
        assert_eq!(level_decision(wow, "Classes", r32, winlogon, None, false), Err(LINK_ON_THE_WAY));
        assert_eq!(level_decision(wow, "Wand", r32, shared, None, false), Err(LINK_ON_THE_WAY));
        let version = r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion";
        let paths32 = r"\REGISTRY\MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths";
        let paths64 = r"\REGISTRY\MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
        let decide = |link: Option<&str>, last: bool| level_decision(version, "App Paths", r32, paths32, link, last);
        assert_eq!(decide(Some(paths64), false), Ok(Some(paths64.to_string())));
        assert_eq!(decide(Some(winlogon), false), Err(LINK_ON_THE_WAY), "to anywhere else: refused");
        assert_eq!(decide(Some(paths64), true), Err(LINKED), "the key itself is never followed");
        assert_eq!(decide(None, false), Ok(None));
        // The same link anywhere else is not Windows' own.
        let elsewhere = r"\REGISTRY\MACHINE\SOFTWARE\Wand\Classes";
        assert_eq!(
            level_decision(r"\REGISTRY\MACHINE\SOFTWARE\Wand", "Classes", r32, elsewhere, Some(shared), false),
            Err(LINK_ON_THE_WAY)
        );
        // Live: a 32-bit `SOFTWARE\Classes` key is reached (it was refused as "a link").
        let at = KeyAt { hive: Scope::Machine, view: View::Registry32, key: r"SOFTWARE\Classes\CLSID" };
        let open = match open_key(at, None, KEY_READ) {
            Ok(Some(open)) => open,
            Ok(None) => panic!("no 32-bit CLSID"),
            Err(e) => panic!("{}", e.text(|e| e.to_string())),
        };
        assert_eq!(open.real.to_lowercase(), r"\registry\machine\software\classes\wow6432node\clsid");
        // And the 32-bit `App Paths`, through Windows' link to the 64-bit one.
        let paths = KeyAt { hive: Scope::Machine, view: View::Registry32, key: r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths" };
        // The key itself is the link: never followed.
        assert!(matches!(open_key(paths, None, KEY_READ), Err(KeyError::Linked(LINKED))));
        let below = format!(r"{}\MYLE-test-{}.exe", paths.key, uuid::Uuid::new_v4().simple());
        let below = KeyAt { key: &below, ..paths };
        assert!(matches!(open_key(below, None, KEY_READ), Ok(None)), "walked through to a key that is not there");
        // And the 32-bit `SOFTWARE\Microsoft` still is.
        let microsoft = KeyAt { hive: Scope::Machine, view: View::Registry32, key: r"SOFTWARE\Microsoft\Windows\CurrentVersion" };
        assert!(matches!(open_key(microsoft, None, KEY_READ), Ok(Some(_))));
    }

    // E1: a restore takes the backup only for the key recorded when it was removed.
    #[test]
    fn a_key_backup_comes_back_only_for_the_key_recorded_with_it() {
        let store = FolderBackups::new();
        let (_key, at) = wand_key();
        let target = KeyAt { hive: Scope::User, view: View::Registry64, key: &at };
        let removal = remove_key_in(target, this_pc(), &store, &LIMITS, Hooks::default());
        let Some(Restore::KeyTree { file, key: Some(recorded), .. }) = &removal.restore else { panic!("{:?}", removal.restore) };
        assert_eq!(recorded, &at);
        let other = format!(r"{at}-other");
        let refused = restore_key_in(Scope::User, file, View::Registry64, Some(&other), &store, |_| Ok(()));
        assert!(refused.unwrap_err().contains("not the one made"));
        assert!(!exists(View::Registry64, &at));
        restore_key_in(Scope::User, file, View::Registry64, Some(recorded), &store, |_| Ok(())).unwrap();
        assert!(exists(View::Registry64, &at));
    }

    // E8
    #[test]
    fn firewall_rules_and_services_put_back_say_they_wait_for_a_restart() {
        let rule = Restore::FirewallRule { id: "r".into(), data: "d".into(), file: None };
        assert_eq!(restore_note(&rule), Some(AFTER_RESTART));
        let key = |key: &str| Restore::KeyTree { file: PathBuf::from("f"), hive: Scope::Machine, view: View::Registry64, key: Some(key.into()) };
        assert_eq!(restore_note(&key(r"SYSTEM\CurrentControlSet\Services\WandSvc")), Some(AFTER_RESTART));
        assert_eq!(restore_note(&key(r"SYSTEM\CurrentControlSet\Services\EventLog\Application\Wand")), None);
        assert_eq!(restore_note(&key(r"SOFTWARE\Wand")), None);
        // G7: History shows it as the restored change's message.
        assert_eq!(restored_message(Some(&rule)).as_deref(), Some(AFTER_RESTART));
        assert_eq!(restored_message(Some(&key(r"SOFTWARE\Wand"))), None);
        assert_eq!(restored_message(None), None);
    }

    // AD2: every writer of the backup format is held to what a restore reads.
    #[test]
    fn a_backup_larger_than_a_restore_reads_is_never_written() {
        let job = Job::new();
        let backup = backup_of(r"Software\MYLE-test\Wand", "Wand", Scope::User, View::Registry64);
        let bytes = serde_json::to_vec(&backup).unwrap();
        let backups = UserBackups { job_id: Some(&job.0) };
        let max = bytes.len() as u64;
        assert_eq!(write_backup(&backups, &bytes, &backup, max - 1).unwrap_err(), BACKUP_TOO_LARGE);
        assert!(no_backups(&job));
        let file = write_backup(&backups, &bytes, &backup, max).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    // AC3: a key that gained a subkey from outside after it was read.
    #[test]
    fn a_subkey_created_from_outside_while_the_key_is_read_keeps_the_key() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let removal = remove_key_with(View::Registry64, &at, &job.0, this_pc(), &LIMITS, || {
            Scope::User.key().create_subkey(format!(r"{at}\Settings\Late")).unwrap();
        }, || {});
        assert_eq!(failure(&removal), "The key changed during removal. Scan again.");
        assert!(exists(View::Registry64, &format!(r"{at}\Settings\Late")));
        assert!(no_backups(&job));
    }

    // AC3: a key whose values the user may not change cannot be locked.
    #[test]
    fn a_key_the_user_may_not_write_to_is_kept() {
        let job = Job::new();
        let (_key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        // Everyone may read and delete `Settings`, nobody may set its values.
        let locked = Permissions::set(&format!(r"{at}\Settings"), "D:P(D;;DC;;;WD)(A;;KA;;;WD)");
        let target = Target::Key { hive: Scope::User, view: View::Registry64, key: at.clone() };
        let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
        drop(locked);
        assert_eq!(failure(&removal), "MYLE cannot lock this key to remove it safely, so it was kept.");
        assert_eq!(snapshot(View::Registry64, &at), before);
        assert!(no_backups(&job));
    }

    // AB5
    #[test]
    fn a_key_path_with_an_empty_part_is_kept() {
        let job = Job::new();
        let (key, at) = wand_key();
        let before = snapshot(View::Registry64, &at);
        for path in [format!(r"{at}\"), format!(r"\{at}"), format!(r"{}\\Wand", key.path)] {
            let target = Target::Key { hive: Scope::User, view: View::Registry64, key: path.clone() };
            let removal = remove_as_user_among(&target, &job.0, this_pc(), &[]);
            assert_eq!(failure(&removal), "This is not a valid Registry key path. It was kept.", "{path}");
        }
        assert_eq!(snapshot(View::Registry64, &at), before);
        assert!(no_backups(&job));
    }

    // A backup with a name that cannot be written back as it is.
    #[test]
    fn restore_refuses_a_backup_with_a_name_it_cannot_write_exactly() {
        let job = Job::new();
        let key = Key::new("Software");
        let wand = key.at("Wand");
        let mut backup = backup_of(&wand, "Wand", Scope::User, View::Registry64);
        backup.tree.values[0].0 = "Pa\0th".into();
        let file = history::backups_dir(&job.0).unwrap().join("nul.json");
        write_json(&file, &backup);
        assert!(restore_as_user(&Restore::KeyTree { file, hive: Scope::User, view: View::Registry64, key: None }).is_err());
        assert!(!exists(View::Registry64, &wand));
    }
}
