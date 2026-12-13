pub(super) mod files;
pub(super) mod guard;
pub(super) mod registry;
mod score;
mod scm;
mod reg_guard;
pub(super) mod system;
use super::cleanup::{self, Candidate};
use super::{inventory, inventory::Record, msi_metadata};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use score::{Level, Reason, Score};

/// Which kind of place a finding came from; the page groups by it, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Files,
    Cache,
    AppData,
    Registry,
    Services,
    Tasks,
    Firewall,
}

/// What ties the install folder to the app besides the folder's name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Proof {
    /// Nothing: the folder has to be named after the app.
    #[default]
    Name,
    /// The app's own uninstaller runs from it.
    Uninstaller,
    /// Windows Installer put the app's files in it.
    Installer,
    /// WinGet unpacked the app into it.
    Package,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub name: String,
    pub publisher: String,
    pub root: Option<PathBuf>,
    #[serde(default)]
    pub proof: Proof,
    pub executables: Vec<PathBuf>,
    pub msi_files: Vec<PathBuf>,
    pub msi_keys: Vec<String>,
    pub services: Vec<String>,
    pub tasks: Vec<String>,
    pub firewall: Vec<String>,
    pub store_family: Option<String>,
    /// The app's own entry in Windows' installed list (desktop apps only), so an
    /// entry its uninstaller left behind is found.
    #[serde(default)]
    pub entry: Option<inventory::Identity>,
    /// Where Windows Installer registered the product (per user or per machine),
    /// so its `HKCR` key paths are looked for in the matching `Software\Classes`.
    #[serde(default)]
    pub msi_scope: Option<inventory::Scope>,
    /// The app is the per-user Visual Studio Code entry, whose caches in
    /// `%APPDATA%Code` are its own (`rules::code_rule`; decided while the record is live).
    #[serde(default)]
    pub vscode_user: bool,
    /// A Steam game's shader cache, taken from its record before the uninstaller ran.
    #[serde(default)]
    pub steam_cache: Option<SteamCache>,
}

/// A Steam game's shader cache folder and the App ID it belongs to.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamCache {
    pub app_id: u32,
    pub folder: PathBuf,
}

const MAX_ROOT_EXECUTABLES: usize = 16;

impl Evidence {
    pub(super) fn data_identity(record: &Record) -> Evidence {
        Evidence {
            name: record.name.clone(),
            publisher: record.publisher.clone(),
            store_family: match &record.identity {
                inventory::Identity::Store { package } => store_family(package),
                _ => None,
            },
            ..Default::default()
        }
    }

    /// Gathers what ties leftovers to this app. Must run before the app's own
    /// uninstaller, which deletes most of this evidence.
    pub fn capture(record: &Record) -> Evidence {
        // One read of the system's services, drivers, tasks and firewall rules; when the
        // probe fails they stay empty, and the capture never fails.
        std::thread::scope(|scope| {
            let items = scope.spawn(system::read);
            let mut evidence = Self::capture_vetting(record, &files::Rules::real());
            evidence.attach_system(items.join().ok().as_ref());
            evidence
        })
    }

    /// Names the services, drivers, tasks and firewall rules that run the app's programs.
    fn attach_system(&mut self, items: Option<&system::SystemItems>) {
        if let Some(items) = items {
            (self.services, self.tasks, self.firewall) = system::references(self.root.as_deref(), &self.executables, items);
        }
    }

    /// `capture` with the folder tests given. An install folder that cannot be
    /// trusted (see `files::root_acceptable`) is not kept and contributes no executables.
    fn capture_vetting(record: &Record, rules: &files::Rules) -> Evidence {
        let places = guard::Places::of_this_pc();
        let product = record.msi.as_ref().and_then(|_| msi_metadata::Product::find(record));
        let msi_scope = product.as_ref().map(msi_metadata::Product::scope);
        let (msi_files, msi_keys) = product.map(|product| product.component_paths()).unwrap_or_default();
        let trusted = |(root, proof): &(PathBuf, Proof)| {
            files::root_trusted(root, &record.name, &record.publisher, *proof, &places, rules).is_some()
        };
        let (root, proof) =
            install_folders(record, &msi_files).into_iter().find(trusted).map_or((None, Proof::Name), |(root, proof)| (Some(root), proof));
        let mut executables: Vec<PathBuf> = Vec::new();
        // Launchers and installers are shared by many apps; they say nothing about this one.
        // U1: outside the install folder, neither do Windows' programs and hosts.
        let mut add = |path: PathBuf| {
            let inside = root.as_ref().is_some_and(|root| inventory::within(&path, root));
            if !is_shared_program(&path)
                && (inside || own_program(&path, &places))
                && !executables.iter().any(|known| inventory::same_path(known, &path))
            {
                executables.push(path);
            }
        };
        if let Some(icon) = &record.icon
            && is_exe(icon)
        {
            add(icon.clone());
        }
        if let Some((exe, args, launcher)) = inventory::desktop_command(record)
            && launcher.is_none()
            && !shared_uninstaller(record, &exe, &args)
        {
            add(exe);
        }
        if let Some(root) = &root {
            let mut found = Vec::new();
            executables_in(root, 0, &mut found);
            for path in found {
                add(path);
            }
        }
        let store_family = match &record.identity {
            inventory::Identity::Store { package } => store_family(package),
            _ => None,
        };
        Evidence {
            name: record.name.clone(),
            publisher: record.publisher.clone(),
            root,
            proof,
            executables,
            msi_files,
            msi_keys,
            // `capture` fills these from the running system (`attach_system`).
            services: Vec::new(),
            tasks: Vec::new(),
            firewall: Vec::new(),
            store_family,
            entry: matches!(record.identity, inventory::Identity::Desktop { .. }).then(|| record.identity.clone()),
            msi_scope,
            vscode_user: super::rules::code_rule(record, &[]),
            steam_cache: super::launchers::steam_id(record).and_then(|app_id| {
                super::launchers::steam_shader_cache(record).map(|folder| SteamCache { app_id, folder })
            }),
        }
    }

    /// What every scanner works from: the install folder only when it passes
    /// `files::vetted_root` (trusted, and neither another app's folder nor inside
    /// or holding one), and only the programs that are the app's: inside that
    /// folder, or elsewhere when outside Windows' own folders and not a host,
    /// launcher or helper many apps share (U1) — never one that sits in another
    /// installed app's folder or in an install folder that was refused.
    /// Filtering twice changes nothing.
    pub fn filtered(&self, others: &[Record], places: &guard::Places) -> Evidence {
        self.filtered_with(others, places, &files::Rules::real())
    }

    fn filtered_with(&self, others: &[Record], places: &guard::Places, rules: &files::Rules) -> Evidence {
        let claims = files::claimed_folders(others, places);
        self.filtered_claims(&claims, places, rules)
    }

