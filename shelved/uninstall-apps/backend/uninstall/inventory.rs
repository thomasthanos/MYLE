use crate::apps::{process, winget};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr::null;
use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo, GetDriveTypeW,
    GetFileInformationByHandleEx,
};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    MSIINSTALLCONTEXT_ALL, MSIINSTALLCONTEXT_MACHINE, MsiEnumProductsExW,
};
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
use winreg::RegKey;
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};

pub const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Clone, Copy, Debug, Deserialize, Hash, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    User,
    Machine,
}
impl Scope {
    pub fn key(self) -> RegKey {
        RegKey::predef(match self {
            Self::User => HKEY_CURRENT_USER,
            Self::Machine => HKEY_LOCAL_MACHINE,
        })
    }
    fn winget(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Machine => "machine",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Hash, PartialEq, Eq, Serialize)]
pub enum View {
    Registry32,
    Registry64,
}
impl View {
    pub fn flag(self) -> u32 {
        match self {
            Self::Registry32 => KEY_WOW64_32KEY,
            Self::Registry64 => KEY_WOW64_64KEY,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Identity {
    Desktop {
        scope: Scope,
        view: View,
        key: String,
    },
    Store {
        package: String,
    },
    Steam {
        app_id: u32,
        library: PathBuf,
    },
    ObsFolder { root: PathBuf },
    /// A program Windows does not list (`unlisted`).
    Folder { scope: Scope, root: PathBuf },
}

impl Identity {
    pub fn id(&self) -> String {
        match self {
            Self::Desktop { scope, view, key } => {
                format!("desktop:{scope:?}:{view:?}:{}", key.to_lowercase())
            }
            Self::Store { package } => format!("store:{}", package.to_lowercase()),
            Self::Steam { app_id, .. } => format!("steam:{app_id}"),
            Self::ObsFolder { root } => format!("obs-folder:{}", root.to_string_lossy().to_lowercase()),
            Self::Folder { root, .. } => format!("folder:{}", root.to_string_lossy().to_lowercase()),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub identity: Identity,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub location: Option<PathBuf>,
    pub icon: Option<PathBuf>,
    pub command: Option<String>,
    pub msi: Option<String>,
    pub winget: Option<String>,
    pub protected: bool,
    #[serde(skip)]
    pub display: DisplayDetails,
}

#[derive(Clone, Debug, Default)]
pub struct DisplayDetails {
    pub name: Option<String>,
    pub scope: Option<Scope>,
    pub publisher: Option<String>,
    pub about_url: Option<String>,
    pub help_url: Option<String>,
    pub size_bytes: Option<u64>,
    pub size_source: Option<super::sizes::Source>,
    pub package_folder: Option<PathBuf>,
    pub store_package_redirect: bool,
    pub measured_folder: Option<(PathBuf, super::sizes::Source)>,
    pub steam_recovered_folder: Option<PathBuf>,
    pub(super) obs_companion: Option<super::obs::Companion>,
    pub browsable_folder: Option<PathBuf>,
    pub quiet_uninstaller: bool,
    pub installed_on: Option<String>,
    pub date_source: Option<super::presentation::DateSource>,
    pub key_written_on: Option<String>,
    pub component: bool,
    pub icon: Option<super::icons::Source>,
    /// A Store package with external content: the programs it names, which a
    /// desktop installation provides (`mark_identity_packages`).
    pub external_executables: Vec<String>,
    /// The desktop app a package only gives its identity to.
    pub identity_of: Option<String>,
}

/// A Store package with external content (VS Code's, OneDrive Photos') gives
/// a desktop app its package identity: the app is the desktop entry, which
/// uninstalls both. Such a package becomes part of that entry instead of a
/// second app of the same name, when one of its programs is the entry's own
/// program and the entry's publisher signed it.
pub(super) fn mark_identity_packages(records: &mut [Record]) {
    use crate::cleaner::health::sys::norm;
    let file_name = |path: &str| Path::new(path.trim().trim_matches('"')).file_name().map(|name| name.to_string_lossy().to_lowercase());
    let owners: Vec<(String, String, String)> = records
        .iter()
        .filter(|record| matches!(record.identity, Identity::Desktop { .. }) && !record.display.component)
        .flat_map(|record| {
            let programs = record
                .icon
                .iter()
                .filter_map(|icon| file_name(&icon.to_string_lossy()))
                .chain(record.command.as_deref().and_then(parse_registered_command).and_then(|(exe, _)| file_name(&exe.to_string_lossy())));
            let publisher = norm(&record.publisher);
            let name = record.display_name().to_owned();
            programs.map(move |program| (program, publisher.clone(), name.clone())).collect::<Vec<_>>()
        })
        .collect();
    for record in records.iter_mut() {
        if !matches!(record.identity, Identity::Store { .. }) || record.display.external_executables.is_empty() {
            continue;
        }
        let signer = norm(&record.publisher);
        let owner = owners.iter().find(|(program, publisher, _)| {
            publisher.len() >= 4
                && signer.contains(publisher.as_str())
                && record.display.external_executables.iter().any(|exe| file_name(exe).as_deref() == Some(program.as_str()))
        });
        if let Some((_, _, name)) = owner {
            record.display.component = true;
            record.display.identity_of = Some(name.clone());
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub about_url: Option<String>,
    pub help_url: Option<String>,
    pub scope: Scope,
    pub kind: &'static str,
    pub steam_status: Option<super::launchers::SteamStatus>,
    pub steam_local_removal: bool,
    pub local_folder_removal: bool,
    pub location: Option<PathBuf>,
    pub files_location: Option<PathBuf>,
    pub registration: String,
    pub start_menu_only: bool,
    pub protected: bool,
    pub can_uninstall: bool,
    pub quiet_uninstaller: bool,
    pub can_review_stale: bool,
    /// Force uninstall applies: no uninstaller MYLE can run, or its file is
    /// missing (`mod.rs` `forceable`). Always false outside Windows' list.
    pub can_force: bool,
    pub component: bool,
    pub size_bytes: Option<u64>,
    pub size_source: Option<super::sizes::Source>,
    pub size_pending: bool,
    pub installed_on: Option<String>,
    pub date_source: Option<super::presentation::DateSource>,
    pub has_icon: bool,
}

impl Record {
    pub fn display_name(&self) -> &str {
        self.display.name.as_deref().unwrap_or(&self.name)
    }

    pub fn same_registration(&self, other: &Self) -> bool {
        self.identity == other.identity
            && self.name == other.name
            && self.publisher == other.publisher
            && self.version == other.version
            && self.location == other.location
            && self.icon == other.icon
            && self.command == other.command
            && self.msi == other.msi
            && self.winget == other.winget
            && self.protected == other.protected
    }

    pub fn summary(&self) -> InstalledApp {
        let (scope, kind) = match self.identity {
            Identity::Store { .. } => (Scope::User, "store"),
            Identity::Steam { .. } | Identity::ObsFolder { .. } => (Scope::User, "win32"),
            Identity::Desktop { scope, .. } if self.msi.is_some() => (scope, "msi"),
            Identity::Desktop { scope, .. } | Identity::Folder { scope, .. } => (scope, "win32"),
        };
        InstalledApp {
            id: self.identity.id(),
            name: self.display_name().to_owned(),
            publisher: self
                .display
                .publisher
                .as_ref()
                .unwrap_or(&self.publisher)
                .clone(),
            version: self.version.clone(),
            about_url: self.display.about_url.clone(),
            help_url: self.display.help_url.clone(),
            location: self.location.clone(),
            files_location: self
                .display
                .measured_folder
                .as_ref()
                .map(|(path, _)| path.clone())
                .or_else(|| self.display.package_folder.clone())
                .or_else(|| self.display.browsable_folder.clone()),
            registration: match &self.identity {
                Identity::Desktop { view, key, .. } => {
                    let view = match view {
                        View::Registry32 => "32-bit",
                        View::Registry64 => "64-bit",
                    };
                    format!(
                        "{view} Registry · {}",
                        key.rsplit('\\').next().unwrap_or(key)
                    )
                }
                Identity::Store { package } => package.clone(),
                Identity::Steam { app_id, .. } => format!("Steam · App ID {app_id}"),
                Identity::ObsFolder { .. } => "OBS installation folder".into(),
                Identity::Folder { .. } => "Not in Windows' installed apps".into(),
            },
            start_menu_only: false,
            protected: self.protected,
            can_review_stale: false,
            can_force: false,
            quiet_uninstaller: kind == "win32" && self.display.quiet_uninstaller,
            component: self.display.component,
            size_bytes: self.display.size_bytes,
            size_source: self.display.size_bytes.map(|_| {
                self.display
                    .size_source
                    .unwrap_or(super::sizes::Source::Registry)
            }),
            size_pending: false,
            installed_on: self.display.installed_on.clone(),
            date_source: self.display.installed_on.as_ref().map(|_| {
                self.display.date_source.unwrap_or(match self.identity {
                    Identity::Store { .. } => super::presentation::DateSource::Store,
                    _ => super::presentation::DateSource::Registry,
                })
            }),
            has_icon: self.display.icon.is_some(),
            can_uninstall: !self.protected
                && (kind == "store"
                    || self.msi.is_some()
                    || self.winget.is_some()
                    || self.command.is_some()),
            kind,
            steam_status: None,
            steam_local_removal: false,
            local_folder_removal: false,
            scope: self.display.scope.unwrap_or(scope),
        }
    }
}

// HKCU\Software is shared between WOW64 views. The machine key is redirected.
const UNINSTALL_VIEWS: [(Scope, View); 3] = [
    (Scope::User, View::Registry64),
    (Scope::Machine, View::Registry64),
    (Scope::Machine, View::Registry32),
];

#[derive(Default)]
pub(super) struct DesktopScan {
    pub records: Vec<Record>,
    pub error: Option<String>,
    /// Entries each view could not read: (scope, view, how many, first error).
    failures: Vec<(Scope, View, usize, String)>,
}

impl DesktopScan {
    /// Notes an entry (or a whole view) that could not be read. The rest of
    /// the view is still read; `error` names every view that was incomplete.
    fn unreadable(&mut self, scope: Scope, view: View, error: impl std::fmt::Display) {
        match self.failures.iter_mut().find(|(s, v, _, _)| *s == scope && *v == view) {
            Some(failure) => failure.2 += 1,
            None => self.failures.push((scope, view, 1, error.to_string())),
        }
        let sources: Vec<String> = self
            .failures
            .iter()
            .map(|(scope, view, count, first)| {
                let scope = match scope {
                    Scope::User => "this user's apps",
                    Scope::Machine => "apps for all users",
                };
                let view = match view {
                    View::Registry32 => "32-bit",
                    View::Registry64 => "64-bit",
                };
                format!("{scope}, {view} Registry: {count} {} ({first})", if *count == 1 { "entry" } else { "entries" })
            })
            .collect();
        self.error = Some(format!("Some Windows apps could not be read, so the list may be incomplete. {}.", sources.join("; ")));
    }
}

/// Reads every entry of one view's Uninstall key (`root`, at `path`). An
/// entry whose name or contents cannot be read is noted and skipped: the
/// enumeration moves on to the next index, so it never hides the entries
/// after it. A name that is not valid Unicode (an installer's stray byte) is
/// still read and listed; its key name is shown with a replacement mark, and
/// actions that reopen it by that name stop and ask for a refresh.
fn scan_view(root: &RegKey, scope: Scope, view: View, path: &str, scan: &mut DesktopScan) {
    let flags = KEY_READ | view.flag();
    for name in root.enum_keys_os_string() {
        let name = match name {
            Ok(name) => name,
            Err(error) => {
                let only_this_one = super::leftovers::not_text(&error);
                scan.unreadable(scope, view, error);
                // Windows' error for the list itself comes again for every index.
                if only_this_one { continue } else { break }
            }
        };
        let identity = Identity::Desktop {
            scope,
            view,
            key: format!("{path}\\{}", name.to_string_lossy()),
        };
        match root.open_subkey_with_flags(&name, flags) {
            Ok(key) => match read_key(&key, &identity) {
                Ok(Some(record)) => scan.records.push(record),
                Ok(None) => {}
                Err(error) => scan.unreadable(scope, view, error),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => scan.unreadable(scope, view, error),
        }
    }
}

pub(super) fn scan_desktop() -> DesktopScan {
    let mut scan = DesktopScan::default();
    for (scope, view) in UNINSTALL_VIEWS {
        let flags = KEY_READ | view.flag();
        let root = match scope
            .key()
            .open_subkey_with_flags(UNINSTALL, flags)
        {
            Ok(root) => root,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                scan.unreadable(scope, view, error);
                continue;
            }
        };
        scan_view(&root, scope, view, UNINSTALL, &mut scan);
    }
    super::launchers::add_steam_inventory(&mut scan.records);
    if scan.error.is_none() {
        super::obs::complete_inventory(&mut scan.records);
    }
    scan
}

/// Cleanup needs the full list to check whether another app owns a finding.
pub fn desktop() -> Result<Vec<Record>, String> {
    let DesktopScan { records, error, .. } = scan_desktop();
    error.map_or(Ok(records), Err)
}

pub fn steam_registered(app_id: u32) -> Result<bool, String> {
    let key = format!("{UNINSTALL}\\Steam App {app_id}");
    for (scope, view) in UNINSTALL_VIEWS {
        if desktop_registered(&Identity::Desktop {
            scope,
            view,
            key: key.clone(),
        })? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn open_desktop(identity: &Identity) -> Result<Option<RegKey>, String> {
    let Identity::Desktop { scope, view, key } = identity else {
        return Err("This is not a desktop installation.".into());
    };
    match scope
        .key()
        .open_subkey_with_flags(key, KEY_READ | view.flag())
    {
        Ok(key) => Ok(Some(key)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not verify the installation: {e}")),
    }
}

pub fn desktop_registered(identity: &Identity) -> Result<bool, String> {
    Ok(open_desktop(identity)?.is_some())
}

pub fn read_desktop(identity: &Identity) -> Result<Option<Record>, String> {
    let Some(registry) = open_desktop(identity)? else {
        return Ok(None);
    };
    read_key(&registry, identity)
}

pub(super) fn read_key(registry: &RegKey, identity: &Identity) -> Result<Option<Record>, String> {
    let Identity::Desktop { scope, key, .. } = identity else {
        return Err("This is not a desktop installation.".into());
    };
    let value = |name: &str| crate::cleaner::health::sys::string(registry, name);
    let leaf = key.rsplit('\\').next().unwrap_or_default();
    let msi = (registry.get_value::<u32, _>("WindowsInstaller").ok() == Some(1))
        .then(|| product_code(leaf))
        .flatten();
    let registered_name = value("DisplayName");
    let product = registered_name.is_none()
        .then(|| super::msi_metadata::Product::find_for(msi.as_deref()?, *scope))
        .flatten();
    let product_value = |property| {
        product.as_ref()?.property(property)?.into_string().ok().and_then(non_empty_value)
    };
    let Some(name) = registered_name.or_else(|| product_value("InstalledProductName")) else {
        return Ok(None);
    };
    let location =
        value("InstallLocation").and_then(|s| local_path(Path::new(s.trim().trim_matches('"'))));
    let registered_icon = value("DisplayIcon");
    // Preserve the existing target evidence used by launch and cleanup.
    let icon = registered_icon.as_ref().and_then(|s| {
        let path = s
            .rsplit_once(',')
            .filter(|(_, suffix)| suffix.trim().parse::<i32>().is_ok())
            .map_or(s.as_str(), |(path, _)| path);
        local_path(Path::new(path.trim().trim_matches('"')))
    });
    let component = registry.get_value::<u32, _>("SystemComponent").ok() == Some(1)
        || value("ParentKeyName").is_some();
    let regular = value("UninstallString");
    let quiet = regular
        .is_none()
        .then(|| value("QuietUninstallString"))
        .flatten();
    let display = DisplayDetails {
        component,
        quiet_uninstaller: quiet.is_some(),
        icon: registered_icon.as_deref().and_then(presentation_icon),
        about_url: value("URLInfoAbout").and_then(non_empty_value),
        help_url: value("HelpLink").and_then(non_empty_value),
        size_bytes: estimated_bytes(
            registry
                .get_value::<u32, _>("EstimatedSize")
                .ok()
                .map(u64::from)
                .or_else(|| registry.get_value::<u64, _>("EstimatedSize").ok()),
        ),
        installed_on: value("InstallDate").as_deref().and_then(installation_day),
        key_written_on: registry
            .query_info()
            .ok()
            .and_then(|info| super::presentation::local_file_time_day(*info.last_write_time)),
        ..DisplayDetails::default()
    };
    Ok(Some(Record {
        identity: identity.clone(),
        name,
        publisher: value("Publisher").or_else(|| product_value("Publisher")).unwrap_or_default(),
        version: value("DisplayVersion").or_else(|| product_value("VersionString")).unwrap_or_default(),
        location,
        icon,
        command: regular.or(quiet),
        msi,
        winget: value("WinGetPackageIdentifier").filter(|s| winget::validate_id(s).is_ok()),
        protected: leaf.eq_ignore_ascii_case("MakeYourLifeEasier")
            || component
            || registry.get_value::<u32, _>("NoRemove").ok() == Some(1),
        display,
    }))
}

fn non_empty_value(value: String) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn estimated_bytes(kib: Option<u64>) -> Option<u64> {
    kib.filter(|&value| value != 0)
        .and_then(|value| value.checked_mul(1024))
}

pub fn installation_day(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let digits = if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        raw.to_owned()
    } else {
        let separator = ['-', '/', '.']
            .into_iter()
            .find(|&separator| raw.contains(separator))?;
        let mut fields = raw.split(separator);
        let (first, second, third) = (fields.next()?, fields.next()?, fields.next()?);
        if fields.next().is_some()
            || ![first, second, third]
                .iter()
                .all(|field| !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        if first.len() == 4 && second.len() <= 2 && third.len() <= 2 {
            format!("{first}{:0>2}{:0>2}", second, third)
        } else if third.len() == 4 && first.len() <= 2 && second.len() <= 2 {
            let first: u8 = first.parse().ok()?;
            let second: u8 = second.parse().ok()?;
            let (month, day) = match (first <= 12, second <= 12) {
                (true, false) => (first, second),
                (false, true) => (second, first),
                (true, true) if first == second => (first, second),
                _ => return None,
            };
            format!("{third}{month:02}{day:02}")
        } else {
            return None;
        }
    };
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: u32 = digits[0..4].parse().ok()?;
    let month: usize = digits[4..6].parse().ok()?;
    let day: u32 = digits[6..].parse().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = [
        0,
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (year >= 1601 && day > 0 && day <= *days.get(month)?)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}

pub(super) fn presentation_icon(raw: &str) -> Option<super::icons::Source> {
    let raw = crate::cleaner::health::sys::expand(raw);
    let (path, index) = raw
        .rsplit_once(',')
        .and_then(|(path, index)| Some((path, index.trim().parse().ok()?)))
        .unwrap_or((raw.as_str(), 0));
    let path = local_path(Path::new(path.trim().trim_matches('"')))?;
    let ext = path.extension()?.to_str()?;
    ["exe", "dll", "ico", "icl"]
        .iter()
        .any(|kind| ext.eq_ignore_ascii_case(kind))
        .then_some(super::icons::Source::File { path, index })
}
pub(super) fn product_code(key: &str) -> Option<String> {
    if !key.starts_with('{') || !key.ends_with('}') || key.len() != 38 {
        return None;
    }
    let uuid = uuid::Uuid::parse_str(key).ok()?;
    Some(format!("{{{}}}", uuid.hyphenated()).to_uppercase())
}

pub fn msi_contexts(product: &str) -> Result<Vec<Scope>, String> {
    let product: Vec<u16> = product.encode_utf16().chain(Some(0)).collect();
    let mut contexts = Vec::new();
    for index in 0.. {
        let mut context = 0;
        // A null SID asks for the current user and machine. Optional buffers
        // are omitted because the product code and the caller's SID are known.
        let status = unsafe {
            MsiEnumProductsExW(
                product.as_ptr(),
                null(),
                MSIINSTALLCONTEXT_ALL as u32,
                index,
                std::ptr::null_mut(),
                &mut context,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => return Ok(contexts),
            ERROR_SUCCESS => contexts.push(if context == MSIINSTALLCONTEXT_MACHINE {
                Scope::Machine
            } else {
                Scope::User
            }),
            status => return Err(format!("Windows Installer inventory returned {status}.")),
        }
    }
    unreachable!()
}

pub fn local_path(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || !parts.all(|p| matches!(p, Component::Normal(part) if !part.to_string_lossy().contains([':', '\0'])))
        || path.parent().is_none()
    {
        return None;
    }
    Some(path.to_path_buf())
}

/// Checks every component as written, before canonicalization can erase a link.
pub fn plain_path(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(unlinked_local_path(path)?).map_err(|e| e.to_string())
}

pub(super) fn unlinked_local_path(path: &Path) -> Result<PathBuf, String> {
    let path = fixed_path(path)?;
    for part in path.ancestors().filter(|p| p.has_root()) {
        let meta = std::fs::symlink_metadata(part).map_err(|e| e.to_string())?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("The path contains a junction, link, or other reparse point.".into());
        }
    }
    Ok(path)
}

fn fixed_path(path: &Path) -> Result<PathBuf, String> {
    let path = local_path(path).ok_or("This is not an absolute path on a local drive.")?;
    let root = path
        .ancestors()
        .filter(|p| p.has_root())
        .last()
        .ok_or("The path has no drive root.")?;
    let root_wide: Vec<_> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    // DRIVE_FIXED. A drive letter may refer to a network mapping or a removable device.
    if unsafe { GetDriveTypeW(root_wide.as_ptr()) } != 3 {
        return Err("The path is not on a fixed local drive.".into());
    }
    Ok(path)
}

pub fn missing_on_local_drive(path: &Path) -> bool {
    let Ok(path) = fixed_path(path) else {
        return false;
    };
    if !std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return false;
    }
    // Check from the drive down so a missing leaf behind a junction
    // can't be mistaken for a removed installation.
    let parents: Vec<_> = path.ancestors().skip(1).filter(|p| p.has_root()).collect();
    for parent in parents.into_iter().rev() {
        match std::fs::symlink_metadata(parent) {
            Ok(meta)
                if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return parent.parent().is_some(),
            _ => return false,
        }
    }
    true
}

pub fn within(path: &Path, root: &Path) -> bool {
    fn drive(component: Component<'_>) -> Option<u8> {
        let Component::Prefix(prefix) = component else { return None };
        match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
            _ => None,
        }
    }
    let mut child = path.components();
    root.components().all(|r| {
        child.next().is_some_and(|c| {
            match (drive(c), drive(r)) {
                (Some(left), Some(right)) => left == right,
                _ => c.as_os_str().to_string_lossy().eq_ignore_ascii_case(&r.as_os_str().to_string_lossy()),
            }
        })
    })
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    within(a, b) && within(b, a)
}

pub fn parse_command(command: &str) -> Option<(PathBuf, Vec<OsString>)> {
    let cmd = command.trim();
    if cmd.is_empty() || cmd.contains(['\0', '\r', '\n']) {
        return None;
    }
    let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
    let mut count = 0;
    // Shell32 allocates this vector as a single block. Copy its strings
    // before returning it to LocalFree.
    let argv = unsafe { CommandLineToArgvW(wide.as_ptr(), &mut count) };
    if argv.is_null() {
        return None;
    }
    let mut args = Vec::new();
    unsafe {
        for &p in std::slice::from_raw_parts(argv, count as usize) {
            let length = (0..).take_while(|i| *p.add(*i) != 0).count();
            args.push(OsString::from_wide(std::slice::from_raw_parts(p, length)));
        }
        LocalFree(argv.cast());
    }
    let mut args = args.into_iter();
    let exe = local_path(Path::new(&args.next()?))?;
    if !exe
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    Some((exe, args.collect()))
}

pub fn parse_registered_command(raw: &str) -> Option<(PathBuf, Vec<OsString>)> {
    let command = raw.trim();
    if command.contains(['\0', '\r', '\n']) {
        return None;
    }
    let tail = command.strip_prefix('"').unwrap_or(command);
    let quoted = if command.starts_with('"') { "\"" } else { "" };
    let expanded = tail
        .strip_prefix('%')
        .and_then(|tail| tail.split_once('%'))
        .filter(|(name, _)| {
            [
                "ProgramFiles",
                "ProgramFiles(x86)",
                "ProgramW6432",
                "ProgramData",
                "LocalAppData",
                "AppData",
                "SystemRoot",
                "WinDir",
            ]
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
        })
        .and_then(|(name, rest)| {
            let prefix = if name.eq_ignore_ascii_case("SystemRoot") || name.eq_ignore_ascii_case("WinDir") {
                process::system32("").parent()?.to_string_lossy().into_owned()
            } else {
                crate::cleaner::health::sys::expand(&format!("%{name}%"))
            };
            Some(format!("{quoted}{prefix}{rest}"))
        });
    let command = expanded.as_deref().unwrap_or(command);
    if let Some(parsed) = parse_command(command) {
        return Some(parsed);
    }
    if command.starts_with('"') {
        return None;
    }
    // Some installers omit quotes around a full path. Only recover it when
    // Windows can verify one exact executable. Never search PATH or a prefix.
    let mut candidates = command
        .as_bytes()
        .windows(4)
        .enumerate()
        .filter_map(|(i, bytes)| {
            if !bytes.eq_ignore_ascii_case(b".exe") {
                return None;
            }
            let end = i + 4;
            let (path, rest) = command.split_at(end);
            if path.contains('"') || (!rest.is_empty() && !rest.starts_with([' ', '\t'])) {
                return None;
            }
            let absolute = local_path(Path::new(path))?;
            if !plain_path(&absolute).is_ok_and(|candidate| candidate.is_file()) {
                return None;
            }
            parse_command(&format!("\"{path}\"{rest}"))
        });
    let candidate = candidates.next()?;
    candidates.next().is_none().then_some(candidate)
}

pub fn desktop_command(
    record: &Record,
) -> Option<(PathBuf, Vec<OsString>, Option<super::launchers::Launcher>)> {
    use super::launchers::{self, Launcher};
    if launchers::steam_id(record).is_some() {
        let (exe, args) = launchers::steam_command(record)?;
        return Some((exe, args, Some(Launcher::Steam)));
    }
    let (exe, args) = parse_registered_command(record.command.as_deref()?)?;
    let resolved = plain_path(&exe).ok()?;
    let shell = process::system32("cmd.exe");
    let os = plain_path(shell.parent()?.parent()?).ok()?;
    let name = resolved.file_name()?.to_str()?;
    if within(&resolved, &os)
        || !resolved.is_file()
        || std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::canonicalize(p).ok())
            .is_some_and(|p| within(&resolved, &p))
        || [
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "rundll32.exe",
            "regsvr32.exe",
            "wscript.exe",
            "cscript.exe",
            "mshta.exe",
            "msiexec.exe",
            "explorer.exe",
        ]
        .iter()
        .any(|denied| name.eq_ignore_ascii_case(denied))
    {
        return None;
    }
    if name.eq_ignore_ascii_case("RiotClientServices.exe") {
        return launchers::riot_command(record, &resolved, &args).then_some((
            exe,
            args,
            Some(Launcher::Riot),
        ));
    }
    if launchers::adobe_command(record, &resolved, &args)
        || launchers::visual_studio_command(record, &resolved, &args)
        || launchers::overwolf_command(record, &resolved, &args)
        || launchers::installshield_command(record, &resolved, &args)
        || launchers::msys2_command(record, &resolved, &args)
    {
        return Some((exe, args, None));
    }
    if cached_bundle_command(record, &resolved, &args) {
        return Some((exe, args, None));
    }
    let registered = registered_folder(record);
    let root = registered.clone().or_else(|| {
        record
            .location
            .is_none()
            .then(|| {
                derived_location(record.icon.as_deref())
                    .or_else(|| registered_icon_folder(record, &resolved))
            })
            .flatten()
    });
    let belongs = root
        .as_deref()
        .and_then(|root| plain_path(root).ok())
        .is_some_and(|root| {
            within(&resolved, &root)
                && !same_path(&resolved, &root)
                && is_launch_root(&root, registered.is_some())
        });
    let name = name.to_ascii_lowercase();
    let standalone = record.location.is_none()
        && root.is_none()
        && (name.starts_with("unins") || name.starts_with("uninst"))
        && resolved.parent().is_some_and(is_program_root);
    (belongs || standalone).then_some((exe, args, None))
}

fn registered_icon_folder(record: &Record, executable: &Path) -> Option<PathBuf> {
    let Identity::Desktop { key, .. } = &record.identity else {
        return None;
    };
    let leaf = key.rsplit('\\').next()?;
    let icon = record.icon.as_deref()?;
    let folder = icon.parent()?;
    let resolved = plain_path(icon).ok()?;
    // A standalone icon may corroborate a vendor uninstaller in that same named folder.
    (icon.extension()?.eq_ignore_ascii_case("ico")
        && is_program_root(folder)
        && folder.file_name()?.eq_ignore_ascii_case(leaf)
        && resolved.is_file()
        && same_path(resolved.parent()?, executable.parent()?)
        && executable
            .file_name()?
            .to_str()?
            .to_ascii_lowercase()
            .ends_with("uninstaller.exe"))
    .then(|| folder.to_owned())
}

pub fn registered_folder(record: &Record) -> Option<PathBuf> {
    let location = record.location.as_deref()?;
    let resolved = plain_path(location).ok()?;
    if resolved.is_dir() {
        return Some(location.to_path_buf());
    }
    let icon = plain_path(record.icon.as_deref()?).ok()?;
    if resolved.is_file() && same_path(&resolved, &icon) {
        return location.parent().map(Path::to_path_buf);
    }
    None
}

pub(super) fn cached_bundle_command(record: &Record, exe: &Path, args: &[OsString]) -> bool {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramData;
    let Identity::Desktop {
        scope: Scope::Machine,
        key,
        ..
    } = &record.identity
    else {
        return false;
    };
    let Some(id) = key.rsplit('\\').next().and_then(product_code) else {
        return false;
    };
    if !matches!(args, [one] if one.eq_ignore_ascii_case("/uninstall"))
        && !matches!(args, [one, two] if one.eq_ignore_ascii_case("/uninstall") && two.eq_ignore_ascii_case("/norestart"))
    {
        return false;
    }
    let Some(cache) = crate::storage::known_folder(&FOLDERID_ProgramData)
        .and_then(|dir| plain_path(&dir.join("Package Cache").join(id)).ok())
    else {
        return false;
    };
    if !exe.parent().is_some_and(|parent| same_path(parent, &cache)) {
        return false;
    }
    open_desktop(&record.identity)
        .ok()
        .flatten()
        .and_then(|key| crate::cleaner::health::sys::string(&key, "BundleCachePath"))
        .and_then(|path| plain_path(Path::new(path.trim_matches('"'))).ok())
        .is_some_and(|path| same_path(&path, exe))
}

pub fn derived_location(icon: Option<&Path>) -> Option<PathBuf> {
    let icon = icon?;
    if !icon
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return None;
    }
    let parent = icon.parent()?;
    is_program_root(parent).then(|| parent.to_path_buf())
}

pub fn is_program_root(root: &Path) -> bool {
    // A drive, Program Files, or a user-profile root is never an app's private folder.
    let path = root.to_string_lossy().to_ascii_lowercase();
    let root = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let parts: Vec<_> = root.split('\\').filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 {
        return false;
    }
    match parts.get(1).copied() {
        Some("users") => {
            parts.len() >= 6
                && parts.get(3) == Some(&"appdata")
                && parts
                    .get(4)
                    .is_some_and(|p| matches!(*p, "local" | "locallow" | "roaming"))
                && !parts[5..].iter().any(|p| {
                    matches!(
                        *p,
                        "packages" | "temp" | "microsoft" | "thomasthanos" | "makeyourlifeeasier"
                    )
                })
        }
        Some("program files" | "program files (x86)") => !parts[2..].iter().any(|p| {
            matches!(
                *p,
                "common files"
                    | "windowsapps"
                    | "windows defender"
                    | "microsoft"
                    | "makeyourlifeeasier"
            )
        }),
        _ => false,
    }
}

pub(super) fn is_launch_root(root: &Path, explicitly_registered: bool) -> bool {
    if is_program_root(root) {
        return true;
    }
    let parts: Vec<_> = root.components().collect();
    explicitly_registered
        && parts.len() >= 4
        && parts[2].as_os_str().to_str().is_some_and(|first| {
            ![
                "users",
                "windows",
                "program files",
                "program files (x86)",
                "programdata",
                "$recycle.bin",
                "system volume information",
                "recovery",
                "boot",
                "efi",
            ]
            .iter()
            .any(|dir| first.eq_ignore_ascii_case(dir))
        })
}

pub async fn winget_command(record: &Record) -> Option<(PathBuf, Vec<OsString>)> {
    let Identity::Desktop { scope, .. } = &record.identity else {
        return None;
    };
    let package = record.winget.as_ref()?;
    let executable = winget_alias()?;
    if let Some(product) = winget_portable_product(record) {
        return Some((
            executable,
            vec![
                "uninstall".into(),
                "--product-code".into(),
                product.into(),
                "--scope".into(),
                "user".into(),
            ],
        ));
    }
    if record.version.is_empty() {
        return None;
    }
    let mut cmd = process::hidden(&executable);
    cmd.args([
        "list",
        "--id",
        package,
        "--exact",
        "--scope",
        scope.winget(),
        "--source",
        "winget",
        "--disable-interactivity",
    ])
    .kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(35), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let table = winget::parse_table(std::str::from_utf8(&output.stdout).ok()?)?;
    let id = table
        .headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("Id"))?;
    let version = table
        .headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case("Version"))?;
    if table.rows.len() != 1
        || !table.rows[0].get(id)?.eq_ignore_ascii_case(package)
        || table.rows[0].get(version)? != &record.version
    {
        return None;
    }
    let args = [
        "uninstall",
        "--id",
        package,
        "--exact",
        "--version",
        &record.version,
        "--scope",
        scope.winget(),
        "--source",
        "winget",
        "--interactive",
    ];
    Some((executable, args.into_iter().map(OsString::from).collect()))
}

pub(super) fn winget_portable_product(record: &Record) -> Option<String> {
    use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
    const SOURCE: &str = "Microsoft.Winget.Source_8wekyb3d8bbwe";
    let Identity::Desktop {
        scope: Scope::User,
        key,
        ..
    } = &record.identity
    else {
        return None;
    };
    let package = record.winget.as_deref()?;
    winget::validate_id(package).ok()?;
    let product = format!("{package}_{SOURCE}");
    if !key.rsplit('\\').next()?.eq_ignore_ascii_case(&product)
        || !portable_command_matches(record.command.as_deref()?, &product)
    {
        return None;
    }
    let registration = open_desktop(&record.identity).ok()??;
    let installer = registration
        .get_value::<String, _>("WinGetInstallerType")
        .ok()?;
    let source = registration
        .get_value::<String, _>("WinGetSourceIdentifier")
        .ok()?;
    if !installer.eq_ignore_ascii_case("portable") || !source.eq_ignore_ascii_case(SOURCE) {
        return None;
    }
    let directory = crate::storage::known_folder(&FOLDERID_LocalAppData)?
        .join(r"Microsoft\WinGet\Packages")
        .join(&product);
    let destination = plain_path(record.location.as_deref()?).ok()?;
    (destination.is_dir() && same_path(&destination, &plain_path(&directory).ok()?))
        .then_some(product)
}

pub(super) fn winget_portable_folder(record: &Record) -> Option<PathBuf> {
    winget_portable_product(record)?;
    record.location.clone()
}

fn portable_command_matches(command: &str, expected_product: &str) -> bool {
    let mut words = command.split_ascii_whitespace();
    matches!((words.next(), words.next(), words.next(), words.next(), words.next()),
        (Some("winget"), Some("uninstall"), Some("--product-code"), Some(product), None)
            if product.eq_ignore_ascii_case(expected_product))
}

pub fn winget_alias() -> Option<PathBuf> {
    let alias_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)?
        .join(r"Microsoft\WindowsApps\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
    plain_path(&alias_dir).ok()?;
    let executable = alias_dir.join("winget.exe");
    let alias = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&executable)
        .ok()?;
    let mut attributes = FILE_ATTRIBUTE_TAG_INFO::default();
    // IO_REPARSE_TAG_APPEXECLINK. Ordinary symlinks are not package aliases.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            alias.as_raw_handle(),
            FileAttributeTagInfo,
            (&mut attributes as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of_val(&attributes) as u32,
        )
    };
    (ok != 0 && attributes.ReparseTag == 0x8000001b).then_some(executable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_disk_paths_match_their_registered_paths() {
        let root = Path::new(r"C:\Program Files\Example");
        assert!(same_path(Path::new(r"\\?\C:\PROGRAM FILES\Example"), root));
        assert!(within(Path::new(r"\\?\C:\Program Files\Example\app.exe"), root));
        assert!(!within(Path::new(r"\\?\C:\Program Files\Example Next\app.exe"), root));
        assert!(!within(Path::new(r"D:\Program Files\Example\app.exe"), root));
    }

    #[test]
    fn registered_windir_points_to_windows_system_directory() {
        let (exe, args) = parse_registered_command(r#"%windir%\system32\sdbinst.exe -u "C:\Windows\AppPatch\example.sdb""#).unwrap();
        assert!(same_path(&exe, &process::system32("sdbinst.exe")));
        assert_eq!(args, ["-u", r"C:\Windows\AppPatch\example.sdb"]);
    }

    #[test]
    fn a_portable_winget_command_must_name_only_the_exact_product() {
        let product = "Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe";
        let command = format!("winget uninstall --product-code {product}");
        assert!(portable_command_matches(&command, product));
        assert!(!portable_command_matches(
            &format!("{command} --purge"),
            product
        ));
        assert!(!portable_command_matches(
            &format!("{command}Other"),
            product
        ));
        assert!(!portable_command_matches(
            &format!("cmd /c {command}"),
            product
        ));
    }

    #[tokio::test]
    #[ignore = "verifies the registered FFmpeg command on this PC without starting WinGet"]
    async fn portable_winget_plan_targets_this_pcs_exact_ffmpeg_registration() {
        let records = desktop().unwrap();
        let ffmpeg = records
            .iter()
            .find(|record| record.winget.as_deref() == Some("Gyan.FFmpeg"))
            .unwrap();
        let product = "Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe";
        assert_eq!(winget_portable_product(ffmpeg).as_deref(), Some(product));
        let (exe, args) = winget_command(ffmpeg).await.unwrap();
        assert_eq!(Some(exe), winget_alias());
        assert_eq!(
            args,
            ["uninstall", "--product-code", product, "--scope", "user"]
        );
    }

    #[test]
    fn a_quiet_registration_is_used_only_without_the_regular_command() {
        let key = format!(r"Software\MYLE-command-{}", uuid::Uuid::new_v4());
        let scope = Scope::User;
        let view = View::Registry64;
        let hive = scope.key();
        let (registration, _) = hive
            .create_subkey_with_flags(&key, winreg::enums::KEY_WRITE | KEY_READ | view.flag())
            .unwrap();
        registration.set_value("DisplayName", &"Fixture").unwrap();
        let quiet = r#""C:\Program Files\Fixture\Uninstall.exe" /quiet"#;
        let regular = r#""C:\Program Files\Fixture\Uninstall.exe""#;
        registration
            .set_value("QuietUninstallString", &quiet)
            .unwrap();
        let identity = Identity::Desktop {
            scope,
            view,
            key: key.clone(),
        };
        let with_quiet_only = read_desktop(&identity).unwrap().unwrap();
        assert_eq!(with_quiet_only.command.as_deref(), Some(quiet));
        assert!(with_quiet_only.summary().quiet_uninstaller);
        registration.set_value("UninstallString", &regular).unwrap();
        let with_both = read_desktop(&identity).unwrap().unwrap();
        assert_eq!(with_both.command.as_deref(), Some(regular));
        assert!(!with_both.summary().quiet_uninstaller);
        drop(registration);
        hive.delete_subkey_with_flags(&key, view.flag()).unwrap();
    }
    #[test]
    fn a_registration_without_a_date_reports_when_its_key_was_last_written() {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;

        let root = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
        let key = format!(r"{root}\Uninstall\App");
        let scope = Scope::User;
        let view = View::Registry64;
        let hive = scope.key();
        let (registration, _) = hive
            .create_subkey_with_flags(&key, winreg::enums::KEY_WRITE | KEY_READ | view.flag())
            .unwrap();
        registration.set_value("DisplayName", &"Fixture").unwrap();
        let identity = Identity::Desktop {
            scope,
            view,
            key: key.clone(),
        };
        let record = read_key(&registration, &identity).unwrap().unwrap();
        let mut now = SYSTEMTIME::default();
        unsafe { GetLocalTime(&mut now) };
        let today = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
        drop(registration);
        hive.delete_subkey_all(&root).unwrap();
        assert_eq!(record.display.installed_on, None);
        assert_eq!(
            record.display.key_written_on.as_deref(),
            Some(today.as_str())
        );
    }

    #[test]
    fn an_unquoted_vendor_path_can_be_recovered_with_its_original_arguments() {
        let dir =
            std::env::temp_dir().join(format!("myle vendor command {}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("uninstall.exe");
        std::fs::write(&exe, b"file identity fixture").unwrap();
        let parsed =
            parse_registered_command(&format!("{} /uninstall \"two words\"", exe.display()));
        std::fs::remove_file(&exe).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let (path, args) = parsed.unwrap();
        assert_eq!(path, exe);
        assert_eq!(args, ["/uninstall", "two words"]);
    }
    #[test]
    fn presentation_uses_real_dates_and_estimated_kibibytes() {
        assert_eq!(estimated_bytes(Some(6_144)), Some(6 * 1024 * 1024));
        assert_eq!(estimated_bytes(Some(0)), None);
        assert_eq!(installation_day("20241130").as_deref(), Some("2024-11-30"));
        assert_eq!(
            installation_day("2024-02-29").as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(installation_day("2025-02-29"), None);
        assert_eq!(installation_day("2026-03-32"), None);
        assert_eq!(
            installation_day("10/29/2026").as_deref(),
            Some("2026-10-29")
        );
        assert_eq!(
            installation_day("29/10/2026").as_deref(),
            Some("2026-10-29")
        );
        assert_eq!(installation_day("2026/2/9").as_deref(), Some("2026-02-09"));
        assert_eq!(installation_day("4/8/2026"), None);
    }
    #[test]
    fn two_installations_with_one_display_name_have_distinct_identity() {
        let key = format!("{UNINSTALL}\\Fixture");
        let a = Identity::Desktop {
            scope: Scope::Machine,
            view: View::Registry32,
            key: key.clone(),
        };
        let b = Identity::Desktop {
            scope: Scope::Machine,
            view: View::Registry64,
            key,
        };
        assert_ne!(a.id(), b.id());
    }
    #[test]
    fn an_entry_with_an_unreadable_name_hides_none_of_the_entries_after_it() {
        use std::os::windows::ffi::OsStringExt;
        let base = format!(r"Software\MYLE-inventory-{}", uuid::Uuid::new_v4().simple());
        let path = format!(r"{base}\Uninstall");
        let hive = Scope::User.key();
        let (root, _) = hive.create_subkey(&path).unwrap();
        let stray = OsString::from_wide(&[u16::from(b'M'), 0xD800, u16::from(b'x')]);
        for (name, display) in [(OsString::from("A App"), "A App"), (stray, "Stray Name App"), (OsString::from("Z App"), "Z App")] {
            let (key, _) = root.create_subkey(&name).unwrap();
            key.set_value("DisplayName", &display).unwrap();
        }
        let mut scan = DesktopScan::default();
        scan_view(&root, Scope::User, View::Registry64, &path, &mut scan);
        drop(root);
        hive.delete_subkey_all(&base).unwrap();
        let mut names: Vec<_> = scan.records.iter().map(|record| record.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["A App", "Stray Name App", "Z App"]);
        assert!(scan.error.is_none());
    }

    #[test]
    fn every_incomplete_view_is_named_in_the_inventory_error() {
        let mut scan = DesktopScan::default();
        scan.unreadable(Scope::Machine, View::Registry32, "Access is denied. (os error 5)");
        scan.unreadable(Scope::Machine, View::Registry32, "Access is denied. (os error 5)");
        scan.unreadable(Scope::User, View::Registry64, "The data is invalid. (os error 13)");
        let error = scan.error.unwrap();
        assert!(error.contains("apps for all users, 32-bit Registry: 2 entries (Access is denied. (os error 5))"), "{error}");
        assert!(error.contains("this user's apps, 64-bit Registry: 1 entry"), "{error}");
    }

    #[test]
    fn a_package_that_only_gives_a_desktop_app_its_identity_is_part_of_that_app() {
        let desktop = Record {
            identity: Identity::Desktop { scope: Scope::User, view: View::Registry64, key: format!(r"{UNINSTALL}\{{771FD6B0}}_is1") },
            name: "Microsoft Visual Studio Code (User)".into(),
            publisher: "Microsoft Corporation".into(),
            version: "1.149.0".into(),
            location: Some(PathBuf::from(r"C:\Users\Fixture\AppData\Local\Programs\Microsoft VS Code")),
            icon: Some(PathBuf::from(r"C:\Users\Fixture\AppData\Local\Programs\Microsoft VS Code\Code.exe")),
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: DisplayDetails::default(),
        };
        let package = |publisher: &str, executables: &[&str]| Record {
            identity: Identity::Store { package: "Microsoft.VisualStudioCode_1.0.149.0_neutral__8wekyb3d8bbwe".into() },
            name: "Microsoft.VisualStudioCode".into(),
            publisher: publisher.into(),
            version: "1.0.149.0".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: DisplayDetails { external_executables: executables.iter().map(|exe| exe.to_string()).collect(), ..DisplayDetails::default() },
        };
        let signed = "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
        let mut records = vec![desktop, package(signed, &["Code.exe"]), package("CN=Someone Else", &["Code.exe"]), package(signed, &[])];
        mark_identity_packages(&mut records);
        assert!(records[1].display.component);
        assert_eq!(records[1].display.identity_of.as_deref(), Some("Microsoft Visual Studio Code (User)"));
        assert!(!records[2].display.component, "another publisher's package stays an app of its own");
        assert!(!records[3].display.component, "a package without external content stays an app of its own");
    }

    #[test]
    fn command_requires_an_unambiguous_local_exe() {
        let (path, args) =
            parse_command(r#""C:\Program Files\Tool\unins000.exe" "/with spaces" /interactive"#)
                .unwrap();
        assert_eq!(path, Path::new(r"C:\Program Files\Tool\unins000.exe"));
        assert_eq!(args, ["/with spaces", "/interactive"]);
        for cmd in [
            r"C:\Program Files\Tool\unins000.exe /q",
            r"..\tool.exe",
            r"\\server\dir\tool.exe",
            r"C:\Tool\uninstall.cmd",
            "C:\\Tool\\one.exe\nsecond",
        ] {
            assert!(parse_command(cmd).is_none(), "{cmd}");
        }
    }
    #[test]
    fn protected_roots_and_path_prefixes_are_distinguished() {
        assert!(is_program_root(Path::new(r"C:\Program Files\Tool")));
        assert!(!is_program_root(Path::new(r"C:\Users\Me\Documents\Tool")));
        assert!(!is_program_root(Path::new(
            r"C:\Program Files\WindowsApps\Package"
        )));
        assert!(!within(
            Path::new(r"C:\Apps\Toolbox"),
            Path::new(r"c:\Apps\Tool")
        ));
    }
}
