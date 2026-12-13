use super::inventory::{self, Identity, Record, Scope, View};
use super::leftovers::{Group, Level, Reason, Score, registry};
use crate::disk_analyzer::{delete, protect::Guard};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetFileInformationByHandle,
};
use winreg::enums::{KEY_READ, KEY_SET_VALUE, RegType};
use winreg::transaction::Transaction;
use winreg::{RegKey, RegValue};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct FileIdentity {
    volume: u32,
    index: u64,
}

pub fn file_identity(path: &Path) -> Result<FileIdentity, String> {
    let handle = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| e.to_string())?;
    file_identity_of(&handle)
}

pub(super) fn file_identity_of(handle: &File) -> Result<FileIdentity, String> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file handle and output buffer are live for this call.
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("The target is a reparse point.".into());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err("Windows did not supply a stable file identity.".into());
    }
    Ok(FileIdentity {
        volume: info.dwVolumeSerialNumber,
        index,
    })
}

/// Opens every folder above `path` so none of them can be renamed or replaced
/// while the handles are held.
pub(super) fn hold_parent_directories(path: &Path) -> Result<Vec<File>, String> {
    let parents: Vec<_> = path.ancestors().skip(1).filter(|p| p.has_root()).collect();
    parents
        .into_iter()
        .rev()
        .map(crate::apps::custom::lock_directory)
        .collect()
}

pub fn hold_uninstaller(path: &Path, expected: &FileIdentity) -> Result<(File, Vec<File>), String> {
    inventory::plain_path(path)?;
    let parents = hold_parent_directories(path)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| e.to_string())?;
    if file_identity(path)? != *expected {
        return Err("The registered executable changed. Refresh Installed Apps.".into());
    }
    Ok((file, parents))
}

pub fn root(record: &Record) -> Option<PathBuf> {
    let Some(location) = &record.location else {
        return inventory::derived_location(record.icon.as_deref());
    };
    if record
        .icon
        .as_deref()
        .is_some_and(|icon| inventory::same_path(icon, location))
        && location
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return location.parent().map(Path::to_path_buf);
    }
    Some(location.clone())
}

pub fn installation_root(record: &Record) -> Option<(PathBuf, FileIdentity)> {
    let root = root(record)?;
    let canonical = inventory::plain_path(&root).ok()?;
    if !canonical.is_dir() || !inventory::is_program_root(&canonical) {
        return None;
    }
    if !has_registered_folder(record, &root) {
        let icon = inventory::plain_path(record.icon.as_deref()?).ok()?;
        let (exe, _, launcher) = inventory::desktop_command(record)?;
        let uninstaller = inventory::plain_path(&exe).ok()?;
        if launcher.is_some() || !icon.is_file() || !inventory::within(&uninstaller, &canonical) {
            return None;
        }
    }
    let id = file_identity(&root).ok()?;
    Some((root, id))
}

fn has_registered_folder(record: &Record, root: &Path) -> bool {
    record
        .location
        .as_deref()
        .is_some_and(|location| inventory::same_path(location, root))
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct StoredValue {
    kind: u32,
    bytes: Vec<u8>,
}

impl From<RegValue<'_>> for StoredValue {
    fn from(value: RegValue<'_>) -> Self {
        Self {
            kind: value.vtype as u32,
            bytes: value.bytes.to_vec(),
        }
    }
}