    fn filtered_claims(&self, claims: &[super::cleanup::Claim], places: &guard::Places, rules: &files::Rules) -> Evidence {
        let root = files::vetted_root(self, claims, places, rules).map(|(root, _)| root);
        let in_another_app = |exe: &Path| super::cleanup::Claim::any_holds(claims, exe);
        let mut executables: Vec<PathBuf> = Vec::new();
        for exe in &self.executables {
            let inside = root.as_ref().is_some_and(|root| inventory::within(exe, root));
            let in_refused_root = root.is_none() && self.root.as_ref().is_some_and(|refused| inventory::within(exe, refused));
            if (inside || own_program(exe, places))
                && !in_refused_root
                && !in_another_app(exe)
                && !executables.iter().any(|known| inventory::same_path(known, exe))
            {
                executables.push(exe.clone());
            }
        }
        Evidence { root, executables, ..self.clone() }
    }
}

pub(super) fn registered_drivers(record: &Record, others: &[Record]) -> Result<Vec<system::DriverDetail>, String> {
    let places = guard::Places::of_this_pc();
    let evidence = Evidence::capture_vetting(record, &files::Rules::real()).filtered(others, &places);
    system::registered_drivers(&evidence, &places)
}

/// Every leftover of the app, rated: files and folders, Registry keys and values,
/// then services, drivers, scheduled tasks and firewall rules. Grouped in that
/// order, the surest first within each group; Bad findings are left out.
///
/// `others` are the installed apps **other than** the one being removed: the
/// subject's own record would claim its install folder, and everything in it
/// would read as still used by another app.
///
/// Every scanner works from `e.filtered(…)`, so a program that sits in another
/// app's folder or in a refused install folder ties nothing to this app. The
/// service, task and firewall names `Evidence::capture` recorded are never used
/// to remove anything: the system scan ties items to the app only by the
/// program they run now. When Windows cannot list its services and tasks, those
/// findings are left out and the rest is still returned.
pub fn scan(e: &Evidence, others: &[Record], observe: &dyn Fn(&Candidate)) -> Vec<Candidate> {
    let places = guard::Places::of_this_pc();
    scan_observed(e, others, &places, &files::Roots::of_this_pc(), &registry::RegRoots::of_this_pc(), || Some(system::read()), observe)
}

/// `scan` with the places and the system's items given (tests use fixtures).
#[cfg(test)]
fn scan_with(
    e: &Evidence,
    others: &[Record],
    places: &guard::Places,
    roots: &files::Roots,
    reg_roots: &registry::RegRoots,
    items: Option<&system::SystemItems>,
) -> Vec<Candidate> {
    scan_observed(e, others, places, roots, reg_roots, || items.cloned(), &|_| {})
}

fn scan_observed(
    evidence: &Evidence,
    others: &[Record],
    places: &guard::Places,
    roots: &files::Roots,
    reg_roots: &registry::RegRoots,
    system_items: impl FnOnce() -> Option<system::SystemItems> + Send,
    observe: &dyn Fn(&Candidate),
) -> Vec<Candidate> {
    // The disk, the Registry and Windows' own lists do not wait for each other.
    // What each finds is passed on from here, as `observe` stays on this thread.
    let (send, receive) = std::sync::mpsc::channel::<Candidate>();
    let found = std::thread::scope(|scope| {
        let (on_disk, in_registry, in_system) = (send.clone(), send.clone(), send);
        let files = scope.spawn(move || {
            let mut found = Vec::new();
            files::scan(evidence, others, roots, places, &mut found, &|c| drop(on_disk.send(c.clone())));
            found
        });
        let registry = scope.spawn(move || {
            let mut found = Vec::new();
            registry::scan_in(evidence, others, reg_roots, places, &mut found, &|c| drop(in_registry.send(c.clone())));
            found
        });
        let system = scope.spawn(move || {
            let mut found = Vec::new();
            if let Some(items) = system_items() {
                let e = evidence.filtered(others, places);
                system::scan_in(&e, &items, places, &mut found);
                found.iter().for_each(|c| drop(in_system.send(c.clone())));
            }
            found
        });
        receive.iter().for_each(|candidate| observe(&candidate));
        let mut found = Vec::new();
        for scanner in [files, registry, system] {
            match scanner.join() {
                Ok(part) => found.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        found
    });
    in_review_order(found)
}

/// One finding per target, grouped (`Group` order), the surest first in each
/// group; Bad findings are dropped.
fn in_review_order(found: Vec<Candidate>) -> Vec<Candidate> {
    let mut found = cleanup::prepare_preview(found);
    found.retain(|c| c.view.level > Level::Bad);
    // Stable, so equal findings keep the order the scanners gave them.
    found.sort_by(|a, b| a.view.group.cmp(&b.view.group).then(b.view.level.cmp(&a.view.level)));
    found
}

/// The longest value name Uninstall Apps reads (winreg, which other code
/// passes these names to, writes past a 2048-character buffer for longer ones).
const LONGEST_VALUE_NAME: u32 = 2047;
/// Room for any value name Windows allows (16,383 characters) and its NUL.
const NAME_BUFFER: usize = 16_384;
/// The data buffer a value is first read into; it grows to what Windows asks.
const FIRST_DATA_BYTES: usize = 4096;
/// The most data one value may hold to be read.
const MAX_VALUE_BYTES: usize = 64 << 20;

/// A key's values, read safely with `RegEnumValueW` itself (winreg's
/// `enum_values` overruns a fixed buffer for long names). A key whose longest
/// value name is over `LONGEST_VALUE_NAME` is refused; a value that is (one
/// added since), or whose data is over `MAX_VALUE_BYTES`, is an error item.
/// Every enumeration of values in Uninstall Apps goes through this (AB3, AC2).
pub(crate) fn safe_values(
    key: &winreg::RegKey,
) -> Result<impl Iterator<Item = std::io::Result<(String, winreg::RegValue<'static>)>> + '_, String> {
    let info = key.query_info().map_err(|e| format!("Could not read the Registry key: {e}"))?;
    if info.max_value_name_len > LONGEST_VALUE_NAME {
        return Err("The Registry key holds a value name too long to read safely.".into());
    }
    Ok(SafeValues::new(key))
}

/// `safe_values`' enumeration, one value at a time, into buffers it keeps.
struct SafeValues<'a> {
    key: &'a winreg::RegKey,
    index: u32,
    done: bool,
    /// Room for any value name Windows allows.
    name: Vec<u16>,
    /// Grows to the largest value read so far.
    data: Vec<u8>,
}

/// What reading one index of a key's values found.
enum Read {
    Value((String, winreg::RegValue<'static>)),
    /// Something wrong with this one value (its name, type or size): the next
    /// one may still be read.
    Problem(std::io::Error),
    /// Windows' own error for the key (deleted under the handle, access
    /// denied, an invalid handle): every later index would answer the same.
    Broken(std::io::Error),
    End,
}

impl<'a> SafeValues<'a> {
    fn new(key: &'a winreg::RegKey) -> Self {
        Self { key, index: 0, done: false, name: vec![0u16; NAME_BUFFER], data: vec![0u8; FIRST_DATA_BYTES] }
    }

    /// The value at `index`.
    fn read(&mut self, index: u32) -> Read {
        use std::io::{Error, ErrorKind};
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
        use windows_sys::Win32::System::Registry::RegEnumValueW;
        let problem = |text: &str| Read::Problem(Error::new(ErrorKind::InvalidData, text.to_string()));
        // A value that keeps growing while it is read is given up on.
        for _ in 0..8 {
            let mut name_len = self.name.len() as u32;
            let mut data_len = self.data.len() as u32;
            let mut kind = 0u32;
            // SAFETY: each length passed is the length of its buffer; the key handle is open.
            let status = unsafe {
                RegEnumValueW(
                    self.key.raw_handle() as _,
                    index,
                    self.name.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null(),
                    &mut kind,
                    self.data.as_mut_ptr(),
                    &mut data_len,
                )
            };
            match status {
                0 => {
                    if name_len > LONGEST_VALUE_NAME {
                        return problem("A value name is too long to read safely.");
                    }
                    let Ok(text) = std::ffi::OsString::from_wide(&self.name[..name_len as usize]).into_string() else {
                        return problem("A value name is not valid text.");
                    };
                    let Some(vtype) = reg_type(kind) else {
                        return problem("A value has a type Windows does not define.");
                    };
                    let bytes = self.data[..data_len as usize].to_vec();
                    return Read::Value((text, winreg::RegValue { bytes: bytes.into(), vtype }));
                }
                ERROR_NO_MORE_ITEMS => return Read::End,
                ERROR_MORE_DATA if data_len as usize > self.data.len() && data_len as usize <= MAX_VALUE_BYTES => {
                    self.data.resize(data_len as usize, 0);
                }
                ERROR_MORE_DATA => return problem("A value is too large to read."),
                error => return Read::Broken(Error::from_raw_os_error(error as i32)),
            }
        }
        problem("A value kept changing while it was read.")
    }
}

impl Iterator for SafeValues<'_> {
    type Item = std::io::Result<(String, winreg::RegValue<'static>)>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        match self.read(self.index) {
            Read::Value(value) => {
                self.index += 1;
                Some(Ok(value))
            }
            Read::Problem(e) => {
                self.index += 1;
                Some(Err(e))
            }
            Read::Broken(e) => {
                self.done = true;
                Some(Err(e))
            }
            Read::End => {
                self.done = true;
                None
            }
        }
    }
}

/// winreg's name for a value type Windows defines.
fn reg_type(kind: u32) -> Option<winreg::enums::RegType> {
    use winreg::enums::RegType::*;
    Some(match kind {
        0 => REG_NONE,
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        6 => REG_LINK,
        7 => REG_MULTI_SZ,
        8 => REG_RESOURCE_LIST,
        9 => REG_FULL_RESOURCE_DESCRIPTOR,
        10 => REG_RESOURCE_REQUIREMENTS_LIST,
        11 => REG_QWORD,
        _ => return None,
    })
}

/// The names of a key's subkeys, for the scanners. winreg answers Windows' own
/// error for every index there could be when the key is deleted while it is
/// read, as an uninstaller still at work does: four billion of them, so a scan
/// that skipped errors never ended. Here the first of those ends it; only a
/// name that is not valid text is skipped.
pub(crate) fn readable_keys(key: &winreg::RegKey) -> impl Iterator<Item = String> + '_ {
    key.enum_keys().map_while(|name| match name {
        Ok(name) => Some(Some(name)),
        Err(error) if not_text(&error) => Some(None),
        Err(_) => None,
    })
    .flatten()
}

/// winreg's answer for one subkey whose name is not valid text.
pub(crate) fn not_text(error: &std::io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_INVALID_DATA, ERROR_MORE_DATA};
    error.raw_os_error().is_some_and(|code| [ERROR_INVALID_DATA, ERROR_MORE_DATA].contains(&(code as u32)))
}

