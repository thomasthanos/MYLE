//! Leftovers of known apps (VMware, Brave) in the Registry and on disk, each
//! with the evidence that ties it to the app and a proof (`Proof`) that is
//! checked again right before anything changes.
//!
//! Registry keys are counted once per physical key. One key can be seen
//! through several views: HKEY_CLASSES_ROOT repeats HKLM's and HKCU's
//! classes, and a shared key (TypeLib, AppID) looks the same from the 64-bit
//! and 32-bit views, while a redirected one (Interface) has two different
//! keys. Windows' own name of each opened key (`kernel_name`) tells them apart.
use super::scans::{Entry, finding};
use super::{Finding, Target, sys};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86,
};
use winreg::RegKey;
use winreg::enums::{KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

const INTERFACES: &str = r"Software\Classes\Interface";
const TYPE_LIBRARIES: &str = r"Software\Classes\TypeLib";
/// VMware's virtual disk type library (IDiskLib…, IVMXCreator…).
pub(super) const VMWARE_LIBRARY: Uuid = Uuid::from_u128(0x68c57a6a_2f94_4d7a_a1f9_3433c46e6d0f);
/// Windows' universal marshaler: the proxy most type-library interfaces name.
const UNIVERSAL_MARSHALER: &str = "{00020424-0000-0000-C000-000000000046}";
const VMWARE: &str = "VMware Workstation";
const VMWARE_VENDOR: &str = r"SOFTWARE\VMware, Inc.";
/// VMware Workstation's, Player's and the Remote Console's services and drivers.
const VMWARE_SERVICES: &[&str] = &[
    "vmx86", "vmci", "hcmon", "VMAuthdService", "VMUSBArbService", "VMnetDHCP", "VMware NAT Service",
    "VMnetAdapter", "VMnetBridge", "VMnetuserif", "vmusb", "vstor2-mntapi20-shared", "vmkbd", "VMwareHostd",
];
pub(super) const BRAVE_SETTINGS: &str = r"Software\BraveSoftware";
const BRAVE: &str = "Brave";
/// Brave's channels: each has its own settings key and program folder.
const CHANNELS: [(&str, &str); 4] = [
    ("Brave-Browser", "Brave"),
    ("Brave-Browser-Beta", "Brave Beta"),
    ("Brave-Browser-Nightly", "Brave Nightly"),
    ("Brave-Browser-Dev", "Brave Dev"),
];

// ─── Physical Registry keys ──────────────────────────────────────────────────

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryKey(key: *mut c_void, class: u32, info: *mut c_void, length: u32, result: *mut u32) -> i32;
}

/// The name Windows itself gives an open key (`\REGISTRY\MACHINE\SOFTWARE\…`):
/// one physical key has one, whatever view or alias opened it.
fn kernel_name(key: &RegKey) -> io::Result<String> {
    const KEY_NAME_INFORMATION: u32 = 3;
    let mut buffer = vec![0u8; 1024];
    loop {
        let mut needed = 0u32;
        // SAFETY: a live key handle, and a buffer of the length passed.
        let status = unsafe {
            NtQueryKey(key.raw_handle().cast(), KEY_NAME_INFORMATION, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut needed)
        };
        match status as u32 {
            0 => break,
            // STATUS_BUFFER_OVERFLOW, STATUS_BUFFER_TOO_SMALL
            0x8000_0005 | 0xC000_0023 if needed as usize > buffer.len() => buffer.resize(needed as usize, 0),
            other => return Err(io::Error::other(format!("Windows could not name a Registry key (0x{other:08X})."))),
        }
    }
    let length = u32::from_ne_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
    let units: Vec<u16> = buffer
        .get(4..4 + length)
        .ok_or_else(|| io::Error::other("Windows returned a short Registry key name."))?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_ne_bytes(*pair))
        .collect();
    Ok(String::from_utf16_lossy(&units))
}

/// Where this user's hive and classes hive are in Windows' own names.
pub(super) struct Hives {
    user: String,
    classes: String,
}

impl Hives {
    pub(super) fn read() -> io::Result<Self> {
        let open = |path: &str| sys::root("HKCU").open_subkey_with_flags(path, KEY_QUERY_VALUE | KEY_WOW64_64KEY);
        let software = kernel_name(&open("Software")?)?.to_lowercase();
        let user = software
            .strip_suffix(r"\software")
            .ok_or_else(|| io::Error::other("Unexpected name of this user's Registry hive."))?
            .to_string();
        let classes = kernel_name(&open(r"Software\Classes")?)?.to_lowercase();
        Ok(Self { user, classes })
    }

    /// The hive and the path that opens this very key in the 64-bit view
    /// (a 32-bit key's path spells out `WOW6432Node`).
    fn locate(&self, kernel: &str) -> Option<KeyRef> {
        let lower = kernel.to_lowercase();
        let after = |prefix: &str| {
            (lower.starts_with(prefix) && matches!(lower.as_bytes().get(prefix.len()), None | Some(b'\\')))
                .then(|| kernel.get(prefix.len()..).unwrap_or_default().trim_start_matches('\\').to_string())
        };
        let (hive, path) = if let Some(rest) = after(r"\registry\machine") {
            ("HKLM", rest)
        } else if let Some(rest) = after(&self.classes) {
            ("HKCU", if rest.is_empty() { r"Software\Classes".into() } else { format!(r"Software\Classes\{rest}") })
        } else {
            ("HKCU", after(&self.user)?)
        };
        (!path.is_empty()).then_some(KeyRef { hive, path })
    }
}

/// One physical Registry key: its hive and the path that opens it in the
/// 64-bit view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRef {
    pub hive: &'static str,
    pub path: String,
}

impl KeyRef {
    pub fn shown(&self) -> String {
        format!(r"{}\{}", self.hive, self.path)
    }