impl StoredValue {
    pub(super) fn raw_value(&self) -> Result<RegValue<'static>, String> {
        let kind = match self.kind {
            0 => RegType::REG_NONE,
            1 => RegType::REG_SZ,
            2 => RegType::REG_EXPAND_SZ,
            3 => RegType::REG_BINARY,
            4 => RegType::REG_DWORD,
            5 => RegType::REG_DWORD_BIG_ENDIAN,
            6 => RegType::REG_LINK,
            7 => RegType::REG_MULTI_SZ,
            8 => RegType::REG_RESOURCE_LIST,
            9 => RegType::REG_FULL_RESOURCE_DESCRIPTOR,
            10 => RegType::REG_RESOURCE_REQUIREMENTS_LIST,
            11 => RegType::REG_QWORD,
            _ => return Err("The backup contains an unsupported Registry value type.".into()),
        };
        Ok(RegValue {
            bytes: self.bytes.clone().into(),
            vtype: kind,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Backup {
    Value {
        hive: Scope,
        key: String,
        view: View,
        name: String,
        before: StoredValue,
        neighbors: [u8; 32],
    },
    Entry {
        hive: Scope,
        key: String,
        view: View,
        values: Vec<(String, StoredValue)>,
    },
}

fn open_user(key: &str, view: View, writable: bool) -> Result<RegKey, String> {
    Scope::User
        .key()
        .open_subkey_with_flags(
            key,
            KEY_READ | view.flag() | if writable { KEY_SET_VALUE } else { 0 },
        )
        .map_err(|e| format!("Could not access the Registry key: {e}"))
}

fn values(key: &RegKey) -> Result<Vec<(String, StoredValue)>, String> {
    let mut result: Vec<_> = super::leftovers::safe_values(key)?
        .map(|v| v.map(|(n, raw)| (n, raw.into())).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    result.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(result)
}

fn fingerprint_neighbors(key: &RegKey, name: &str) -> Result<[u8; 32], String> {
    let siblings: Vec<_> = values(key)?
        .into_iter()
        .filter(|(n, _)| !n.eq_ignore_ascii_case(name))
        .collect();
    let bytes = serde_json::to_vec(&siblings).map_err(|e| e.to_string())?;
    Ok(Sha256::digest(bytes).into())
}

fn current_value(key: &RegKey, name: &str) -> Result<Option<StoredValue>, String> {
    match key.get_raw_value(name) {
        Ok(raw) => Ok(Some(raw.into())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

pub(super) fn registry_present(scope: Scope, view: View, key: &str, name: Option<&str>) -> Result<bool, String> {
    let registry = match scope.key().open_subkey_with_flags(key, KEY_READ | view.flag()) {
        Ok(registry) => registry,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Could not access the Registry key: {error}")),
    };
    match name {
        Some(name) => Ok(current_value(&registry, name)?.is_some()),
        None => Ok(true),
    }
}

fn stale_leaf(key: &str) -> Result<&str, String> {
    let leaf = key
        .strip_prefix(inventory::UNINSTALL)
        .and_then(|key| key.strip_prefix('\\'))
        .filter(|key| !key.is_empty() && !key.contains(['\\', '\0']))
        .ok_or("This is not a standalone uninstall entry.")?;
    Ok(leaf)
}

const APP_COMPAT_KEYS: &[(&str, &str)] = &[
    (
        r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
        "Compatibility settings",
    ),
    (
        r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
        "Compatibility Assistant",
    ),
];

pub(super) const COMPATIBILITY_BLOCKED: &str =
    "The executable is present again or could not be checked. Scan again.";
pub(super) const REGISTRY_VALUE_CHANGED: &str = "The Registry value changed. Scan again.";

impl Backup {
    /// A backup of one current-user value as it is now, with a fingerprint of the
    /// values beside it; `None` when the key or the value is not there.
    pub fn of_user_value(view: View, key: &str, name: &str) -> Result<Option<Self>, String> {
        Self::read_user_value(view, key, name, true)
    }

    /// Backs up the exact value for `remove_if_unchanged`. That operation
    /// compares only the selected value, so unrelated entries need no snapshot.
    pub(super) fn of_cleanup_value(view: View, key: &str, name: &str) -> Result<Option<Self>, String> {
        Self::read_user_value(view, key, name, false)
    }

    fn read_user_value(view: View, key: &str, name: &str, include_neighbors: bool) -> Result<Option<Self>, String> {
        let target = match Scope::User
            .key()
            .open_subkey_with_flags(key, KEY_READ | view.flag())
        {
            Ok(target) => target,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("Could not access the Registry key: {e}")),
        };
        let Some(before) = current_value(&target, name)? else {
            return Ok(None);
        };
        Ok(Some(Self::Value {
            hive: Scope::User,
            key: key.to_owned(),
            view,
            name: name.to_owned(),
            before,
            neighbors: if include_neighbors { fingerprint_neighbors(&target, name)? } else { [0; 32] },
        }))
    }

    fn require_user(&self) -> Result<(), String> {
        let (Self::Value { hive, .. } | Self::Entry { hive, .. }) = self;
        if *hive != Scope::User {
            return Err("Cleanup is available for the current user's Registry only.".into());
        }
        Ok(())
    }

    pub fn still_present(&self) -> Result<bool, String> {
        self.require_user()?;
        match self {
            Self::Value {
                key, view, name, ..
            } => registry_present(Scope::User, *view, key, Some(name)),
            Self::Entry { key, view, .. } => {
                stale_leaf(key)?;
                registry_present(Scope::User, *view, key, None)
            }
        }
    }

    /// Removes it as the earlier cleanup (`find`) does: a value only while it
    /// and the values beside it are as they were read.
    pub fn remove(&self) -> Result<(), String> {
        self.remove_checked(true)
    }

    /// R37: removes a value while it still holds the data it was backed up
    /// with. The values beside it may have changed: lists such as MuiCache,
    /// UserAssist or Run change all the time.
    pub fn remove_if_unchanged(&self) -> Result<(), String> {
        self.remove_checked(false)
    }

    fn remove_checked(&self, with_neighbors: bool) -> Result<(), String> {
        self.require_user()?;
        let registry = Scope::User.key();
        let tx = Transaction::new().map_err(|e| e.to_string())?;
        match self {
            Self::Value {
                key,
                view,
                name,
                before,
                neighbors,
                ..
            } => {
                if is_compatibility_key(key)
                    && !inventory::missing_on_local_drive(Path::new(name))
                {
                    // The earlier cleanup's flow previews; the leftover removal scans.
                    return Err(if with_neighbors {
                        "The executable is present again or could not be checked. Preview again."
                    } else {
                        COMPATIBILITY_BLOCKED
                    }
                    .into());
                }
                if super::removal::is_registry_link(Scope::User, *view, key)? {
                    return Err("The Registry key became a link. The value was kept.".into());
                }
                let target = registry
                    .open_subkey_transacted_with_flags(
                        key,
                        &tx,
                        KEY_READ | KEY_SET_VALUE | view.flag(),
                    )
                    .map_err(|e| e.to_string())?;
                if current_value(&target, name)?.as_ref() != Some(before)
                    || (with_neighbors && fingerprint_neighbors(&target, name)? != *neighbors)
                {
                    // The earlier cleanup's flow previews; the leftover removal scans.
                    return Err(if with_neighbors {
                        "The Registry key changed. Preview again before removing anything."
                    } else {
                        REGISTRY_VALUE_CHANGED
                    }
                    .into());
                }
                target.delete_value(name).map_err(|e| e.to_string())?;
                if current_value(&target, name)?.is_some() {
                    return Err("Windows still reports the Registry value.".into());
                }
            }
            Self::Entry {
                key,
                view,
                values: before,
                ..
            } => {
                stale_leaf(key)?;
                let target = registry
                    .open_subkey_transacted_with_flags(key, &tx, KEY_READ | view.flag())
                    .map_err(|e| e.to_string())?;
                if target.query_info().map_err(|e| e.to_string())?.sub_keys != 0
                    || values(&target)? != *before
                {
                    return Err("The uninstall entry changed. Review it again.".into());
                }
                drop(target);
                registry
                    .delete_subkey_transacted_with_flags(key, &tx, view.flag())
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit()
            .map_err(|e| format!("Windows could not commit the Registry removal: {e}"))
    }

    /// Puts it back. R37: a value is written back while no value of that name
    /// is there; one with the same data means it is already back, and one with
    /// other data is newer and kept. The values beside it are not compared.
    pub fn restore(&self) -> Result<(), String> {
        self.require_user()?;
        let registry = Scope::User.key();
        let tx = Transaction::new().map_err(|e| e.to_string())?;
        match self {
            Self::Value {
                key,
                view,
                name,
                before,
                ..
            } => {
                let target = registry
                    .open_subkey_transacted_with_flags(
                        key,
                        &tx,
                        KEY_READ | KEY_SET_VALUE | view.flag(),
                    )
                    .map_err(|e| e.to_string())?;
                match current_value(&target, name)? {
                    Some(value) if value == *before => return Ok(()),
                    Some(_) => return Err("A newer value is present. It was kept.".into()),
                    None => {}
                }
                target
                    .set_raw_value(name, &before.raw_value()?)
                    .map_err(|e| e.to_string())?;
                if current_value(&target, name)?.as_ref() != Some(before) {
                    return Err(
                        "Windows could not verify the restored value. The backup was kept.".into(),
                    );
                }
            }
            Self::Entry {
                key,
                view,
                values: before,
                ..
            } => {
                let leaf = stale_leaf(key)?;
                let parent = registry
                    .open_subkey_transacted_with_flags(
                        inventory::UNINSTALL,
                        &tx,
                        winreg::enums::KEY_WRITE | KEY_READ | view.flag(),
                    )
                    .map_err(|e| e.to_string())?;
                let raw: Vec<_> = before
                    .iter()
                    .map(|(name, value)| value.raw_value().map(|raw| (name, raw)))
                    .collect::<Result<_, _>>()?;
                let (created, disposition) = parent
                    .create_subkey_transacted_with_flags(
                        leaf,
                        &tx,
                        KEY_READ | KEY_SET_VALUE | view.flag(),
                    )
                    .map_err(|e| e.to_string())?;
                if disposition != winreg::enums::RegDisposition::REG_CREATED_NEW_KEY {
                    if values(&created)? == *before {
                        return Ok(());
                    }
                    return Err("A newer uninstall entry exists. It was kept.".into());
                }
                for (name, value) in raw {
                    created
                        .set_raw_value(name, &value)
                        .map_err(|e| format!("Restore stopped. The backup was kept: {e}"))?;
                }
                if values(&created)? != *before {
                    return Err(
                        "Windows could not verify the restored entry. The backup was kept.".into(),
                    );
                }
            }
        }
        tx.commit()
            .map_err(|e| format!("Windows could not commit the Registry restore: {e}"))
    }
}

#[derive(Clone)]
pub enum Target {
    File {
        path: PathBuf,
        root: PathBuf,
        root_id: FileIdentity,
        identity: FileIdentity,
        shortcut_hash: Option<[u8; 32]>,
    },
    Registry(Backup),
    /// A leftover the scanner found.
    #[allow(dead_code)] // `identity` and `dir` are read by `removal`, which Task 10 calls
    Path {
        path: PathBuf,
        identity: FileIdentity,
        dir: bool,
    },
    /// A Registry key the scanner found, removed whole.
    Key { hive: Scope, view: View, key: String },
    /// One Registry value the scanner found, with its type and bytes as the
    /// scan read them: it is removed only while it still holds exactly that.
    Value {
        hive: Scope,
        view: View,
        key: String,
        name: String,
        data: StoredValue,
    },
    /// A Windows service or kernel driver the scanner found, by its service name.
    #[allow(dead_code)] // `driver` is read by the removal code, a later task
    Service { name: String, driver: bool },
    /// A scheduled task the scanner found, by its task path.
    Task { path: String },
    /// A Windows Firewall rule the scanner found, by its id.
    FirewallRule { id: String },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub eligible: bool,
    pub tool: Option<&'static str>,
    pub group: Group,
    pub level: Level,
    /// The `Reason::describe` texts behind the level.
    pub reasons: Vec<&'static str>,
    pub size_bytes: Option<u64>,
    pub needs_admin: bool,
    pub contains_personal_data: bool,
}

#[derive(Clone)]
pub struct Candidate {
    pub view: Finding,
    pub target: Option<Target>,
}

impl Candidate {
    pub fn new(label: String, detail: impl Into<String>, target: Option<Target>) -> Self {
        Self {
            view: Finding {
                id: uuid::Uuid::new_v4().simple().to_string(),
                label,
                detail: detail.into(),
                eligible: target.is_some(),
                tool: None,
                group: Group::Files,
                level: Level::Good,
                reasons: Vec::new(),
                size_bytes: None,
                needs_admin: false,
                contains_personal_data: false,
            },
            target,
        }
    }

    /// A finding the scanner rated: eligible with a target and at least Questionable.
    pub fn scored(
        label: String,
        detail: String,
        group: Group,
        score: &Score,
        target: Option<Target>,
        size_bytes: Option<u64>,
        needs_admin: bool,
    ) -> Self {
        let level = score.level();
        Self {
            view: Finding {
                id: uuid::Uuid::new_v4().simple().to_string(),
                label,
                detail,
                eligible: target.is_some() && level >= Level::Questionable,
                tool: None,
                group,
                level,
                reasons: score.reasons.iter().map(Reason::describe).collect(),
                size_bytes,
                needs_admin,
                contains_personal_data: score.reasons.contains(&Reason::PersonalFiles),
            },
            target,
        }
    }
}

#[derive(Hash, PartialEq, Eq)]
pub(super) enum FindingKey {
    File(Vec<String>),
    Registry(Scope, View, String, Option<String>),
    Service(String),
    Task(String),
    FirewallRule(String),
}

pub(super) fn finding_key(candidate: &Candidate) -> Option<FindingKey> {
    match &candidate.target {
            Some(Target::File { path, .. }) => {
                Some(FindingKey::File(crate::disk_analyzer::protect::parts(path)))
            }
            Some(Target::Path { path, .. }) => {
                Some(FindingKey::File(crate::disk_analyzer::protect::parts(path)))
            }
            Some(Target::Registry(Backup::Value {
                hive,
                view,
                key,
                name,
                ..
            })) => Some(FindingKey::Registry(
                *hive,
                *view,
                key.to_lowercase(),
                Some(name.to_lowercase()),
            )),
            Some(Target::Registry(Backup::Entry {
                hive, view, key, ..
            })) => Some(FindingKey::Registry(*hive, *view, key.to_lowercase(), None)),
            Some(Target::Key { hive, view, key }) => {
                Some(FindingKey::Registry(*hive, *view, key.to_lowercase(), None))
            }
            Some(Target::Value {
                hive,
                view,
                key,
                name,
                ..
            }) => Some(FindingKey::Registry(
                *hive,
                *view,
                key.to_lowercase(),
                Some(name.to_lowercase()),
            )),
            Some(Target::Service { name, .. }) => Some(FindingKey::Service(name.to_lowercase())),
            Some(Target::Task { path }) => Some(FindingKey::Task(path.to_lowercase())),
            Some(Target::FirewallRule { id }) => Some(FindingKey::FirewallRule(id.to_lowercase())),
            None if candidate.view.tool.is_none() => {
                inventory::local_path(Path::new(&candidate.view.label))
                    .map(|path| FindingKey::File(crate::disk_analyzer::protect::parts(&path)))
            }
            None => None,
    }
}

pub(super) fn activity_key(candidate: &Candidate) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    if let Some(key) = finding_key(candidate) {
        key.hash(&mut hash);
    } else {
        (&candidate.view.label, &candidate.view.detail).hash(&mut hash);
    }
    format!("{:016x}", hash.finish())
}

pub fn prepare_preview(mut candidates: Vec<Candidate>) -> Vec<Candidate> {
    // Keep actionable findings together, and describe each actual target once.
    candidates.sort_by_key(|candidate| candidate.target.is_none());
    let mut seen = std::collections::HashSet::new();
    candidates.retain(|candidate| finding_key(candidate).is_none_or(|key| seen.insert(key)));
    candidates
}

/// Roots that stand for a whole place: a drive, `Program Files`,
/// `Program Files (x86)`, `ProgramData`, Windows, a profile's own folders.
/// An app that registers one of these as its install folder (`InstallLocation
/// = C:\Program Files (x86)\`, as Minecraft Launcher does) names no folder of
/// its own, so its entry cannot stop another app's folder from being removed —
/// the same rule that keeps a bad entry from claiming a whole drive elsewhere
/// in MYLE.
pub(super) fn claims_a_whole_place(claimed: &Path) -> bool {
    // A drive root holds everything on that drive.
    if claimed.parent().is_none() {
        return true;
    }
    shared_roots().iter().any(|root| inventory::same_path(root, claimed))
}

/// The shared roots of this PC, gathered once (`Places` already knows them).
fn shared_roots() -> &'static [PathBuf] {
    static ROOTS: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    ROOTS.get_or_init(|| super::leftovers::guard::Places::of_this_pc().protected_roots)
}

pub fn owned_by_other(root: &Path, all: &[Record]) -> bool {
    let claims: Vec<Claim> = all
        .iter()
        .filter_map(|record| {
            let folder = record.display.steam_recovered_folder.clone().or_else(|| self::root(record))?;
            // A shared root claims no app's folder: `C:\Program Files (x86)\`
            // does not mean Minecraft Launcher owns everything under it.
            (!claims_a_whole_place(&folder)).then(|| Claim::of(record, folder))
        })
        .collect();
    Claim::any_touches(&claims, root)
}

/// An installed app's folder, as written and as Windows resolves it.
#[derive(Clone, Debug)]
pub(super) struct Claim {
    folder: PathBuf,
    resolved: Option<PathBuf>,
    /// Steam's own folder, which is also its first library: a game in it is not Steam's.
    steam: bool,
}

impl Claim {
    pub(super) fn of(record: &Record, folder: PathBuf) -> Self {
        Self {
            resolved: std::fs::canonicalize(&folder).ok(),
            steam: super::launchers::steam_client_folder(record).is_some_and(|client| inventory::same_path(&client, &folder)),
            folder,
        }
    }

    pub(super) fn resolved(&self) -> Option<&Path> {
        self.resolved.as_deref()
    }

    /// Whether `path` is in the folder of one of these apps.
    pub(super) fn any_holds(claims: &[Claim], path: &Path) -> bool {
        Self::any(claims, path, Self::holds)
    }

    /// Whether `path` is in the folder of one of these apps, or holds it.
    pub(super) fn any_touches(claims: &[Claim], path: &Path) -> bool {
        Self::any(claims, path, |claim, folder, path| claim.holds(folder, path) || inventory::within(folder, path))
    }

    fn holds(&self, folder: &Path, path: &Path) -> bool {
        inventory::within(path, folder) && !(self.steam && in_a_steam_game(folder, path))
    }

    /// As written first; what Windows resolves the path to is asked once for all.
    fn any(claims: &[Claim], path: &Path, related: impl Fn(&Claim, &Path, &Path) -> bool) -> bool {
        claims.iter().any(|claim| related(claim, &claim.folder, path))
            || std::fs::canonicalize(path).is_ok_and(|path| {
                claims.iter().any(|claim| claim.resolved().is_some_and(|folder| related(claim, folder, &path)))
            })
    }
}

/// Whether `path` is one game's folder in Steam's library, or in it: its files,
/// its shader cache, or its saved compatibility data.
fn in_a_steam_game(steam: &Path, path: &Path) -> bool {
    let mut below = path.components().skip(steam.components().count());
    let mut next = || below.next().map(|part| part.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    next() == "steamapps" && ["common", "shadercache", "compatdata"].contains(&next().as_str()) && !next().is_empty()
}

pub fn stale(record: &Record) -> Option<Candidate> {
    let Identity::Desktop {
        scope: Scope::User,
        view,
        key,
    } = &record.identity
    else {
        return None;
    };
    if record.protected || record.msi.is_some() {
        return None;
    }
    let (command, _) = inventory::parse_command(record.command.as_deref()?)?;
    let missing = inventory::missing_on_local_drive;
    if !missing(&command)
        || !missing(record.location.as_deref()?)
        || record.icon.as_deref().is_some_and(|icon| !missing(icon))
    {
        return None;
    }
    stale_leaf(key).ok()?;
    let target = open_user(key, *view, false).ok()?;
    if target.query_info().ok()?.sub_keys != 0 {
        return None;
    }
    let before = values(&target).ok()?;
    Some(Candidate::new(
        record.name.clone(),
        "Remove only the broken entry from Windows Installed Apps.",
        Some(Target::Registry(Backup::Entry {
            hive: Scope::User,
            key: key.clone(),
            view: *view,
            values: before,
        })),
    ))
}

pub(super) fn find_observed(
    record: &Record,
    root_id: Option<&FileIdentity>,
    uninstaller: Option<&(PathBuf, FileIdentity)>,
    current: &[Record],
    observe: &dyn Fn(&Candidate),
) -> Vec<Candidate> {
    let mut results = Vec::new();
    if let Some(root) =
        root(record).filter(|root| has_registered_folder(record, root) || root_id.is_some())
    {
        if owned_by_other(&root, current) {
            return vec![Candidate::new(
                root.display().to_string(),
                "Another installation still uses this folder. Its contents were kept.",
                None,
            )];
        }
        if let Some(expected) = root_id {
            scan_directory(&root, expected, false, uninstaller, &mut results);
        }
        if let Some(exe) = registered_executable(record, &root) {
            app_path_value(exe, &mut results);
            startup_values(exe, &mut results);
            if inventory::missing_on_local_drive(exe) {
                compatibility_values(exe, &mut results);
                super::shortcuts::find(exe, &mut results);
            }
        }
    }
    super::shortcuts::find_steam(record, &mut results);
    super::rules::candidates(record, current, &mut results, observe);
    results.iter().for_each(observe);
    results
}

pub fn scan_directory(
    root: &Path,
    expected: &FileIdentity,
    cache: bool,
    uninstaller: Option<&(PathBuf, FileIdentity)>,
    results: &mut Vec<Candidate>,
) {
    scan_directory_observed(root, expected, cache, uninstaller, results, |_| {});
}

pub(super) fn scan_directory_observed(
    root: &Path,
    expected: &FileIdentity,
    cache: bool,
    uninstaller: Option<&(PathBuf, FileIdentity)>,
    results: &mut Vec<Candidate>,
    mut observe: impl FnMut(&mut Candidate),
) {
    if inventory::plain_path(root).is_err() || file_identity(root).as_ref().ok() != Some(expected) {
        return;
    }
    let mut directories = vec![root.to_path_buf()];
    let mut inspected = 0;
    let initial_count = results.len();
    while let Some(dir) = directories.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            inspected += 1;
            if inspected > 2400 || results.len() - initial_count >= 500 {
                results.push(Candidate::new(
                    root.display().to_string(),
                    "The scan reached its preview limit. Other items were kept.",
                    None,
                ));
                return;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || [
                    "user data",
                    "user",
                    "profiles",
                    "profile",
                    "documents",
                    "backups",
                    "downloads",
                    "userdata",
                    "saves",
                    "projects",
                ]
                .contains(&name.as_str())
            {
                results.push(Candidate::new(
                    path.display().to_string(),
                    "Link or folder that can contain personal data. Kept.",
                    None,
                ));
                continue;
            }
            if meta.is_dir() && inventory::plain_path(&path).is_ok() {
                directories.push(path);
            } else {
                let cache = cache
                    || ["GPUCache", "Code Cache", "ShaderCache"]
                        .iter()
                        .any(|name| {
                            inventory::within(&path, &root.join(name))
                                && !inventory::same_path(&path, &root.join(name))
                        });
                let target = if meta.is_file() {
                    file_identity(&path)
                        .ok()
                        .filter(|identity| {
                            cache
                                || uninstaller.is_some_and(|(exe, before)| {
                                    inventory::same_path(&path, exe) && identity == before
                                })
                        })
                        .map(|identity| Target::File {
                            path: path.clone(),
                            root: root.to_path_buf(),
                            root_id: expected.clone(),
                            identity,
                            shortcut_hash: None,
                        })
                } else {
                    None
                };
                let detail = if target.is_none() {
                    "Ownership or purpose could not be verified. Kept."
                } else if cache {
                    "Cache matched by a rule for this application."
                } else {
                    "Windows registered this exact executable as the app's uninstaller."
                };
                let mut candidate = Candidate::new(path.display().to_string(), detail, target);
                candidate.view.size_bytes = meta.is_file().then_some(meta.len());
                observe(&mut candidate);
                results.push(candidate);
            }
        }
    }
}

pub(super) fn registered_executable<'a>(record: &'a Record, root: &Path) -> Option<&'a Path> {
    let icon = record.icon.as_deref()?;
    (inventory::is_program_root(root)
        && inventory::within(icon, root)
        && !inventory::same_path(icon, root)
        && icon
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")))
    .then_some(icon)
}

// `find`'s per-user values. Reading the lists moved to `leftovers::registry`,
// which covers both hives for the scanner; these adapters only wrap what it
// finds for the current user in the transactional backup `find` uses, until
// Task 8 removes `find`.

/// A per-user value, with what is needed to remove and restore it exactly.
fn legacy_value(view: View, key: &str, name: &str, label: String, detail: String) -> Option<Candidate> {
    let backup = Backup::of_user_value(view, key, name).ok()??;
    Some(Candidate::new(label, detail, Some(Target::Registry(backup))))
}

fn app_path_value(icon: &Path, results: &mut Vec<Candidate>) {
    let owns = |path: &Path| inventory::same_path(path, icon);
    let list = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
    for view in [View::Registry64, View::Registry32] {
        let found = registry::app_path_hits(Scope::User, view, list, &owns)
            .into_iter()
            .find_map(|hit| {
                legacy_value(
                    hit.view,
                    &hit.key,
                    "",
                    format!("App Paths: {}", hit.shown),
                    "The per-user Registry value points to the app's registered executable.".into(),
                )
            });
        if let Some(found) = found {
            results.push(found);
            // App Paths below HKCU\Software is shared on supported Windows.
            break;
        }
    }
}

fn startup_values(icon: &Path, results: &mut Vec<Candidate>) {
    // These branches are shared under HKCU. Never apply a startup deletion
    // to machine-wide settings or to a command that invokes a shared host.
    let owns = |path: &Path| inventory::same_path(path, icon);
    for branch in ["Run", "RunOnce"] {
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\{branch}");
        for hit in registry::startup_hits(Scope::User, View::Registry64, &key, &owns) {
            let Some(name) = hit.name else { continue };
            results.extend(legacy_value(
                hit.view,
                &key,
                &name,
                format!("Startup · {name}"),
                format!("HKCU\\{key} points to the app's registered executable."),
            ));
        }
    }
}

fn compatibility_values(exe: &Path, results: &mut Vec<Candidate>) {
    results.extend(
        APP_COMPAT_KEYS
            .iter()
            .filter_map(|&(path, label)| compatibility_value(exe, path, label)),
    );
}

fn compatibility_value(exe: &Path, path: &str, label: &str) -> Option<Candidate> {
    let owns = |named: &Path| inventory::same_path(named, exe);
    let hit = registry::path_name_hits(Scope::User, View::Registry64, path, &owns)
        .into_iter()
        .next()?;
    let mut candidate = legacy_value(
        hit.view,
        path,
        hit.name.as_deref()?,
        format!("{label} · {}", exe.file_name()?.to_string_lossy()),
        format!(
            "The current user's Registry value names the removed executable {}.",
            exe.display()
        ),
    )?;
    candidate.view.group = Group::Registry;
    candidate.view.level = Level::VeryGood;
    Some(candidate)
}

pub(super) fn is_compatibility_key(key: &str) -> bool {
    APP_COMPAT_KEYS.iter().any(|(path, _)| key.eq_ignore_ascii_case(path))
        || key.eq_ignore_ascii_case(r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Persisted")
}

pub fn recycle_target(target: &Target, current: &[Record], subject: &Record) -> Result<(), String> {
    let Target::File {
        path,
        root,
        root_id,
        identity,
        shortcut_hash,
    } = target
    else {
        return Err("The selected item is not a file.".into());
    };
    let canonical_root = inventory::plain_path(root)?;
    let canonical_path = inventory::plain_path(path)?;
    let permitted = match shortcut_hash {
        Some(hash) => super::shortcuts::permits_recycle(subject, current, root, path, hash),
        None => {
            !owned_by_other(root, current) && super::rules::permits_file(subject, current, path)
        }
    };
    if !permitted
        || !inventory::within(&canonical_path, &canonical_root)
        || file_identity(root)? != *root_id
        || file_identity(path)? != *identity
    {
        return Err("The file or its ownership changed. Preview again.".into());
    }
    let guard = Guard::for_this_pc(root);
    delete::recheck(path, false, root, &guard)?;
    let path_copy = path.clone();
    let identity_copy = identity.clone();
    let shortcut_hash = *shortcut_hash;
    let steam_shortcut = shortcut_hash.is_some()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("url"));
    let steam_subject = steam_shortcut.then(|| subject.clone());
    let shortcut_exe = if shortcut_hash.is_some() && !steam_shortcut {
        self::root(subject)
            .and_then(|root| registered_executable(subject, &root))
            .map(Path::to_path_buf)
    } else {
        None
    };
    // Keep the ancestors pinned through the Shell operation so their names
    // cannot be reassigned. The callback rechecks the leaf immediately before moving it.
    let _parents = hold_parent_directories(path)?;
    let _com = delete::Com::init();
    delete::recycle_checked(
        path,
        std::sync::Arc::new(move || {
            inventory::plain_path(&path_copy).is_ok()
                && file_identity(&path_copy).as_ref().ok() == Some(&identity_copy)
                && shortcut_hash
                    .is_none_or(|before| super::shortcuts::hash(&path_copy) == Some(before))
                && shortcut_exe
                    .as_deref()
                    .is_none_or(inventory::missing_on_local_drive)
                && steam_subject
                    .as_ref()
                    .is_none_or(|record| super::launchers::steam_absent(record) == Ok(true))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_place_registered_as_an_install_folder_blocks_nothing() {
        let record = |location: &Path| Record {
            identity: Identity::Desktop {
                scope: Scope::User,
                view: View::Registry64,
                key: "Fixture".into(),
            },
            name: "Fixture".into(),
            publisher: "Maker".into(),
            version: "1.0".into(),
            location: Some(location.to_path_buf()),
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };

        // The rules are the same for every shared root this PC has; the one
        // that caused the bug on a real machine is `Program Files (x86)`.
        let shared = shared_roots()
            .iter()
            .find(|root| root.file_name().is_some_and(|name| name.eq_ignore_ascii_case("Program Files (x86)")))
            .cloned();
        let Some(shared) = shared else {
            return; // a machine without that folder
        };

        // A Steam game installed in Steam's own library under it. Minecraft
        // Launcher really does store `C:\Program Files (x86)\` as its
        // InstallLocation, and that entry used to keep every game under it.
        let game = shared.join("Steam").join("steamapps").join("common").join("Asobi");
        assert!(
            !owned_by_other(&game, &[record(&shared)]),
            "a whole-place claim owns no folder"
        );
        if let Some(drive) = shared.ancestors().last().map(Path::to_path_buf) {
            assert!(!owned_by_other(&game, &[record(&drive)]), "a drive root owns no folder");
        }
        // A folder that really holds the game still blocks it.
        let holder = shared.join("Steam").join("steamapps").join("common");
        assert!(
            owned_by_other(&game, &[record(&holder)]),
            "a real containing folder still counts"
        );
    }

    /// "Asobi" and "Find The Needle Demo" could not be removed: Steam's entry names
    /// `Steam\uninstall.exe`, so its folder seemed to own every game in it.
    #[test]
    fn steam_does_not_own_the_games_in_its_library() {
        let steam = Path::new(r"C:\Program Files (x86)\Steam");
        let touches = |steam_client, path: &Path| Claim::any_touches(&[Claim { folder: steam.to_path_buf(), resolved: None, steam: steam_client }], path);
        for game in [r"steamapps\common\Asobi", r"SteamApps\Common\Asobi\bin\a.dll", r"steamapps\shadercache\4505440"] {
            assert!(!touches(true, &steam.join(game)), "{game}");
            // Any other app's folder owns whatever is in it.
            assert!(touches(false, &steam.join(game)), "{game}");
        }
        for own in ["steam.exe", r"userdata\1", "steamapps", r"steamapps\common", r"steamapps\appmanifest_1.acf"] {
            assert!(touches(true, &steam.join(own)), "{own}");
        }
        assert!(touches(true, Path::new(r"C:\Program Files (x86)")), "a folder that holds Steam");
        assert!(!touches(true, Path::new(r"C:\Program Files (x86)\Steam Deck Tools")));
    }

    #[test]
    fn preview_keeps_one_exact_target_and_retains_a_neighbor() {
        let path = PathBuf::from(r"C:\Program Files\Game\Cache\a.bin");
        let identity = FileIdentity {
            volume: 42,
            index: 17,
        };
        let target = Target::File {
            path: path.clone(),
            root: path.parent().unwrap().to_owned(),
            root_id: FileIdentity {
                volume: 42,
                index: 10,
            },
            identity,
            shortcut_hash: None,
        };
        let candidates = prepare_preview(vec![
            Candidate::new(
                r"c:\program files\Game\Cache\a.bin".into(),
                "Observed file",
                None,
            ),
            Candidate::new(
                r"C:\Program Files\Game\Cache\aa.bin".into(),
                "Other file",
                None,
            ),
            Candidate::new(
                path.display().to_string(),
                "Verified cache file",
                Some(target),
            ),
        ]);
        assert_eq!(candidates.len(), 2);
        assert!(candidates[0].view.eligible);
        assert!(candidates[1].view.label.ends_with("aa.bin"));
    }

    #[test]
    fn a_compatibility_value_has_an_exact_path_and_preserves_its_neighbor() {
        let path = format!(r"Software\MYLE-compat-{}", uuid::Uuid::new_v4());
        let hive = Scope::User.key();
        let view = View::Registry64;
        let (key, _) = hive
            .create_subkey_with_flags(&path, winreg::enums::KEY_WRITE | KEY_READ | view.flag())
            .unwrap();
        let exe = r"C:\Program Files\App\App.exe";
        let neighbor = r"C:\Program Files\AppTools\App.exe";
        key.set_value(exe, &"~ WIN8RTM").unwrap();
        key.set_value(neighbor, &"~ WIN7RTM").unwrap();
        assert!(
            compatibility_value(Path::new(r"C:\Program Files\App\Other.exe"), &path, "Test")
                .is_none()
        );
        let candidate = compatibility_value(Path::new(exe), &path, "Test").unwrap();
        let Some(Target::Registry(backup)) = candidate.target else {
            panic!("expected one registry value");
        };
        backup.remove().unwrap();
        assert!(current_value(&key, exe).unwrap().is_none());
        assert_eq!(key.get_value::<String, _>(neighbor).unwrap(), "~ WIN7RTM");
        backup.restore().unwrap();
        assert_eq!(key.get_value::<String, _>(exe).unwrap(), "~ WIN8RTM");
        drop(key);
        hive.delete_subkey_with_flags(&path, view.flag()).unwrap();
    }
    #[test]
    fn registry_restore_keeps_a_newer_value_and_its_neighbor() {
        let path = format!(r"Software\Classes\CLSID\{{{}}}", uuid::Uuid::new_v4());
        let root = Scope::User.key();
        let (key, _) = root
            .create_subkey_with_flags(
                &path,
                winreg::enums::KEY_WRITE | KEY_READ | View::Registry64.flag(),
            )
            .unwrap();
        let (other, _) = root
            .create_subkey_with_flags(
                &path,
                winreg::enums::KEY_WRITE | KEY_READ | View::Registry32.flag(),
            )
            .unwrap();
        key.set_value("candidate", &"old").unwrap();
        key.set_value("neighbor", &"keep").unwrap();
        other.set_value("candidate", &"other view").unwrap();
        let backup = Backup::Value {
            hive: Scope::User,
            key: path.clone(),
            view: View::Registry64,
            name: "candidate".into(),
            before: current_value(&key, "candidate").unwrap().unwrap(),
            neighbors: fingerprint_neighbors(&key, "candidate").unwrap(),
        };
        backup.remove().unwrap();
        assert!(current_value(&key, "candidate").unwrap().is_none());
        key.set_value("candidate", &"new").unwrap();
        assert!(backup.restore().is_err());
        assert_eq!(key.get_value::<String, _>("candidate").unwrap(), "new");
        key.delete_value("candidate").unwrap();
        backup.restore().unwrap();
        assert_eq!(key.get_value::<String, _>("candidate").unwrap(), "old");
        assert_eq!(key.get_value::<String, _>("neighbor").unwrap(), "keep");
        assert_eq!(
            other.get_value::<String, _>("candidate").unwrap(),
            "other view"
        );
        drop(other);
        drop(key);
        root.delete_subkey_with_flags(&path, View::Registry64.flag())
            .unwrap();
        root.delete_subkey_with_flags(&path, View::Registry32.flag())
            .unwrap();
    }

    // R37: the leftover removal ignores the values beside it; the earlier
    // cleanup (`find`, still in use) keeps comparing them.
    #[test]
    fn a_value_goes_when_a_neighbor_changed_after_it_was_read() {
        let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let hive = Scope::User.key();
        let (key, _) = hive
            .create_subkey_with_flags(&path, winreg::enums::KEY_WRITE | KEY_READ)
            .unwrap();
        key.set_value("Wand", &"wand.exe").unwrap();
        key.set_value("Other", &"keep").unwrap();
        let backup = Backup::of_user_value(View::Registry64, &path, "Wand")
            .unwrap()
            .unwrap();
        key.set_value("Other", &"changed").unwrap();
        let legacy = backup.remove();
        let leftover = backup.remove_if_unchanged();
        let gone = current_value(&key, "Wand").unwrap().is_none();
        drop(key);
        hive.delete_subkey_all(&path).unwrap();
        assert!(legacy.is_err());
        leftover.unwrap();
        assert!(gone);
    }

    // AB3: the values beside it are read safely too.
    #[test]
    fn a_neighbor_name_too_long_to_read_safely_refuses_the_backup() {
        let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let hive = Scope::User.key();
        let (key, _) = hive
            .create_subkey_with_flags(&path, winreg::enums::KEY_WRITE | KEY_READ)
            .unwrap();
        key.set_value("Wand", &"wand.exe").unwrap();
        let neighbor = "n".repeat(2048);
        key.set_value(&neighbor, &"x").unwrap();
        let backup = Backup::of_user_value(View::Registry64, &path, "Wand");
        let targeted = Backup::of_cleanup_value(View::Registry64, &path, "Wand")
            .unwrap()
            .unwrap();
        let removed = targeted.remove_if_unchanged();
        let preserved = key.get_value::<String, _>(&neighbor).unwrap();
        drop(key);
        hive.delete_subkey_all(&path).unwrap();
        assert!(backup.unwrap_err().contains("too long"));
        removed.unwrap();
        assert_eq!(preserved, "x");
    }

    // AB5: a compatibility value whose program is back says "Scan again" in the
    // leftover removal and "Preview again" in the earlier cleanup. Refused
    // before the Registry is opened, so nothing is written.
    #[test]
    fn a_compatibility_value_whose_program_is_back_says_which_step_to_repeat() {
        let exe = std::env::current_exe().unwrap();
        let backup = Backup::Value {
            hive: Scope::User,
            key: APP_COMPAT_KEYS[0].0.into(),
            view: View::Registry64,
            name: exe.to_string_lossy().into_owned(),
            before: StoredValue {
                kind: 1,
                bytes: Vec::new(),
            },
            neighbors: [0; 32],
        };
        assert!(backup.remove_if_unchanged().unwrap_err().ends_with("Scan again."));
        assert!(backup.remove().unwrap_err().ends_with("Preview again."));
    }

    // AA2: the leftover removal's own wording.
    #[test]
    fn a_leftover_value_that_changed_after_it_was_read_says_scan_again() {
        let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let hive = Scope::User.key();
        let (key, _) = hive
            .create_subkey_with_flags(&path, winreg::enums::KEY_WRITE | KEY_READ)
            .unwrap();
        key.set_value("Wand", &"wand.exe").unwrap();
        let backup = Backup::of_user_value(View::Registry64, &path, "Wand")
            .unwrap()
            .unwrap();
        key.set_value("Wand", &"other.exe").unwrap();
        let refused = backup.remove_if_unchanged();
        let kept = key.get_value::<String, _>("Wand").unwrap();
        drop(key);
        hive.delete_subkey_all(&path).unwrap();
        assert_eq!(refused.unwrap_err(), "The Registry value changed. Scan again.");
        assert_eq!(kept, "other.exe");
    }

    #[test]
    fn replacement_gets_a_different_identity_even_at_the_same_path() {
        let dir = std::env::temp_dir().join(format!("myle-file-id-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("target.dll");
        let other = dir.join("different.dll");
        std::fs::write(&path, b"original").unwrap();
        std::fs::write(&other, b"new").unwrap();
        let before = file_identity(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_ne!(file_identity(&path).unwrap(), before);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn generic_scan_requires_positive_program_file_evidence() {
        let dir =
            std::env::temp_dir().join(format!("myle-uninstall-proof-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let uninstaller = dir.join("uninstall.exe");
        let unknown_dll = dir.join("owned-by-someone-else.dll");
        let personal = dir.join("notes.txt");
        let cache = dir.join("GPUCache");
        let saves = dir.join("Saves");
        std::fs::create_dir(&cache).unwrap();
        std::fs::create_dir(&saves).unwrap();
        let gpu_cache = cache.join("old.bin");
        let game_save = saves.join("profile.dat");
        for path in [
            &uninstaller,
            &unknown_dll,
            &personal,
            &gpu_cache,
            &game_save,
        ] {
            std::fs::write(path, b"fixture").unwrap();
        }
        let known = (uninstaller.clone(), file_identity(&uninstaller).unwrap());
        let mut findings = Vec::new();
        scan_directory(
            &dir,
            &file_identity(&dir).unwrap(),
            false,
            Some(&known),
            &mut findings,
        );
        let mut eligible: Vec<_> = findings
            .iter()
            .filter(|item| item.target.is_some())
            .map(|item| item.view.label.as_str())
            .collect();
        eligible.sort_unstable();
        assert_eq!(
            eligible,
            [gpu_cache.to_str().unwrap(), uninstaller.to_str().unwrap()]
        );
        for path in [uninstaller, unknown_dll, personal, gpu_cache, game_save] {
            std::fs::remove_file(path).unwrap();
        }
        for directory in [cache, saves, dir] {
            std::fs::remove_dir(directory).unwrap();
        }
    }
}