/// `safe_values` for the scanners (here, in the Cleaner's health scans and in
/// Debloat): nothing from a refused key, and the values that can be read from
/// any other.
pub(crate) fn readable_values(key: &winreg::RegKey) -> impl Iterator<Item = (String, winreg::RegValue<'static>)> + '_ {
    safe_values(key).into_iter().flatten().flatten()
}

/// Where the app can be installed, the surest first, each with what says so
/// besides its name. The registered folder comes first. Many apps register none
/// (NordPass, BlueStacks, FL Studio) and many MSI products neither (7-Zip,
/// Node.js): there it is where the app's own uninstaller runs, or where Windows
/// Installer put its files.
fn install_folders(record: &Record, msi_files: &[PathBuf]) -> Vec<(PathBuf, Proof)> {
    // A program Windows does not list is the folder it was found as.
    if let inventory::Identity::Folder { root, .. } = &record.identity {
        return vec![(root.clone(), Proof::Package)];
    }
    // Steam's library says which folder a game is in.
    if super::launchers::steam_id(record).is_some() {
        return super::cleanup::root(record).map(|folder| (folder, Proof::Package)).into_iter().collect();
    }
    let uninstaller = inventory::desktop_command(record)
        .filter(|(exe, args, launcher)| launcher.is_none() && !shared_uninstaller(record, exe, args))
        .and_then(|(exe, ..)| uninstaller_folder(&exe));
    let name = score::AppName::new(&record.name, &record.publisher);
    let installer = installer_folder(&name, msi_files);
    let mut found = Vec::new();
    if let Some(registered) = super::cleanup::root(record) {
        let from_winget = inventory::winget_portable_product(record)
            .is_some_and(|product| registered.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&product)));
        let proof = match registered_proof(&registered, uninstaller.as_deref(), installer.as_deref(), msi_files) {
            Proof::Name if from_winget => Proof::Package,
            proof => proof,
        };
        found.push((registered, proof));
    }
    found.extend(uninstaller.map(|folder| (folder, Proof::Uninstaller)));
    found.extend(installer.map(|folder| (folder, Proof::Installer)));
    // Registered as its publisher's folder (`Epic Games`): the app's is inside it.
    if let Some((registered, _)) = found.first()
        && files::publisher_folders(&record.publisher)
            .contains(&normalized_folder(registered))
    {
        let own = std::fs::read_dir(registered).into_iter().flatten().flatten().find(|entry| {
            entry.file_type().is_ok_and(|kind| kind.is_dir())
                && name.find(&entry.file_name().to_string_lossy()).and_then(|found| found.here(true)).is_some_and(score::NameMatch::is_sure)
        });
        found.extend(own.map(|entry| (entry.path(), Proof::Name)));
    }
    found
}

/// What ties the folder an app registered to it. An uninstaller further in can be
/// one of several in a vendor's folder, so only one right there proves it whole.
fn registered_proof(registered: &Path, uninstaller: Option<&Path>, installer: Option<&Path>, msi_files: &[PathBuf]) -> Proof {
    let holds = |folder: Option<&Path>| folder.is_some_and(|folder| inventory::within(folder, registered));
    if uninstaller.is_some_and(|folder| inventory::same_path(folder, registered)) {
        Proof::Uninstaller
    } else if holds(uninstaller) || holds(installer) || mostly_inside(msi_files, registered) {
        Proof::Installer
    } else {
        Proof::Name
    }
}