    /// How `reg export` names it in a backup file.
    pub fn reg_name(&self) -> String {
        let hive = if self.hive == "HKLM" { "HKEY_LOCAL_MACHINE" } else { "HKEY_CURRENT_USER" };
        format!(r"{hive}\{}", self.path)
    }

    pub fn bits(&self) -> u8 {
        if self.path.to_ascii_lowercase().contains("wow6432node") { 32 } else { 64 }
    }

    pub fn open(&self, access: u32) -> io::Result<RegKey> {
        sys::root(self.hive).open_subkey_with_flags(&self.path, access | KEY_WOW64_64KEY)
    }

    /// Present, gone, or unreadable (an error).
    pub fn present(&self) -> io::Result<bool> {
        match self.open(KEY_QUERY_VALUE) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn view(&self) -> String {
        format!("{} ({}-bit view)", self.shown(), self.bits())
    }
}

#[derive(Clone, Copy)]
struct View {
    hive: &'static str,
    flag: u32,
}

const VIEWS: [View; 4] = [
    View { hive: "HKLM", flag: KEY_WOW64_64KEY },
    View { hive: "HKLM", flag: KEY_WOW64_32KEY },
    View { hive: "HKCU", flag: KEY_WOW64_64KEY },
    View { hive: "HKCU", flag: KEY_WOW64_32KEY },
];

impl View {
    fn open(self, path: &str, access: u32) -> io::Result<RegKey> {
        sys::root(self.hive).open_subkey_with_flags(path, access | self.flag)
    }
}

/// The physical keys `path` names through `views`, each once.
fn physical_keys(path: &str, views: &[View], hives: &Hives) -> io::Result<Vec<KeyRef>> {
    let mut found = BTreeMap::new();
    for view in views {
        let key = match view.open(path, KEY_QUERY_VALUE) {
            Ok(key) => key,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        let kernel = kernel_name(&key)?;
        if let Some(located) = hives.locate(&kernel) {
            found.entry(kernel.to_lowercase()).or_insert(located);
        }
    }
    Ok(found.into_values().collect())
}

/// Subkeys and values in a key's whole tree, the key itself included.
fn tree_size(key: &RegKey, depth: usize) -> (usize, usize) {
    let values = key.query_info().map_or(0, |info| info.values as usize);
    let mut total = (1, values);
    if depth == 0 {
        return total;
    }
    for name in crate::registry_read::readable_keys(key) {
        if let Ok(child) = key.open_subkey_with_flags(&name, KEY_READ) {
            let (keys, values) = tree_size(&child, depth - 1);
            total.0 += keys;
            total.1 += values;
        }
    }
    total
}

fn registry_guid(text: &str) -> Option<Uuid> {
    let text = text.trim();
    Uuid::try_parse(text.strip_prefix('{')?.strip_suffix('}')?).ok()
}

fn not_found(error: &io::Error) -> bool {
    error.kind() == ErrorKind::NotFound
}

// ─── Proofs ──────────────────────────────────────────────────────────────────

/// What must still hold right before a known-app leftover changes. A failed
/// proof keeps the item, with the reason it gives.
#[derive(Clone, Debug)]
pub enum Proof {
    /// COM interface keys whose TypeLib names `library`, which is registered
    /// in no view, while nothing of VMware's is installed or registered.
    ComInterfaces { library: Uuid },
    /// VMware's own Registry key or folder, while nothing of VMware's is
    /// installed or registered as a service or driver.
    Vmware,
    /// Empty keys VMware's services and drivers left in Windows' service
    /// list: still empty, still unknown to the Service Control Manager, and
    /// no VMware product installed.
    EmptyServiceKeys,
    /// One Brave channel's settings, while the channel is not installed and
    /// its key holds nothing another app registered.
    BraveChannel { channel: String, roots: Vec<PathBuf> },
    /// Brave's updater settings, while no Brave channel is installed.
    BraveUpdate { roots: Vec<PathBuf> },
    /// A test's proof: holds unless it names a reason to keep.
    #[cfg(test)]
    Fixture { keep: Option<String> },
}

impl Proof {
    /// The app the item belongs to.
    pub fn app(&self) -> &'static str {
        match self {
            Self::ComInterfaces { .. } | Self::Vmware | Self::EmptyServiceKeys => VMWARE,
            Self::BraveChannel { .. } | Self::BraveUpdate { .. } => BRAVE,
            #[cfg(test)]
            Self::Fixture { .. } => "Fixture",
        }
    }

    /// Checks the proof against the PC as it is now. `Err` says why the item
    /// stays.
    pub fn verify(&self, keys: &[KeyRef]) -> Result<(), String> {
        let entries = super::scans::uninstall_entries();
        match self {
            Self::ComInterfaces { library } => {
                match library_registered(*library) {
                    Ok(false) => {}
                    Ok(true) => return Err("VMware's type library is registered again (reinstalled or repaired after the scan). The interfaces stay.".into()),
                    Err(error) => return Err(format!("MYLE could not check VMware's type library again: {error}")),
                }
                if let Some(why) = vmware_in_use(&entries) {
                    return Err(why);
                }
                for key in keys {
                    match key.open(KEY_READ) {
                        Ok(open) => {
                            if interface_library(&open) != Some(*library) {
                                return Err(format!("{} changed after the scan and no longer names VMware's type library. Scan again.", key.shown()));
                            }
                        }
                        Err(error) if not_found(&error) => {}
                        Err(error) => return Err(format!("MYLE could not read {} again: {error}", key.shown())),
                    }
                }
                Ok(())
            }
            Self::Vmware => vmware_in_use(&entries).map_or(Ok(()), Err),
            Self::EmptyServiceKeys => {
                if let Some(product) = vmware_product(&entries) {
                    return Err(format!("{product} is installed and may register these again."));
                }
                for key in keys {
                    let name = key.path.rsplit('\\').next().unwrap_or_default();
                    match sys::service_state(name) {
                        Ok(None) => {}
                        Ok(Some(_)) => return Err(format!("\"{name}\" is registered with Windows again. It stays.")),
                        Err(error) => return Err(format!("MYLE could not ask Windows about \"{name}\": {error}")),
                    }
                    match key.open(KEY_READ) {
                        Ok(open) if open.query_info().is_ok_and(|info| info.sub_keys == 0 && info.values == 0) => {}
                        Ok(_) => return Err(format!("{} is no longer empty. It stays; scan again.", key.shown())),
                        Err(error) if not_found(&error) => {}
                        Err(error) => return Err(format!("MYLE could not read {} again: {error}", key.shown())),
                    }
                }
                Ok(())
            }
            Self::BraveChannel { channel, roots } => {
                let label = channel_label(channel);
                match channel_state(channel, roots, &entries) {
                    Channel::Missing => {}
                    Channel::Installed(why) => return Err(format!("{label} is installed again ({why}). Its settings stay.")),
                    Channel::Unknown(why) => return Err(why),
                }
                for key in keys {
                    let open = match key.open(KEY_READ) {
                        Ok(open) => open,
                        Err(error) if not_found(&error) => continue,
                        Err(error) => return Err(format!("MYLE could not read {} again: {error}", key.shown())),
                    };
                    let hosts = foreign_hosts(&open, roots);
                    if !hosts.is_empty() {
                        return Err(hosts_reason(&hosts, own_content(&open) > 0));
                    }
                }
                Ok(())
            }
            #[cfg(test)]
            Self::Fixture { keep } => keep.clone().map_or(Ok(()), Err),
            Self::BraveUpdate { roots } => match installed_channel(roots, &entries) {
                Some(why) => Err(format!("{why}: Brave's updater settings are shared by its channels and stay.")),
                None => Ok(()),
            },
        }
    }
}

// ─── VMware ──────────────────────────────────────────────────────────────────

/// A VMware product Windows lists as installed: Workstation, Player, the
/// Remote Console, VIX, the OVF Tool and VMware Tools share the vendor's
/// Registry areas.
fn vmware_product(entries: &[Entry]) -> Option<String> {
    entries
        .iter()
        .map(|entry| &entry.app)
        .find(|app| sys::norm(&app.name).contains("vmware") || sys::norm(&app.publisher).contains("vmware"))
        .map(|app| app.name.clone())
}

/// What is left of VMware's services and drivers.
#[derive(Default)]
struct Services {
    /// Known to Windows' Service Control Manager: they may still run.
    registered: Vec<&'static str>,
    /// A key under `Services` with something in it but no service behind it.
    unclear: Vec<&'static str>,
    /// Empty keys under `Services` with no service behind them.
    empty: Vec<KeyRef>,
}

/// VMware's services and drivers as Windows' Service Control Manager sees
/// them: a key left in `Services` is not a service.
fn vmware_services() -> io::Result<Services> {
    let mut found = Services::default();
    for name in VMWARE_SERVICES {
        if sys::service_state(name)?.is_some() {
            found.registered.push(name);
            continue;
        }
        let key = KeyRef { hive: "HKLM", path: format!(r"SYSTEM\CurrentControlSet\Services\{name}") };
        match key.open(KEY_READ) {
            Ok(open) if open.query_info().is_ok_and(|info| info.sub_keys == 0 && info.values == 0) => found.empty.push(key),
            Ok(_) => found.unclear.push(name),
            Err(error) if not_found(&error) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(found)
}

/// Why VMware's leftovers stay, when anything of VMware's is still there.
fn vmware_in_use(entries: &[Entry]) -> Option<String> {
    if let Some(product) = vmware_product(entries) {
        return Some(format!("{product} is installed. VMware's products share these Registry areas and may still use them."));
    }
    match vmware_services() {
        Ok(services) if !services.registered.is_empty() => Some(format!(
            "VMware's {} \"{}\" {} still registered with Windows, so these items may still serve {}.",
            if services.registered.len() == 1 { "service or driver" } else { "services and drivers" },
            services.registered.join("\", \""),
            if services.registered.len() == 1 { "is" } else { "are" },
            if services.registered.len() == 1 { "it" } else { "them" },
        )),
        Ok(services) if !services.unclear.is_empty() => Some(format!(
            "Windows keeps settings for VMware's \"{}\" without a service behind them (it may be removed at the next restart). Restart Windows and scan again.",
            services.unclear.join("\", \"")
        )),
        Ok(_) => None,
        Err(error) => Some(format!("MYLE could not ask Windows about VMware's services and drivers ({error}), so it cannot confirm nothing of VMware's runs.")),
    }
}

/// The evidence lines every VMware finding shows: what is installed and what
/// Windows' service database holds.
fn vmware_state_lines(entries: &[Entry]) -> Vec<String> {
    let mut lines = vec![match vmware_product(entries) {
        Some(product) => format!("Installed: {product} (Windows' list of installed apps)."),
        None => "No VMware product is in Windows' list of installed apps (64-bit, 32-bit and per-user entries, components included).".into(),
    }];
    lines.push(match vmware_services() {
        Ok(services) if !services.registered.is_empty() => format!("Registered with Windows: {}.", services.registered.join(", ")),
        Ok(services) => {
            let mut line = "No VMware service or driver is registered with Windows (Service Control Manager).".to_string();
            if !services.empty.is_empty() {
                let names: Vec<_> = services.empty.iter().map(|key| key.path.rsplit('\\').next().unwrap_or_default()).collect();
                line.push_str(&format!(" Empty keys remain for {}; Windows reports them as not installed.", names.join(", ")));
            }
            line
        }
        Err(error) => format!("Windows' service list could not be read: {error}."),
    });
    lines
}

/// Whether a type library is registered in any view (`Err`: a view could not
/// be read).
fn library_registered(library: Uuid) -> io::Result<bool> {
    let path = format!(r"{TYPE_LIBRARIES}\{}", library.braced());
    let mut unreadable = None;
    for view in VIEWS {
        match view.open(&path, KEY_QUERY_VALUE) {
            Ok(_) => return Ok(true),
            Err(error) if not_found(&error) => {}
            Err(error) => unreadable = Some(error),
        }
    }
    unreadable.map_or(Ok(false), Err)
}

/// The type library an interface key names.
fn interface_library(interface: &RegKey) -> Option<Uuid> {
    let reference = interface.open_subkey_with_flags("TypeLib", KEY_QUERY_VALUE).ok()?;
    registry_guid(&sys::string(&reference, "")?)
}

struct Interface {
    iid: Uuid,
    key: KeyRef,
    name: String,
    proxy: Option<String>,
    size: (usize, usize),
}

/// The interface keys that name `library`, once per physical key.
fn interfaces_of(library: Uuid, hives: &Hives) -> Vec<Interface> {
    let mut found: BTreeMap<String, Interface> = BTreeMap::new();
    for view in VIEWS {
        let Ok(root) = view.open(INTERFACES, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE) else {
            continue;
        };
        for name in crate::registry_read::readable_keys(&root) {
            let Some(iid) = registry_guid(&name) else {
                continue;
            };
            // One open per interface: its TypeLib subkey, read straight from the root.
            let named = root
                .open_subkey_with_flags(format!(r"{name}\TypeLib"), KEY_QUERY_VALUE | view.flag)
                .ok()
                .and_then(|reference| registry_guid(&sys::string(&reference, "")?));
            if named != Some(library) {
                continue;
            }
            let Ok(key) = root.open_subkey_with_flags(&name, KEY_READ | view.flag) else {
                continue;
            };
            let Ok(kernel) = kernel_name(&key) else {
                continue;
            };
            let Some(located) = hives.locate(&kernel) else {
                continue;
            };
            found.entry(kernel.to_lowercase()).or_insert_with(|| Interface {
                iid,
                key: located,
                name: sys::string(&key, "").map_or_else(|| iid.braced().to_string(), |name| name.trim().chars().take(80).collect()),
                proxy: ["ProxyStubClsid32", "ProxyStubClsid"].iter().find_map(|sub| {
                    key.open_subkey_with_flags(sub, KEY_QUERY_VALUE).ok().and_then(|proxy| sys::string(&proxy, ""))
                }),
                size: tree_size(&key, 4),
            });
        }
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by_key(|item| (item.iid, item.key.bits()));
    list
}

/// VMware's leftovers: COM interfaces of its removed type library, its vendor
/// Registry keys and its ProgramData folder.
pub(super) fn vmware(entries: &[Entry], elevated: bool) -> Vec<(Finding, Target)> {
    let Ok(hives) = Hives::read() else {
        return Vec::new();
    };
    let in_use = vmware_in_use(entries);
    let state = vmware_state_lines(entries);
    let with_state = |mut found: (Finding, Target)| {
        found.0.evidence.splice(1..1, state.iter().cloned());
        found
    };
    let mut out = Vec::new();
    match library_registered(VMWARE_LIBRARY) {
        Ok(true) => {}
        Ok(false) => out.extend(vmware_interfaces(interfaces_of(VMWARE_LIBRARY, &hives), in_use.clone(), elevated).map(with_state)),
        Err(error) => {
            let interfaces = interfaces_of(VMWARE_LIBRARY, &hives);
            let why = Some(format!("MYLE could not read every type library view ({error}), so it cannot confirm VMware's is gone."));
            out.extend(vmware_interfaces(interfaces, why, elevated).map(with_state));
        }
    }
    for (scope, views) in [("this user", &VIEWS[2..3]), ("all users", &VIEWS[0..2])] {
        if let Ok(keys) = physical_keys(VMWARE_VENDOR, views, &hives)
            && !keys.is_empty()
        {
            out.push(with_state(vmware_settings(keys, scope, in_use.clone(), elevated)));
        }
    }
    if let Ok(services) = vmware_services()
        && !services.empty.is_empty()
    {
        // Their own proof: nothing installed and each key still empty with no service behind it.
        let kept = vmware_product(entries).map(|product| format!("{product} is installed and may register these again."));
        out.push(with_state(vmware_service_keys(services.empty, kept, elevated)));
    }
    if let Some(folder) = crate::storage::known_folder(&FOLDERID_ProgramData).map(|data| data.join("VMware"))
        && let Some(found) = vmware_folder(&folder, in_use, elevated)
    {
        out.push(with_state(found));
    }
    out
}

fn vmware_service_keys(keys: Vec<KeyRef>, kept: Option<String>, elevated: bool) -> (Finding, Target) {
    let names: Vec<&str> = keys.iter().map(|key| key.path.rsplit('\\').next().unwrap_or_default()).collect();
    let mut item = finding("leftovers", "VMware driver and service keys without a service");
    item.app = Some(VMWARE.into());
    item.path = keys.first().map(KeyRef::shown);
    item.detail = format!(
        "{} empty key{} in Windows' service list remain for {}. No driver or service is behind {}.",
        keys.len(),
        if keys.len() == 1 { "" } else { "s" },
        names.join(", "),
        if keys.len() == 1 { "it" } else { "them" }
    );
    item.evidence = vec![
        format!("Owner: {} are VMware's driver and service names (virtualization, host monitor, network).", names.join(", ")),
        "Not installed: Windows' Service Control Manager reports each as not installed (error 1060). Nothing loads or starts them.".into(),
        "Empty: no ImagePath, Type or Start value and no subkeys.".into(),
    ];
    item.evidence.extend(keys.iter().map(|key| format!("Key: {}", key.view())));
    item.flags.push("Registry".into());
    let target = Target::AppLeftover { keys, folders: Vec::new(), proof: Proof::EmptyServiceKeys, prune: None };
    offer(&mut item, "deleteKey", kept, true, elevated);
    (item, target)
}

fn vmware_interfaces(interfaces: Vec<Interface>, in_use: Option<String>, elevated: bool) -> Option<(Finding, Target)> {
    let first = interfaces.first()?;
    let ids: std::collections::BTreeSet<Uuid> = interfaces.iter().map(|item| item.iid).collect();
    let bits64 = interfaces.iter().filter(|item| item.key.bits() == 64).count();
    let (keys, values) = interfaces.iter().fold((0, 0), |(k, v), item| (k + item.size.0, v + item.size.1));
    let mut names: Vec<&str> = interfaces.iter().map(|item| item.name.as_str()).collect();
    names.dedup();
    let mut item = finding("leftovers", "VMware Workstation: COM interface registrations");
    item.app = Some(VMWARE.into());
    item.path = Some(first.key.shown());
    item.detail = format!(
        "{} interface IDs in {} Registry keys name VMware's type library {}, which is no longer registered. Interfaces include {}.",
        ids.len(),
        interfaces.len(),
        VMWARE_LIBRARY.braced(),
        names.iter().take(3).copied().collect::<Vec<_>>().join(", ")
    );
    let shared_proxy = interfaces.iter().all(|item| item.proxy.as_deref().is_none_or(|proxy| proxy.eq_ignore_ascii_case(UNIVERSAL_MARSHALER)));
    item.evidence = vec![
        format!("Owner: every key's TypeLib value is {}, VMware's virtual disk type library.", VMWARE_LIBRARY.braced()),
        "Type library: registered in no Registry view (machine or user, 64-bit or 32-bit).".into(),
        format!(
            "Counted once per physical key: {bits64} in the 64-bit view, {} in the 32-bit view. HKEY_CLASSES_ROOT shows the same keys again and is not counted.",
            interfaces.len() - bits64
        ),
        format!("In all: {keys} Registry keys and {values} values, subkeys included."),
    ];
    if shared_proxy {
        item.evidence.push(format!("Proxy: Windows' shared universal marshaler {UNIVERSAL_MARSHALER}. Only the interface keys go; the marshaler is not touched."));
    }
    item.evidence.extend(interfaces.iter().map(|interface| format!("Key: {} · {}", interface.key.view(), interface.name)));
    item.flags.push("Registry".into());
    let target = Target::AppLeftover {
        keys: interfaces.iter().map(|interface| interface.key.clone()).collect(),
        folders: Vec::new(),
        proof: Proof::ComInterfaces { library: VMWARE_LIBRARY },
        prune: None,
    };
    offer(&mut item, "deleteKey", in_use, true, elevated);
    Some((item, target))
}

fn vmware_settings(keys: Vec<KeyRef>, scope: &str, in_use: Option<String>, elevated: bool) -> (Finding, Target) {
    let machine = keys.iter().any(|key| key.hive == "HKLM");
    let mut item = finding("leftovers", format!("VMware settings in the Registry ({scope})"));
    item.app = Some(VMWARE.into());
    item.path = keys.first().map(KeyRef::shown);
    let mut subkeys = Vec::new();
    let (mut total_keys, mut total_values) = (0, 0);
    for key in &keys {
        if let Ok(open) = key.open(KEY_READ) {
            subkeys.extend(crate::registry_read::readable_keys(&open));
            let (k, v) = tree_size(&open, 8);
            total_keys += k;
            total_values += v;
        }
    }
    item.detail = format!(
        "VMware's own Registry key remains: {} key{} and {total_values} value{} in all{}.",
        total_keys,
        if total_keys == 1 { "" } else { "s" },
        if total_values == 1 { "" } else { "s" },
        if subkeys.is_empty() { String::new() } else { format!(", such as {}", subkeys.iter().take(3).cloned().collect::<Vec<_>>().join(", ")) }
    );
    item.evidence = vec![r"Owner: the key is named exactly “VMware, Inc.”, VMware's vendor key.".into()];
    item.evidence.extend(keys.iter().map(|key| format!("Key: {}", key.view())));
    item.flags.push("Registry".into());
    let target = Target::AppLeftover { keys, folders: Vec::new(), proof: Proof::Vmware, prune: None };
    offer(&mut item, "deleteKey", in_use, machine, elevated);
    (item, target)
}

fn vmware_folder(folder: &Path, in_use: Option<String>, elevated: bool) -> Option<(Finding, Target)> {
    let meta = std::fs::symlink_metadata(folder).ok()?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return None;
    }
    let names: Vec<String> = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    let (size, files, _) = sys::folder_stats(folder, 20_000, 0);
    let mut item = finding("leftovers", "VMware data in ProgramData");
    item.app = Some(VMWARE.into());
    item.path = Some(folder.to_string_lossy().into_owned());
    item.size = Some(size);
    item.detail = format!(
        "VMware's shared data folder remains with {files} file{}{}.",
        if files == 1 { "" } else { "s" },
        if names.is_empty() { String::new() } else { format!(" in {}", names.iter().take(4).cloned().collect::<Vec<_>>().join(", ")) }
    );
    item.evidence = vec!["Owner: the folder is VMware's vendor folder in ProgramData.".into()];
    let needs_admin = !sys::can_delete(folder);
    let target = Target::AppLeftover { keys: Vec::new(), folders: vec![folder.to_path_buf()], proof: Proof::Vmware, prune: None };
    offer(&mut item, "recycle", in_use, needs_admin, elevated);
    Some((item, target))
}

/// Offers `action` for a proven leftover, or keeps it with `kept` as the reason.
fn offer(item: &mut Finding, action: &'static str, kept: Option<String>, machine: bool, elevated: bool) {
    match kept {
        Some(reason) => {
            item.review_reason = Some(reason);
            item.confidence = Some(40);
        }
        None => {
            item.actions = vec![action];
            item.recommended = true;
            item.confidence = Some(95);
            if machine && !elevated {
                item.flags.push("Needs administrator".into());
            }
        }
    }
}

// ─── Brave ───────────────────────────────────────────────────────────────────

pub(super) fn brave_roots() -> Vec<PathBuf> {
    [&FOLDERID_LocalAppData, &FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86]
        .into_iter()
        .filter_map(crate::storage::known_folder)
        .map(|root| root.join("BraveSoftware"))
        .collect()
}

fn channel_label(channel: &str) -> &str {
    CHANNELS.iter().find(|(key, _)| key.eq_ignore_ascii_case(channel)).map_or(channel, |(_, label)| label)
}

enum Channel {
    Installed(String),
    Missing,
    Unknown(String),
}

/// Whether a Brave channel is on this PC: its program in a standard place, or
/// its entry in Windows' list of installed apps.
fn channel_state(channel: &str, roots: &[PathBuf], entries: &[Entry]) -> Channel {
    for root in roots {
        let exe = root.join(channel).join(r"Application\brave.exe");
        match sys::path_status(&exe, false) {
            sys::Presence::Present => return Channel::Installed(format!("{} exists", exe.display())),
            sys::Presence::Unknown => return Channel::Unknown(format!("MYLE could not check {}, so the settings stay.", exe.display())),
            sys::Presence::Missing => {}
        }
    }
    let key = format!("BraveSoftware {channel}");
    match entries.iter().find(|entry| entry.key.eq_ignore_ascii_case(&key)) {
        Some(entry) => Channel::Installed(format!("Windows lists {}", entry.app.name)),
        None => Channel::Missing,
    }
}

fn installed_channel(roots: &[PathBuf], entries: &[Entry]) -> Option<String> {
    CHANNELS.iter().find_map(|(channel, label)| match channel_state(channel, roots, entries) {
        Channel::Installed(_) => Some(format!("{label} is installed")),
        Channel::Unknown(_) => Some(format!("{label} could not be checked")),
        Channel::Missing => None,
    })
}

/// A browser connection another app registered under Brave's key.
struct Host {
    name: String,
    manifest: String,
    owner: String,
}

/// The native messaging hosts in a channel key that are not Brave's own:
/// their manifest is outside Brave's folders.
fn foreign_hosts(channel: &RegKey, roots: &[PathBuf]) -> Vec<Host> {
    let Ok(hosts) = channel.open_subkey_with_flags("NativeMessagingHosts", KEY_READ) else {
        return Vec::new();
    };
    let inside_brave = |path: &str| {
        let path = path.to_lowercase();
        roots.iter().any(|root| path.starts_with(&format!("{}\\", root.to_string_lossy().to_lowercase().trim_end_matches('\\'))))
    };
    crate::registry_read::readable_keys(&hosts)
        .filter_map(|name| {
            let manifest = hosts.open_subkey_with_flags(&name, KEY_QUERY_VALUE).ok().and_then(|key| sys::string(&key, "")).unwrap_or_default();
            if inside_brave(&manifest) {
                return None;
            }
            let owner = if name.eq_ignore_ascii_case(crate::passwords::browser::HOST_NAME) {
                "MYLE Passwords (MYLE registers it for every supported browser)".into()
            } else {
                manifest_program(&manifest).unwrap_or_else(|| name.clone())
            };
            Some(Host { name, manifest, owner })
        })
        .collect()
}

/// The program a native messaging manifest starts, by file name.
fn manifest_program(manifest: &str) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    Path::new(json.get("path")?.as_str()?).file_name().map(|name| name.to_string_lossy().into_owned())
}

/// Values and subkeys in a channel key besides other apps' browser connections.
fn own_content(channel: &RegKey) -> usize {
    let values = channel.query_info().map_or(0, |info| info.values as usize);
    let subkeys = crate::registry_read::readable_keys(channel).filter(|name| !name.eq_ignore_ascii_case("NativeMessagingHosts")).count();
    let hosts_values = channel
        .open_subkey_with_flags("NativeMessagingHosts", KEY_QUERY_VALUE)
        .ok()
        .and_then(|hosts| hosts.query_info().ok())
        .map_or(0, |info| info.values as usize);
    values + subkeys + hosts_values
}

fn hosts_reason(hosts: &[Host], brave_data: bool) -> String {
    let list = hosts.iter().map(|host| format!("{} ({}, {})", host.owner, host.name, host.manifest)).collect::<Vec<_>>().join("; ");
    if brave_data {
        format!("The key also holds another app's browser connection: {list}. That registration is not Brave's, so the key stays.")
    } else {
        format!("Nothing of Brave's own is left. The key only holds another app's browser connection: {list}. That registration is not Brave's, so it stays.")
    }
}

/// Brave's settings in this user's Registry, one finding per channel (and the
/// updater), told apart by which channels are installed.
pub(super) fn brave(entries: &[Entry]) -> Vec<(Finding, Target)> {
    brave_at(BRAVE_SETTINGS, &brave_roots(), entries)
}

fn brave_at(settings: &str, roots: &[PathBuf], entries: &[Entry]) -> Vec<(Finding, Target)> {
    let Ok(root) = sys::root("HKCU").open_subkey_with_flags(settings, KEY_READ | KEY_WOW64_64KEY) else {
        return Vec::new();
    };
    let parent = KeyRef { hive: "HKCU", path: settings.into() };
    let mut out = Vec::new();
    for name in crate::registry_read::readable_keys(&root) {
        let key = KeyRef { hive: "HKCU", path: format!(r"{settings}\{name}") };
        let Ok(open) = key.open(KEY_READ) else {
            continue;
        };
        let (keys, values) = tree_size(&open, 8);
        let size = format!("{keys} key{} and {values} value{} in all", if keys == 1 { "" } else { "s" }, if values == 1 { "" } else { "s" });
        let mut item = finding("leftovers", String::new());
        item.app = Some(BRAVE.into());
        item.path = Some(key.shown());
        item.flags.push("Registry".into());
        item.evidence.push(format!("Key: {} · {size}", key.view()));
        let (proof, kept) = if let Some((channel, label)) = CHANNELS.iter().find(|(channel, _)| channel.eq_ignore_ascii_case(&name)) {
            item.title = format!("{label} settings in the Registry");
            match channel_state(channel, roots, entries) {
                Channel::Installed(_) => continue,
                Channel::Unknown(why) => (None, Some(why)),
                Channel::Missing => {
                    item.evidence.push(format!("{label} is not installed: no brave.exe in its standard folders and no “BraveSoftware {channel}” entry in Windows' list of installed apps."));
                    if let Some(other) = installed_channel(roots, entries) {
                        item.evidence.push(format!("{other}; it keeps its own key, which stays."));
                    }
                    let hosts = foreign_hosts(&open, roots);
                    let kept = (!hosts.is_empty()).then(|| hosts_reason(&hosts, own_content(&open) > 0));
                    (Some(Proof::BraveChannel { channel: (*channel).into(), roots: roots.to_vec() }), kept)
                }
            }
        } else if name.eq_ignore_ascii_case("Update") {
            item.title = "Brave updater settings in the Registry".into();
            match installed_channel(roots, entries) {
                Some(_) => continue,
                None => {
                    item.evidence.push("No Brave channel is installed; the updater serves only Brave's channels.".into());
                    (Some(Proof::BraveUpdate { roots: roots.to_vec() }), None)
                }
            }
        } else {
            item.title = format!("Brave Registry key “{name}”");
            (None, Some(format!("MYLE does not know what Brave keeps in “{name}”, so it cannot prove nothing else uses it.")))
        };
        item.detail = format!("Brave's {} remains in this Windows profile: {size}.", if name.eq_ignore_ascii_case("Update") { "updater key" } else { "settings key" });
        // Without a proof there is nothing to offer: the item is shown, kept.
        let target = match proof {
            Some(proof) => Target::AppLeftover { keys: vec![key], folders: Vec::new(), proof, prune: Some(parent.clone()) },
            None => Target::Info,
        };
        offer(&mut item, "deleteKey", kept, false, false);
        out.push((item, target));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::scans::Installed;
    use super::*;
    use winreg::enums::KEY_WRITE;

    fn fixture_root() -> String {
        format!(r"Software\MYLE-health-test-{}", Uuid::new_v4().simple())
    }

    fn entry(key: &str, name: &str, publisher: &str) -> Entry {
        Entry {
            key: key.into(),
            app: Installed { name: name.into(), install_location: None, uninstall: None, publisher: publisher.into(), display_icon: None },
        }
    }

    #[test]
    fn one_physical_key_is_counted_once_through_every_view() {
        let hives = Hives::read().unwrap();
        // A redirected key: the 32-bit and 64-bit views are two keys.
        let iid = Uuid::new_v4().braced().to_string();
        let path = format!(r"{INTERFACES}\{iid}");
        let root = sys::root("HKCU");
        root.create_subkey_with_flags(&path, KEY_WRITE | KEY_WOW64_32KEY).unwrap();
        let only_32 = physical_keys(&path, &VIEWS[2..4], &hives).unwrap();
        root.create_subkey_with_flags(&path, KEY_WRITE | KEY_WOW64_64KEY).unwrap();
        let both = physical_keys(&path, &VIEWS[2..4], &hives).unwrap();
        // A shared key: both views open the same key.
        let shared = fixture_root();
        root.create_subkey(&shared).unwrap();
        let once = physical_keys(&shared, &VIEWS[2..4], &hives).unwrap();
        root.delete_subkey_with_flags(&path, KEY_WOW64_32KEY).unwrap();
        root.delete_subkey_with_flags(&path, KEY_WOW64_64KEY).unwrap();
        root.delete_subkey(&shared).unwrap();
        assert_eq!(only_32.len(), 1);
        assert_eq!(only_32[0].bits(), 32);
        assert!(only_32[0].path.eq_ignore_ascii_case(&format!(r"Software\Classes\WOW6432Node\Interface\{iid}")), "{}", only_32[0].path);
        assert_eq!(both.len(), 2);
        assert_eq!(once.len(), 1);
        assert_eq!(once[0].hive, "HKCU");
        assert!(once[0].path.eq_ignore_ascii_case(&shared), "{}", once[0].path);
    }

    #[test]
    fn missing_com_library_interfaces_are_grouped_with_their_evidence() {
        let key = |iid: u128, bits: u8| Interface {
            iid: Uuid::from_u128(iid),
            key: KeyRef {
                hive: "HKLM",
                path: if bits == 64 { format!(r"SOFTWARE\Classes\Interface\{}", Uuid::from_u128(iid).braced()) } else { format!(r"SOFTWARE\WOW6432Node\Classes\Interface\{}", Uuid::from_u128(iid).braced()) },
            },
            name: format!("IFixture{iid}"),
            proxy: Some(UNIVERSAL_MARSHALER.into()),
            size: (4, 5),
        };
        let (item, target) = vmware_interfaces(vec![key(1, 64), key(1, 32), key(2, 64)], None, false).unwrap();
        assert!(item.detail.starts_with("2 interface IDs in 3 Registry keys"));
        assert!(item.evidence.iter().any(|line| line.contains("2 in the 64-bit view, 1 in the 32-bit view")));
        assert!(item.evidence.iter().any(|line| line.contains("12 Registry keys and 15 values")));
        assert_eq!(item.actions, vec!["deleteKey"]);
        assert!(item.recommended && item.flags.iter().any(|flag| flag == "Needs administrator"));
        let Target::AppLeftover { keys, proof: Proof::ComInterfaces { .. }, .. } = target else { panic!("wrong target") };
        assert_eq!(keys.len(), 3);
        // A VMware product still installed keeps them, with the reason.
        let (kept, _) = vmware_interfaces(vec![key(1, 64)], vmware_in_use(&[entry("VMRC", "VMware Remote Console", "VMware, Inc.")]), true).unwrap();
        assert!(kept.actions.is_empty() && !kept.recommended);
        assert!(kept.review_reason.unwrap().contains("VMware Remote Console is installed"));
    }

    fn channel_fixture(settings: &str, channel: &str, host: Option<(&str, &str)>) {
        let (key, _) = sys::root("HKCU").create_subkey(format!(r"{settings}\{channel}")).unwrap();
        key.set_value("lastrun", &"13370000").unwrap();
        if let Some((name, manifest)) = host {
            let (host, _) = key.create_subkey(format!(r"NativeMessagingHosts\{name}")).unwrap();
            host.set_value("", &manifest).unwrap();
        }
    }

    #[test]
    fn stable_settings_are_cleanable_while_an_installed_beta_keeps_its_own() {
        let settings = fixture_root();
        let roots = vec![std::env::temp_dir().join(format!("myle-brave-{}", Uuid::new_v4().simple()))];
        let beta = roots[0].join(r"Brave-Browser-Beta\Application");
        std::fs::create_dir_all(&beta).unwrap();
        std::fs::write(beta.join("brave.exe"), b"fixture").unwrap();
        channel_fixture(&settings, "Brave-Browser", None);
        channel_fixture(&settings, "Brave-Browser-Beta", None);
        sys::root("HKCU").create_subkey(format!(r"{settings}\Update")).unwrap();
        let found = brave_at(&settings, &roots, &[]);
        let stable_proof = Proof::BraveChannel { channel: "Brave-Browser".into(), roots: roots.clone() };
        let proof_before = stable_proof.verify(&[KeyRef { hive: "HKCU", path: format!(r"{settings}\Brave-Browser") }]);
        // Beta goes too: Stable's proof still holds, the updater's does not yet.
        std::fs::remove_dir_all(&roots[0]).unwrap();
        let after_beta = brave_at(&settings, &roots, &[]);
        sys::root("HKCU").delete_subkey_all(&settings).unwrap();
        let titles: Vec<_> = found.iter().map(|(item, _)| item.title.as_str()).collect();
        assert_eq!(titles, ["Brave settings in the Registry"]);
        assert!(found[0].0.recommended && found[0].0.actions == ["deleteKey"]);
        assert!(found[0].0.evidence.iter().any(|line| line.contains("Brave Beta is installed")));
        assert!(proof_before.is_ok());
        assert_eq!(after_beta.len(), 3);
        assert!(after_beta.iter().all(|(item, _)| item.recommended));
    }

    #[test]
    fn another_apps_browser_connection_keeps_the_brave_key() {
        let settings = fixture_root();
        let roots = vec![std::env::temp_dir().join(format!("myle-brave-{}", Uuid::new_v4().simple()))];
        let (key, _) = sys::root("HKCU").create_subkey(format!(r"{settings}\Brave-Browser\NativeMessagingHosts\{}", crate::passwords::browser::HOST_NAME)).unwrap();
        key.set_value("", &r"C:\Users\Fixture\AppData\Local\MYLE\native-messaging\chrome.json").unwrap();
        drop(key);
        let found = brave_at(&settings, &roots, &[]);
        let proof = Proof::BraveChannel { channel: "Brave-Browser".into(), roots }
            .verify(&[KeyRef { hive: "HKCU", path: format!(r"{settings}\Brave-Browser") }]);
        sys::root("HKCU").delete_subkey_all(&settings).unwrap();
        assert_eq!(found.len(), 1);
        let item = &found[0].0;
        assert!(item.actions.is_empty() && !item.recommended);
        let reason = item.review_reason.as_deref().unwrap();
        assert!(reason.starts_with("Nothing of Brave's own is left"), "{reason}");
        assert!(reason.contains("MYLE Passwords"));
        assert!(proof.unwrap_err().contains("MYLE Passwords"));
    }

    #[test]
    #[ignore = "reads this PC's VMware and Brave leftovers; changes nothing"]
    fn this_pc_s_known_app_leftovers() {
        let hives = Hives::read().unwrap();
        // How other tools' counts arise: one key seen through several views.
        let appid = r"Software\Classes\AppID\{13B6B196-AD7B-4C7F-9BDC-B1CB2EE86552}";
        println!("AppID {{13B6B196…}} physical keys: {:?}", physical_keys(appid, &VIEWS[0..2], &hives).unwrap());
        let hkcr = RegKey::predef(winreg::enums::HKEY_CLASSES_ROOT);
        if let Ok(key) = hkcr.open_subkey_with_flags(r"Interface\{1A686E3A-D57E-4B5C-A0A1-68D9BAB64C82}", KEY_QUERY_VALUE) {
            println!("HKCR\\Interface\\{{1A686E3A…}} is {:?}", hives.locate(&kernel_name(&key).unwrap()));
        }
        let mut referencing = 0;
        for view in &VIEWS[0..2] {
            if let Ok(classes) = view.open(r"Software\Classes\CLSID", KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE) {
                for name in crate::registry_read::readable_keys(&classes) {
                    if classes.open_subkey_with_flags(&name, KEY_QUERY_VALUE).ok().and_then(|key| sys::string(&key, "AppID")).is_some_and(|id| id.eq_ignore_ascii_case("{13B6B196-AD7B-4C7F-9BDC-B1CB2EE86552}")) {
                        referencing += 1;
                        println!("CLSID {name} names that AppID");
                    }
                }
            }
        }
        println!("Classes naming AppID {{13B6B196…}}: {referencing}");
        let entries = super::super::scans::uninstall_entries();
        for (item, target) in vmware(&entries, false).into_iter().chain(brave(&entries)) {
            println!("== {} [{}] actions={:?} recommended={}", item.title, item.app.as_deref().unwrap_or(""), item.actions, item.recommended);
            println!("   {}", item.detail);
            if let Some(reason) = &item.review_reason {
                println!("   Kept: {reason}");
            }
            for line in &item.evidence {
                println!("   - {line}");
            }
            if let Target::AppLeftover { keys, proof, .. } = &target {
                println!("   proof now: {:?}", proof.verify(keys).err());
            }
        }
    }
}