/// Whether a folder holds at least half of what an installer put on disk.
fn mostly_inside(files: &[PathBuf], folder: &Path) -> bool {
    !files.is_empty() && files.iter().filter(|file| inventory::within(file, folder)).count() * 2 >= files.len()
}

fn normalized_folder(path: &Path) -> String {
    path.file_name().map(|name| score::normalize(&name.to_string_lossy(), "").replace(' ', "")).unwrap_or_default()
}

/// The folder an app's own uninstaller is in, judged by the program's name: one
/// an installer writes for that app. Setup programs and launchers say nothing.
fn uninstaller_folder(exe: &Path) -> Option<PathBuf> {
    let stem = exe.file_stem()?.to_string_lossy().to_lowercase();
    let written_for_it = stem.starts_with("unins") || stem.contains("uninstall");
    (written_for_it && stem != "owuninstaller" && !is_shared_program(exe)).then(|| exe.parent().map(Path::to_path_buf)).flatten()
}

/// The folder that holds what an MSI product put under Program Files or
/// AppData: the deepest one common to nearly all of it.
fn installer_folder(name: &score::AppName, msi_files: &[PathBuf]) -> Option<PathBuf> {
    let folders: Vec<&Path> = msi_files.iter().filter_map(|file| file.parent()).filter(|folder| inventory::is_program_root(folder)).collect();
    // The app's files can share a few places with others: what counts is the one
    // folder below Program Files that has most of them.
    let top = |folder: &Path| -> Option<PathBuf> { folder.ancestors().filter(|a| inventory::is_program_root(a)).last().map(Path::to_path_buf) };
    let mut groups: Vec<(PathBuf, Vec<&Path>)> = Vec::new();
    for folder in &folders {
        let top = top(folder)?;
        match groups.iter_mut().find(|(known, _)| inventory::same_path(known, &top)) {
            Some((_, inside)) => inside.push(folder),
            None => groups.push((top, vec![folder])),
        }
    }
    let (_, inside) = groups.into_iter().max_by_key(|(_, inside)| inside.len())?;
    if inside.len() * 5 < folders.len() * 4 {
        return None;
    }
    let mut common = inside[0].to_path_buf();
    while !inside.iter().all(|folder| inventory::within(folder, &common)) {
        common = common.parent()?.to_path_buf();
    }
    // A vendor's folder holds its apps (`Elgato\StreamDeck`) and no file of its own:
    // then it is the one inside that has this app's files.
    let is_named = |folder: &Path| {
        folder.file_name().is_some_and(|leaf| name.find(&leaf.to_string_lossy()).is_some_and(score::NameMatch::is_sure))
    };
    while !is_named(&common) {
        let entries: Vec<_> = std::fs::read_dir(&common).into_iter().flatten().flatten().collect();
        let (folders, files): (Vec<_>, Vec<_>) =
            entries.into_iter().partition(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        let mine = |child: &Path| inside.iter().filter(|folder| inventory::within(folder, child)).count();
        if !files.is_empty() || folders.is_empty() {
            break;
        }
        match folders.iter().map(|entry| entry.path()).find(|child| mine(child) * 5 >= inside.len() * 4) {
            Some(child) => common = child,
            // Others' folders beside this app's: no one folder is its own.
            None if folders.iter().any(|entry| mine(&entry.path()) == 0) => return None,
            None => break,
        }
    }
    inventory::is_program_root(&common).then_some(common)
}

/// V2: an uninstaller a launcher adapter recognizes for this record (Adobe's HDBox,
/// Overwolf's, Riot's client, Visual Studio's installer, an InstallShield cache,
/// MSYS2's) serves many apps, so it is never the app's own program.
fn shared_uninstaller(record: &Record, exe: &Path, args: &[std::ffi::OsString]) -> bool {
    use super::launchers;
    let Ok(resolved) = inventory::plain_path(exe) else { return false };
    launchers::adobe_command(record, &resolved, args)
        || launchers::overwolf_command(record, &resolved, args)
        || launchers::riot_command(record, &resolved, args)
        || launchers::visual_studio_command(record, &resolved, args)
        || launchers::installshield_command(record, &resolved, args)
        || launchers::msys2_command(record, &resolved, args)
}

/// Command hosts and system hosts: they run other apps' work, so naming one says
/// nothing about which app it was for.
const HOSTS: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "explorer.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
    "rundll32.exe",
    "regsvr32.exe",
    "conhost.exe",
    "msiexec.exe",
    "dllhost.exe",
    "svchost.exe",
];

/// U1: a program outside the install folder can be the app's only when it is
/// outside Windows' own folders (the deny list's refusal set, as written and as
/// resolved, no 8.3 names) and is not a host, a shared launcher or a generic helper.
fn own_program(path: &Path, places: &guard::Places) -> bool {
    let name = path.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    !HOSTS.contains(&name.as_str())
        && !is_shared_program(path)
        && !generic_helper(&name)
        && reg_guard::file_is_not_windows(path, places)
}

/// Helper programs many apps ship under the same name: a trace found by such a
/// name alone (a crash dump, a Prefetch file, a list entry) says nothing about
/// which app it belongs to. A match on the full path still counts.
pub(super) fn generic_helper(file_name: &str) -> bool {
    const NAMES: &[&str] = &[
        "update.exe",
        "updater.exe",
        "uninstall.exe",
        "uninst.exe",
        // V2: Adobe's HDBox and Overwolf's shared uninstallers.
        "uninstaller.exe",
        "owuninstaller.exe",
        "setup.exe",
        "install.exe",
        "installer.exe",
        "launcher.exe",
        "helper.exe",
        "crashpad_handler.exe",
        "crashreporter.exe",
        "squirrel.exe",
    ];
    let name = file_name.to_lowercase();
    NAMES.contains(&name.as_str())
        || name
            .strip_prefix("unins")
            .and_then(|rest| rest.strip_suffix(".exe"))
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// Programs many apps share: game-store clients, and the system's installer hosts.
fn is_shared_program(path: &Path) -> bool {
    const SHARED: &[&str] = &[
        "steam.exe",
        "riotclientservices.exe",
        "epicgameslauncher.exe",
        "galaxyclient.exe",
        "upc.exe",
        "eadesktop.exe",
        "battle.net.exe",
        "msiexec.exe",
        "rundll32.exe",
    ];
    path.file_name().is_some_and(|name| SHARED.contains(&name.to_string_lossy().to_lowercase().as_str()))
}

fn is_exe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

/// Up to 16 `.exe` files at depth <= 2 below `dir`, files before sub-folders.
fn executables_in(dir: &Path, depth: u32, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut folders = Vec::new();
    for entry in entries.flatten() {
        if found.len() >= MAX_ROOT_EXECUTABLES {
            return;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_file() && is_exe(&path) {
            found.push(path);
        } else if kind.is_dir() && depth < 2 {
            folders.push(path);
        }
    }
    folders.sort();
    for folder in folders {
        if found.len() >= MAX_ROOT_EXECUTABLES {
            return;
        }
        executables_in(&folder, depth + 1, found);
    }
}

/// `Name_1.0.0.0_x64__publisherid` -> `Name_publisherid`.
fn store_family(full_name: &str) -> Option<String> {
    let (name, _) = full_name.split_once('_')?;
    let (_, publisher) = full_name.rsplit_once("__")?;
    (!name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

/// A temp folder path with no 8.3 components (the guard refuses those), for fixtures.
#[cfg(test)]
pub(super) fn long_temp_dir() -> PathBuf {
    let temp = std::env::temp_dir();
    let long = std::fs::canonicalize(&temp).unwrap_or(temp);
    let text = long.to_string_lossy();
    PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text).to_string())
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    use crate::uninstall::cleanup::Target;
    use crate::uninstall::inventory::{Identity, Scope, View};

    fn finding(label: &str, group: Group, reasons: Vec<Reason>) -> Candidate {
        let target = Target::Task { path: format!(r"\{label}") };
        Candidate::scored(label.into(), String::new(), group, &Score { reasons }, Some(target), None, false)
    }

    #[test]
    fn findings_are_grouped_surest_first_and_bad_ones_are_dropped() {
        let found = in_review_order(vec![
            finding("registry-good", Group::Registry, vec![Reason::Exact]),
            // The same target twice is one finding.
            finding("registry-good", Group::Registry, vec![Reason::Exact]),
            finding("files-questionable", Group::Files, vec![Reason::Close, Reason::Dodgy]),
            finding("firewall-very-good", Group::Firewall, vec![Reason::Explicit]),
            finding("files-bad", Group::Files, vec![Reason::Dodgy]),
            finding("files-very-good", Group::Files, vec![Reason::Explicit]),
            finding("services-good", Group::Services, vec![Reason::Exact]),
            finding("registry-very-good", Group::Registry, vec![Reason::Explicit]),
        ]);
        let labels: Vec<&str> = found.iter().map(|c| c.view.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "files-very-good",
                "files-questionable",
                "registry-very-good",
                "registry-good",
                "services-good",
                "firewall-very-good"
            ]
        );
    }

    /// Removes the fixture Registry key, whatever the test did.
    struct Key(String);
    impl Drop for Key {
        fn drop(&mut self) {
            let _ = Scope::User.key().delete_subkey_all(&self.0);
        }
    }

    /// Removes the fixture folder, whatever the test did.
    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // AB3
    #[test]
    fn a_value_name_too_long_for_winreg_is_never_enumerated() {
        let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let _key = Key(path.clone());
        let (open, _) = Scope::User.key().create_subkey(&path).unwrap();
        open.set_value("n".repeat(2047), &"fits").unwrap();
        assert_eq!(safe_values(&open).unwrap().count(), 1);
        assert_eq!(readable_values(&open).count(), 1);
        open.set_value("n".repeat(2048), &"too long").unwrap();
        assert!(safe_values(&open).is_err());
        assert_eq!(readable_values(&open).count(), 0);
        // A long name added after the key was measured is an error item, read
        // into a buffer that holds any name, never past one; the next value is
        // still read.
        let read: Vec<_> = SafeValues::new(&open).collect();
        assert_eq!(read.len(), 2);
        assert_eq!(read.iter().filter(|value| value.is_err()).count(), 1);
    }

    // AD1: a key deleted through another handle while its values are read
    // answers every index with the same error; the enumeration ends there.
    #[test]
    fn an_enumeration_ends_when_its_key_is_deleted_under_it() {
        let (sender, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
            let _key = Key(path.clone());
            let (open, _) = Scope::User.key().create_subkey(&path).unwrap();
            open.set_value("A", &"1").unwrap();
            open.set_value("B", &"2").unwrap();
            let values = readable_values(&open);
            // Deleted through another handle; `open` stays open.
            Scope::User.key().delete_subkey_all(&path).unwrap();
            let _ = sender.send(values.count());
        });
        let count = answer
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the enumeration of a deleted key never ended");
        assert_eq!(count, 0);
    }

    // AC2
    #[test]
    fn data_larger_than_the_first_buffer_is_read_whole() {
        let path = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4().simple());
        let _key = Key(path.clone());
        let (open, _) = Scope::User.key().create_subkey(&path).unwrap();
        let bytes: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let big = winreg::RegValue { bytes: bytes.clone().into(), vtype: winreg::enums::RegType::REG_BINARY };
        open.set_raw_value("Big", &big).unwrap();
        open.set_value("Small", &"x").unwrap();
        let mut read: Vec<_> = safe_values(&open).unwrap().map(Result::unwrap).collect();
        read.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].0, "Big");
        assert_eq!(read[0].1.vtype, winreg::enums::RegType::REG_BINARY);
        assert_eq!(read[0].1.bytes.as_ref(), bytes.as_slice());
        assert_eq!(read[1].0, "Small");
    }

    // One scan runs the file, Registry and system scanners on the filtered evidence.
    #[test]
    fn a_scan_runs_every_scanner_on_the_filtered_evidence() {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let base = long_temp_dir().join(format!("myle-scan-{id}"));
        let _folder = Folder(base.clone());
        std::fs::create_dir_all(base.join("Wandqx")).unwrap();
        std::fs::write(base.join("Wandqx").join("settings.ini"), b"x").unwrap();
        let software = format!(r"Software\MYLE-test-{id}");
        let _key = Key(software.clone());
        Scope::User.key().create_subkey(format!(r"{software}\Wandqx")).unwrap();
        let other = Record {
            identity: Identity::Desktop { scope: Scope::User, view: View::Registry64, key: "Other".into() },
            name: "Other Tool".into(),
            publisher: "Elsewhere".into(),
            version: "1.0".into(),
            location: Some(base.join("Other")),
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let e = Evidence {
            name: "Wandqx".into(),
            publisher: "Acme".into(),
            executables: vec![base.join("Wandqx").join("wandqx.exe"), base.join("Other").join("other.exe")],
            ..Default::default()
        };
        let image = |path: PathBuf| path.to_string_lossy().into_owned();
        let items = system::SystemItems {
            services: vec![
                ("WandqxSvc".into(), image(base.join("Wandqx").join("wandqx.exe")), false),
                // Runs a program in another installed app's folder: never the app's.
                ("OtherSvc".into(), image(base.join("Other").join("other.exe")), false),
            ],
            ..Default::default()
        };
        let places = guard::Places::of_this_pc();
        let roots = files::Roots { data: vec![base.clone()], ..Default::default() };
        let reg_roots = registry::RegRoots { software: vec![(Scope::User, View::Registry64, software.clone())] };
        let found = scan_with(&e, std::slice::from_ref(&other), &places, &roots, &reg_roots, Some(&items));
        let without_system = scan_with(&e, std::slice::from_ref(&other), &places, &roots, &reg_roots, None);
        let shown: Vec<(Group, &str)> = found.iter().map(|c| (c.view.group, c.view.label.as_str())).collect();
        let at = |group: Group, label: &str| shown.iter().position(|(g, l)| *g == group && l.contains(label));
        let folder = at(Group::Files, "Wandqx").unwrap_or_else(|| panic!("{shown:?}"));
        let key = at(Group::Registry, "Wandqx").unwrap_or_else(|| panic!("{shown:?}"));
        let service = at(Group::Services, "WandqxSvc").unwrap_or_else(|| panic!("{shown:?}"));
        assert!(folder < key && key < service, "{shown:?}");
        assert_eq!(at(Group::Services, "OtherSvc"), None, "{shown:?}");
        // When Windows cannot list its services, the other findings still come back.
        assert!(without_system.iter().all(|c| c.view.group != Group::Services));
        assert!(without_system.iter().any(|c| c.view.group == Group::Files));
        assert!(without_system.iter().any(|c| c.view.group == Group::Registry));
    }
}

#[cfg(test)]
mod evidence_tests {
    use super::*;
    use crate::uninstall::inventory::{Identity, Scope, View};

    fn record(location: PathBuf) -> Record {
        Record {
            identity: Identity::Desktop {
                scope: Scope::User,
                view: View::Registry64,
                key: "Fixture".into(),
            },
            name: "Fixture".into(),
            publisher: "Maker".into(),
            version: "1.0".into(),
            location: Some(location),
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        }
    }

    #[test]
    fn capture_lists_executables_in_the_install_folder() {
        let root = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("app.exe"), b"x").unwrap();
        std::fs::write(root.join("sub").join("tool.exe"), b"x").unwrap();
        std::fs::write(root.join("readme.txt"), b"x").unwrap();
        let evidence = Evidence::capture_vetting(&record(root.clone()), &files::Rules::new(&|_| true, &|_| false));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(evidence.root.as_deref(), Some(root.as_path()));
        assert_eq!(evidence.name, "Fixture");
        assert_eq!(evidence.publisher, "Maker");
        let names: Vec<String> = evidence
            .executables
            .iter()
            .filter_map(|p| p.file_name()?.to_str().map(str::to_lowercase))
            .collect();
        assert!(names.contains(&"app.exe".into()), "{names:?}");
        assert!(names.contains(&"tool.exe".into()), "{names:?}");
        assert!(!names.contains(&"readme.txt".into()));
    }

    // S2
    #[test]
    fn an_install_folder_that_is_not_an_app_folder_is_not_trusted() {
        let root = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app.exe"), b"x").unwrap();
        let evidence = Evidence::capture_vetting(&record(root.clone()), &files::Rules::real());
        std::fs::remove_dir_all(&root).unwrap();
        // A temp folder is not an app folder, so neither it nor its programs count.
        assert_eq!(evidence.root, None);
        assert!(evidence.executables.is_empty());
    }

    // S8
    #[test]
    fn an_install_folder_named_after_the_app_is_kept_wherever_it_is() {
        let base = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        let root = base.join("Fixture");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app.exe"), b"x").unwrap();
        // A temp folder is under Users, which name-only trust excludes; lift that here.
        let evidence = Evidence::capture_vetting(&record(root.clone()), &files::Rules::new(&|_| false, &|_| false));
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(evidence.root.as_deref(), Some(root.as_path()));
        assert!(!evidence.executables.is_empty());
    }

    /// `X:\Users\…` on any drive.
    fn under_users(path: &Path) -> bool {
        let mut names = path.components().filter_map(|c| match c {
            std::path::Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        });
        names.next().as_deref() == Some("users")
    }

    // T2: the real rules refuse it, because a folder in the profile is not vouched for by name
    #[test]
    fn a_folder_in_the_profile_is_not_trusted_by_its_name() {
        // K4: only meaningful where the temp folder is in a profile (not on runners with TEMP elsewhere).
        if !under_users(&long_temp_dir()) {
            return;
        }
        let base = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        let root = base.join("Fixture");
        std::fs::create_dir_all(&root).unwrap();
        let evidence = Evidence::capture_vetting(&record(root.clone()), &files::Rules::real());
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(evidence.root, None);
    }

    // T1
    #[test]
    fn game_store_clients_and_installer_hosts_are_never_evidence() {
        let base = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        let root = base.join("Fixture");
        std::fs::create_dir_all(&root).unwrap();
        for name in ["app.exe", "steam.exe", "RiotClientServices.exe", "msiexec.exe"] {
            std::fs::write(root.join(name), b"x").unwrap();
        }
        let mut with_icon = record(root.clone());
        with_icon.icon = Some(root.join("Steam.exe"));
        let evidence = Evidence::capture_vetting(&with_icon, &files::Rules::new(&|_| true, &|_| false));
        std::fs::remove_dir_all(&base).unwrap();
        let names: Vec<String> = evidence
            .executables
            .iter()
            .filter_map(|p| p.file_name()?.to_str().map(str::to_lowercase))
            .collect();
        assert_eq!(names, vec!["app.exe".to_string()], "{names:?}");
    }

    #[test]
    fn under_users_reads_the_first_folder_on_any_drive() {
        assert!(under_users(Path::new(r"D:\Users\Someone\AppData\Local\Temp")));
        assert!(!under_users(Path::new(r"D:\a\_temp")));
        assert!(!under_users(Path::new(r"C:\Windows\Users")));
    }

    fn desktop(name: &str, publisher: &str, location: &Path) -> Record {
        Record { name: name.into(), publisher: publisher.into(), ..record(location.to_path_buf()) }
    }

    // K2
    #[test]
    fn filtered_evidence_keeps_only_what_the_vetted_folder_and_the_other_apps_allow() {
        let base = long_temp_dir().join(format!("myle-filtered-{}", uuid::Uuid::new_v4()));
        let root = base.join("Wand");
        let steam = base.join("Steam");
        let places = guard::Places { windows: vec![PathBuf::from(r"C:\Windows")], ..Default::default() };
        let yes = files::Rules::new(&|_| true, &|_| false);
        let e = Evidence {
            name: "Wand".into(),
            publisher: "Acme".into(),
            root: Some(root.clone()),
            executables: vec![root.join("wand.exe"), steam.join("overlay.exe"), base.join("elsewhere").join("tool.exe")],
            msi_keys: vec![r"02:\Software\Acme\Wand\".into()],
            ..Default::default()
        };
        let others = [desktop("Steam", "Valve", &steam)];
        let kept = e.filtered_with(&others, &places, &yes);
        assert_eq!(kept.root.as_deref(), Some(root.as_path()));
        assert_eq!(kept.executables, vec![root.join("wand.exe"), base.join("elsewhere").join("tool.exe")]);
        assert_eq!(kept.msi_keys, e.msi_keys, "everything else is carried over");
        // Twice gives the same.
        let again = kept.filtered_with(&others, &places, &yes);
        assert_eq!(again.root, kept.root);
        assert_eq!(again.executables, kept.executables);
        // A refused install folder goes, and with it every program inside it.
        let inside_another = [desktop("Wand Suite", "Acme", &root.join("suite"))];
        let refused = e.filtered_with(&inside_another, &places, &yes);
        assert_eq!(refused.root, None);
        assert_eq!(refused.executables, vec![steam.join("overlay.exe"), base.join("elsewhere").join("tool.exe")]);
    }

    // U1 (G1)
    #[test]
    fn windows_programs_hosts_and_shared_helpers_are_the_apps_only_inside_its_folder() {
        let base = long_temp_dir().join(format!("myle-own-{}", uuid::Uuid::new_v4()));
        let root = base.join("Wand");
        let places = guard::Places { windows: vec![PathBuf::from(r"C:\Windows")], ..Default::default() };
        let yes = files::Rules::new(&|_| true, &|_| false);
        let outside = [
            PathBuf::from(r"C:\Windows\System32\mstsc.exe"),
            PathBuf::from(r"C:\Windows\System32\cmd.exe"),
            PathBuf::from(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            PathBuf::from(r"C:\Program Files\Windows Defender\MpCmdRun.exe"),
            PathBuf::from(r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe"),
            PathBuf::from(r"C:\PROGRA~1\Wand\wand.exe"),
            base.join("Tools").join("mshta.exe"),
            base.join("Tools").join("Update.exe"),
            base.join("Tools").join("unins000.exe"),
            base.join("Tools").join("EpicGamesLauncher.exe"),
        ];
        let kept = [root.join("cmd.exe"), root.join("Update.exe"), base.join("Tools").join("wandtool.exe")];
        let e = Evidence {
            name: "Wand".into(),
            publisher: "Acme".into(),
            root: Some(root.clone()),
            executables: outside.iter().chain(&kept).cloned().collect(),
            ..Default::default()
        };
        assert_eq!(e.filtered_with(&[], &places, &yes).executables, kept.to_vec());
        // And `capture` never takes a Windows program as the app's display icon.
        let mut fixture = record(root.clone());
        fixture.icon = Some(PathBuf::from(r"C:\Windows\System32\mstsc.exe"));
        assert!(Evidence::capture_vetting(&fixture, &yes).executables.is_empty());
        fixture.icon = Some(root.join("wand.exe"));
        assert_eq!(Evidence::capture_vetting(&fixture, &yes).executables, vec![root.join("wand.exe")]);
    }

    /// Photoshop as Creative Cloud registers it: its uninstaller is Adobe's shared HDBox.
    fn adobe_photoshop(hdbox: &Path) -> Record {
        let root = PathBuf::from(r"C:\Program Files\Adobe\Adobe Photoshop 2024");
        Record {
            identity: inventory::Identity::Desktop {
                scope: inventory::Scope::Machine,
                view: inventory::View::Registry32,
                key: format!(r"{}\PHSP_27_11", inventory::UNINSTALL),
            },
            name: "Adobe Photoshop 2024".into(),
            publisher: "Adobe Inc.".into(),
            version: "27.11".into(),
            icon: Some(root.join("Photoshop.exe")),
            command: Some(format!(
                r#""{}" --uninstall=1 --sapCode=PHSP --productVersion=27.11 --productPlatform=win64 --productAdobeCode={{PHSP-27.11-64-ADBEADBEADBEADBEADBEAD}} --productName="Photoshop" --mode=2"#,
                hdbox.display()
            )),
            ..record(root)
        }
    }

    #[test]
    fn the_install_folder_is_where_the_uninstaller_or_the_installer_put_it() {
        let folder = |exe: &str| uninstaller_folder(Path::new(exe)).map(|path| path.display().to_string());
        assert_eq!(folder(r"C:\Program Files\Git\unins000.exe").as_deref(), Some(r"C:\Program Files\Git"));
        assert_eq!(folder(r"C:\P\nordpass\Uninstall NordPass.exe").as_deref(), Some(r"C:\P\nordpass"));
        assert_eq!(folder(r"C:\P\BlueStacks_nxt\BlueStacksUninstaller.exe").as_deref(), Some(r"C:\P\BlueStacks_nxt"));
        // They serve other apps, or are not an uninstaller at all.
        for exe in [r"C:\P\Overwolf\OWUninstaller.exe", r"C:\Steam\steam.exe", r"C:\P\App\setup.exe", r"C:\P\App\app.exe"] {
            assert_eq!(folder(exe), None, "{exe}");
        }

        let files = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
        let app = score::AppName::new("App", "");
        let found = |paths: &[&str]| installer_folder(&app, &files(paths)).map(|path| path.display().to_string());
        assert_eq!(found(&[r"C:\Program Files\7-Zip\7z.exe", r"C:\Program Files\7-Zip\Lang\el.txt"]).as_deref(), Some(r"C:\Program Files\7-Zip"));
        // Deeper than the publisher's folder when everything is in one of its apps.
        assert_eq!(
            found(&[r"C:\Program Files\Epic Games\Launcher\Engine\a.dll", r"C:\Program Files\Epic Games\Launcher\Portal\b.exe"]).as_deref(),
            Some(r"C:\Program Files\Epic Games\Launcher")
        );
        // A file or two elsewhere do not hide it; an even split says nothing.
        let mut mostly: Vec<String> = (0..8).map(|n| format!(r"C:\Program Files\App\f{n}.dll")).collect();
        mostly.extend([r"C:\Program Files\Other\x.dll".into(), r"C:\Windows\System32\y.dll".into()]);
        assert_eq!(found(&mostly.iter().map(String::as_str).collect::<Vec<_>>()).as_deref(), Some(r"C:\Program Files\App"));
        assert_eq!(found(&[r"C:\Program Files\One\a.dll", r"C:\Program Files\Two\b.dll"]), None);
        assert_eq!(found(&[r"C:\Windows\System32\a.dll"]), None);
    }

    #[test]
    fn only_an_uninstaller_in_the_registered_folder_itself_proves_it_whole() {
        let vendor = Path::new(r"C:\Program Files\Elgato");
        let proof = |uninstaller: Option<&str>, files: &[&str]| {
            let files: Vec<PathBuf> = files.iter().map(|file| vendor.join(file)).collect();
            registered_proof(vendor, uninstaller.map(|folder| vendor.join(folder)).as_deref(), None, &files)
        };
        assert_eq!(proof(Some(""), &[]), Proof::Uninstaller);
        // One of several in there, or only files an installer put there.
        assert_eq!(proof(Some("StreamDeck"), &[]), Proof::Installer);
        assert_eq!(proof(None, &["a.dll", r"x\b.dll", r"..\Other\c.dll"]), Proof::Installer);
        assert_eq!(proof(None, &["a.dll", r"C:\Windows\b.dll", r"C:\Windows\c.dll"]), Proof::Name);
        assert_eq!(proof(None, &[]), Proof::Name);
    }

    #[test]
    fn a_publishers_folder_leads_to_the_apps_own() {
        let tmp = long_temp_dir().join(format!("myle-vendor-{}", uuid::Uuid::new_v4()));
        let vendor = tmp.join("Epic Games");
        for app in ["Launcher", "GameInputRedist"] {
            std::fs::create_dir_all(vendor.join(app)).unwrap();
        }
        let mut record = Record { name: "Epic Games Launcher".into(), publisher: "Epic Games, Inc.".into(), ..record(vendor.clone()) };
        let folders = install_folders(&record, &[]);
        record.publisher = "Someone Else".into();
        let not_its_publisher = install_folders(&record, &[]);
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(folders, [(vendor.clone(), Proof::Name), (vendor.join("Launcher"), Proof::Name)]);
        assert_eq!(not_its_publisher, [(vendor, Proof::Name)]);
    }

    #[test]
    fn the_installers_folder_is_the_apps_and_not_its_vendors() {
        // Anywhere but Program Files and AppData the folder rules refuse it.
        let Some(local) = crate::storage::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_UserProgramFiles) else { return };
        let vendor = local.join(format!("myle-test-{}", uuid::Uuid::new_v4()));
        let deck = vendor.join("StreamDeck");
        std::fs::create_dir_all(deck.join("plugins")).unwrap();
        let name = score::AppName::new("Elgato Stream Deck", "Corsair");
        let files = [deck.join("a.exe"), deck.join(r"plugins\b.dll"), deck.join(r"plugins\c.dll"), deck.join("d.dll"), deck.join("e.dll"), vendor.join("StreamDeck")];
        let alone = installer_folder(&name, &files);
        std::fs::create_dir_all(vendor.join("WaveLink")).unwrap();
        let beside_another = installer_folder(&name, &files);
        let _ = std::fs::remove_dir_all(&vendor);
        assert_eq!(alone.as_deref(), Some(deck.as_path()));
        assert_eq!(beside_another.as_deref(), Some(deck.as_path()));
    }

    // V2
    #[test]
    fn shared_uninstallers_are_never_the_apps_own_program() {
        use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFilesCommonX86;
        let hdbox = crate::storage::known_folder(&FOLDERID_ProgramFilesCommonX86)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)\Common Files"))
            .join(r"Adobe\Adobe Desktop Common\HDBox\Uninstaller.exe");
        let overwolf = PathBuf::from(r"C:\Program Files (x86)\Overwolf\OWUninstaller.exe");
        let photoshop = adobe_photoshop(&hdbox);
        let root = photoshop.location.clone().unwrap();
        // The production filter drops both shared uninstallers by name, wherever they are found.
        let e = Evidence {
            name: photoshop.name.clone(),
            publisher: photoshop.publisher.clone(),
            root: Some(root.clone()),
            executables: vec![root.join("Photoshop.exe"), hdbox.clone(), overwolf],
            ..Default::default()
        };
        assert_eq!(e.filtered(&[], &guard::Places::of_this_pc()).executables, vec![root.join("Photoshop.exe")]);
        // Where Creative Cloud is installed, the Adobe adapter recognizes the record's uninstaller,
        // so `capture` never takes it, whatever its name.
        if hdbox.is_file() {
            let (exe, args, launcher) = inventory::desktop_command(&photoshop).expect("the adapter accepts the HDBox command");
            assert!(launcher.is_none());
            assert!(shared_uninstaller(&photoshop, &exe, &args));
            let captured = Evidence::capture_vetting(&photoshop, &files::Rules::real());
            assert!(!captured.executables.iter().any(|p| inventory::same_path(p, &hdbox)), "{:?}", captured.executables);
        }
        // A record no adapter knows keeps its own uninstaller.
        let mut plain = photoshop.clone();
        plain.identity = inventory::Identity::Desktop { scope: inventory::Scope::User, view: inventory::View::Registry64, key: "Plain".into() };
        assert!(!shared_uninstaller(&plain, &hdbox, &[]));
    }

    // K3
    #[test]
    fn generic_helper_names_are_recognised() {
        for name in [
            "Update.exe", "UPDATER.EXE", "unins000.exe", "unins12.exe", "uninstall.exe", "uninst.exe", "setup.exe",
            "install.exe", "installer.exe", "launcher.exe", "helper.exe", "crashpad_handler.exe", "CrashReporter.exe",
            "Squirrel.exe", "Uninstaller.exe", "OWUninstaller.exe",
        ] {
            assert!(generic_helper(name), "{name}");
        }
        for name in ["wand.exe", "unins.exe", "uninsx.exe", "updates.exe", "setup.dll", "wand-update.exe"] {
            assert!(!generic_helper(name), "{name}");
        }
    }

    #[test]
    fn capture_records_a_desktop_apps_own_entry() {
        let fixture = record(PathBuf::from(r"C:\Program Files\Fixture"));
        let evidence = Evidence::capture_vetting(&fixture, &files::Rules::new(&|_| false, &|_| true));
        assert_eq!(evidence.entry, Some(fixture.identity.clone()));
        let store = Record { identity: inventory::Identity::Store { package: "P_1.0_x64__abc".into() }, ..fixture };
        assert_eq!(Evidence::capture_vetting(&store, &files::Rules::new(&|_| false, &|_| true)).entry, None);
    }

    #[test]
    fn capture_names_the_system_items_that_run_the_apps_programs() {
        let base = long_temp_dir().join(format!("myle-evidence-{}", uuid::Uuid::new_v4()));
        let root = base.join("Fixture");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("app.exe"), b"x").unwrap();
        let mut evidence = Evidence::capture_vetting(&record(root.clone()), &files::Rules::new(&|_| true, &|_| false));
        std::fs::remove_dir_all(&base).unwrap();
        let items = system::SystemItems {
            services: vec![
                ("FixtureSvc".into(), root.join("app.exe").to_string_lossy().into_owned(), false),
                ("OtherSvc".into(), r"C:\Program Files\Other\other.exe".into(), false),
            ],
            tasks: vec![(r"\Fixture\Run".into(), root.join("app.exe").to_string_lossy().into_owned())],
            firewall: vec![("{rule}".into(), format!("v2.31|Action=Allow|App={}|", root.join("app.exe").display()))],
            ..Default::default()
        };
        evidence.attach_system(Some(&items));
        assert_eq!(evidence.services, vec!["FixtureSvc".to_string()]);
        assert_eq!(evidence.tasks, vec![r"\Fixture\Run".to_string()]);
        assert_eq!(evidence.firewall, vec!["{rule}".to_string()]);
        // A probe that failed leaves what was there.
        evidence.attach_system(None);
        assert_eq!(evidence.services, vec!["FixtureSvc".to_string()]);
    }

    #[test]
    fn store_family_drops_version_and_architecture() {
        assert_eq!(
            store_family("Contoso.App_1.2.3.0_x64__abc123").as_deref(),
            Some("Contoso.App_abc123")
        );
    }
}
