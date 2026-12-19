//! Programs on disk that Windows' installed apps do not list: unpacked by
//! hand, or left when their entry was lost. Each is one folder directly below
//! Program Files or `%LOCALAPPDATA%\Programs`, and goes to the Recycle Bin.
//!
//! A folder counts only when no installed app, no Windows Installer product and
//! no service has anything in it, and one program in it is clearly the one it is for. These
//! records are for the list alone: they never say whose another app's
//! leftovers are, as what an uninstaller left behind looks just like them.
use super::inventory::{self, Identity, Record, Scope};
use super::leftovers::{self, guard::Places};
use super::{cleanup, presentation, removal, revision};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT};

pub(super) const TOO_LARGE_FOR_BIN: &str = "The folder is too large for the Recycle Bin, so MYLE left it in place.";

/// Folders of Program Files that hold parts of Windows or of many apps.
const NOT_PROGRAMS: &[&str] = &[
    "common", "common files", "dotnet", "installshield installation information", "internet explorer",
    "modifiablewindowsapps", "msbuild", "package cache", "reference assemblies", "uninstall information",
];
/// With more programs than this, a folder is a collection, not one app.
const MAX_PROGRAMS: usize = 40;
/// A folder too big to look through is not judged.
const MAX_ENTRIES: usize = 4_000;

/// The unlisted programs of this PC. `listed` must be the complete list of
/// installed apps: one that is missing would make its folder look unclaimed.
pub(super) fn records(listed: &[Record]) -> Vec<Record> {
    use crate::storage::known_folder;
    use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
    let roots: Vec<(PathBuf, Scope)> = [
        (known_folder(&FOLDERID_ProgramFiles), Scope::Machine),
        (known_folder(&FOLDERID_ProgramFilesX86), Scope::Machine),
        (known_folder(&FOLDERID_LocalAppData).map(|path| path.join("Programs")), Scope::User),
    ]
    .into_iter()
    .filter_map(|(path, scope)| Some((path?, scope)))
    .collect();
    let places = Places::of_this_pc();
    records_in(&roots, listed, used_by_windows, &|folder| {
        inventory::is_program_root(folder) && leftovers::guard::check_path(folder, &places, None).is_ok()
    })
}

fn records_in(
    roots: &[(PathBuf, Scope)],
    listed: &[Record],
    used: impl FnOnce() -> Option<Vec<PathBuf>>,
    removable: &dyn Fn(&Path) -> bool,
) -> Vec<Record> {
    let claims = claims(listed);
    let mut found: Vec<Record> = roots
        .iter()
        .flat_map(|(root, scope)| {
            std::fs::read_dir(root).into_iter().flatten().flatten().map(move |entry| (entry, *scope))
        })
        .filter(|(entry, _)| {
            entry.metadata().is_ok_and(|meta| {
                meta.is_dir() && meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_REPARSE_POINT) == 0
            })
        })
        .map(|(entry, scope)| (entry.path(), scope))
        .filter(|(folder, _)| {
            !is_shared(folder) && !claims.iter().any(|claim| inventory::within(claim, folder) || inventory::within(folder, claim))
        })
        .filter_map(|(folder, scope)| record(folder, scope))
        .filter(|record| record.location.as_deref().is_some_and(removable))
        .collect();
    // What Windows runs or installed is part of something installed, though its
    // entry may name no folder. When that cannot be read, nothing here is sure.
    if !found.is_empty() {
        let Some(used) = used() else { return Vec::new() };
        found.retain(|record| {
            record.location.as_deref().is_some_and(|folder| !used.iter().any(|path| inventory::within(path, folder)))
        });
    }
    found
}

fn is_shared(folder: &Path) -> bool {
    let name = folder.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    name.starts_with("microsoft") || name.starts_with("windows") || NOT_PROGRAMS.contains(&name.as_str())
}

/// Every folder and program the installed apps name, as written and resolved.
fn claims(listed: &[Record]) -> Vec<PathBuf> {
    let mut claims: Vec<PathBuf> = Vec::new();
    for record in listed {
        let command = record.command.as_deref().and_then(inventory::parse_registered_command).map(|(program, _)| program);
        let named = [
            record.location.clone(),
            cleanup::root(record),
            record.icon.clone(),
            command,
            record.display.steam_recovered_folder.clone(),
            record.display.measured_folder.as_ref().map(|(folder, _)| folder.clone()),
        ];
        for path in named.into_iter().flatten() {
            if cleanup::claims_a_whole_place(&path) || claims.contains(&path) {
                continue;
            }
            claims.extend(inventory::plain_path(&path).ok().filter(|resolved| *resolved != path));
            claims.push(path);
        }
    }
    claims
}

fn record(folder: PathBuf, scope: Scope) -> Option<Record> {
    let label = folder.file_name()?.to_str()?.to_owned();
    let program = main_program(&label, &programs_in(&folder)?)?;
    let text = |name: &str| leftovers::system::version_text(&program, name).unwrap_or_default();
    // Build tools put their own placeholder in a program whose maker filled in nothing.
    let publisher = Some(text("CompanyName")).filter(|name| !name.eq_ignore_ascii_case("company name")).unwrap_or_default();
    if publisher.to_lowercase().starts_with("microsoft") {
        return None;
    }
    // The folder's name, unless the program gives a fuller one for the same thing.
    let product = text("ProductName");
    let (folder_key, product_key) = (presentation::name_key(&label), presentation::name_key(&product));
    let same = product_key.len() >= 4 && (product_key.starts_with(&folder_key) || folder_key.starts_with(&product_key));
    Some(Record {
        identity: Identity::Folder { scope, root: folder.clone() },
        name: if same { product } else { label },
        publisher,
        version: super::obs::file_version(&program).filter(|version| version != "0.0.0").unwrap_or_default(),
        location: Some(folder.clone()),
        icon: Some(program.clone()),
        command: None,
        msi: None,
        winget: None,
        protected: false,
        display: inventory::DisplayDetails {
            installed_on: presentation::creation_day(&folder),
            date_source: Some(presentation::DateSource::FolderCreated),
            icon: Some(super::icons::Source::File { path: program, index: 0 }),
            ..Default::default()
        },
    })
}

/// The programs in a folder and up to two folders below it, the nearest first.
/// `None` when it cannot all be read, or holds more than one app would.
fn programs_in(folder: &Path) -> Option<Vec<(u8, PathBuf)>> {
    let mut found = Vec::new();
    let mut entries = 0;
    let mut level = vec![folder.to_path_buf()];
    for depth in 0..3u8 {
        let mut below = Vec::new();
        for dir in level {
            for entry in std::fs::read_dir(dir).ok()? {
                let entry = entry.ok()?;
                entries += 1;
                if entries > MAX_ENTRIES {
                    return None;
                }
                let kind = entry.file_type().ok()?;
                let path = entry.path();
                if kind.is_dir() {
                    below.push(path);
                } else if kind.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) {
                    found.push((depth, path));
                }
            }
        }
        level = below;
    }
    (found.len() <= MAX_PROGRAMS).then_some(found)
}

/// The program a folder is for: the one named like it, or the only one at the
/// top. Uninstallers, updaters and other helpers are not it.
fn main_program(label: &str, programs: &[(u8, PathBuf)]) -> Option<PathBuf> {
    let candidates: Vec<(u8, &PathBuf, String)> = programs
        .iter()
        .filter_map(|(depth, path)| {
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            let helper = leftovers::generic_helper(&name)
                || ["unins", "setup", "update", "crash"].iter().any(|word| name.starts_with(word));
            (!helper).then(|| (*depth, path, presentation::name_key(name.trim_end_matches(".exe"))))
        })
        .collect();
    let folder = presentation::name_key(label);
    if let Some((_, path, _)) = candidates.iter().filter(|(_, _, name)| *name == folder && !name.is_empty()).min_by_key(|(depth, ..)| *depth) {
        return Some((*path).clone());
    }
    let top = candidates.iter().map(|(depth, ..)| *depth).min()?;
    let mut nearest = candidates.iter().filter(|(depth, ..)| *depth == top);
    match (nearest.next(), nearest.next()) {
        (Some((_, path, _)), None) => Some((*path).clone()),
        _ => None,
    }
}

/// The programs Windows' services and drivers run, and the folders its installer
/// made for products that are installed; `None` when either cannot be listed.
fn used_by_windows() -> Option<Vec<PathBuf>> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let open = |path: &str| machine.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok();
    let services = open(r"SYSTEM\CurrentControlSet\Services")?;
    let folders = open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders")?;
    let installed = super::readable_values(&folders).map(|(folder, _)| PathBuf::from(folder));
    let programs = crate::uninstall::readable_keys(&services)
        .filter_map(|name| services.open_subkey_with_flags(name, KEY_READ).ok())
        .filter_map(|service| leftovers::registry::string_value(&service, "ImagePath"))
        .filter_map(|image| leftovers::registry::file_named(image.strip_prefix(r"\??\").unwrap_or(&image)));
    Some(programs.chain(installed).collect())
}

/// Moves one unlisted program's folder to the Recycle Bin, when it is still the
/// folder and the record the user chose and still nobody else's.
pub(super) fn recycle(identity: &cleanup::FileIdentity, expected: &str) -> Result<i32, String> {
    if try_recycle(identity, expected)? {
        Ok(0)
    } else {
        Err("Windows needs administrator rights to move this folder.".into())
    }
}

pub(super) fn try_recycle(identity: &cleanup::FileIdentity, expected: &str) -> Result<bool, String> {
    let listed = inventory::desktop()?;
    let record = records(&listed)
        .into_iter()
        .find(|record| revision(record) == expected)
        .ok_or("This program's folder changed. Refresh Installed Apps.")?;
    let Identity::Folder { root, .. } = &record.identity else {
        return Err("This is not a program's folder.".into());
    };
    let expected = expected.to_owned();
    use removal::Outcome;
    match removal::remove_path_checked(root, identity, true, &Places::of_this_pc(), &listed, move || {
        inventory::desktop().is_ok_and(|listed| records(&listed).iter().any(|record| revision(record) == expected))
    })
    .outcome
    {
        Outcome::Recycled => Ok(true),
        Outcome::TooLargeForBin => Err(TOO_LARGE_FOR_BIN.into()),
        Outcome::NeedsAdmin => Ok(false),
        Outcome::Failed(reason) => Err(reason),
        _ => Err("Windows could not move the folder to the Recycle Bin. Close the program and try again.".into()),
    }
}

pub(super) fn back_up(change: &super::history::Change, subject: &Record) -> Result<(), String> {
    let Identity::Folder { scope: Scope::User, root } = &subject.identity else {
        return Err("Only a verified per-user program folder can be moved to a local backup.".into());
    };
    if !change.file.as_ref().is_some_and(|(path, _)| inventory::same_path(path, root)) {
        return Err("The saved folder does not match the selected program.".into());
    }
    let expected = revision(subject);
    let eligible = |listed: &[Record]| records(listed).iter().any(|record| revision(record) == expected);
    let listed = inventory::desktop()?;
    if !eligible(&listed) {
        return Err("This program folder changed. Refresh Installed Apps.".into());
    }
    super::file_backup::remove(change, &Places::of_this_pc(), &listed, |_| {
        inventory::desktop().is_ok_and(|listed| eligible(&listed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uninstall::inventory::View;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn disk(files: &[&str]) -> Folder {
        let root = leftovers::long_temp_dir().join(format!("myle-unlisted-{}", uuid::Uuid::new_v4()));
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        Folder(root)
    }

    fn listed(location: Option<PathBuf>, command: Option<String>) -> Record {
        Record {
            identity: Identity::Desktop { scope: Scope::User, view: View::Registry64, key: "App".into() },
            name: "App".into(),
            publisher: String::new(),
            version: String::new(),
            location,
            icon: None,
            command,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        }
    }

    fn names(disk: &Folder, listed: &[Record], services: Option<Vec<PathBuf>>) -> Vec<String> {
        let mut names: Vec<String> = records_in(&[(disk.0.clone(), Scope::User)], listed, || services, &|_| true)
            .into_iter()
            .map(|record| record.name)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_folder_with_one_clear_program_is_listed_by_its_name() {
        let disk = disk(&[
            r"BetterDiscord CLI\bdcli.exe",
            r"Cheat Engine\Cheat Engine.exe",
            r"Cheat Engine\ceserver.exe",
            r"Cheat Engine\unins000.exe",
            r"Tool\bin\tool.exe",
            r"Tool\uninstall.exe",
            // Several programs and none named like the folder; no program; parts of Windows.
            r"Suite\one.exe",
            r"Suite\two.exe",
            r"Left Behind\settings.ini",
            r"Only Uninstaller\unins000.exe",
            r"Microsoft Thing\thing.exe",
            r"Windows Thing\thing.exe",
            r"Common Files\x.exe",
            "loose.exe",
        ]);
        assert_eq!(names(&disk, &[], Some(Vec::new())), ["BetterDiscord CLI", "Cheat Engine", "Tool"]);
        assert!(records_in(&[(disk.0.clone(), Scope::User)], &[], || Some(Vec::new()), &|_| false).is_empty());
    }

    #[test]
    fn a_folder_something_installed_uses_is_not_offered() {
        let disk = disk(&[r"Located\located.exe", r"Vendor\App\vendor.exe", r"Run\run.exe", r"Service\service.exe", r"Free\free.exe"]);
        let folder = |name: &str| disk.0.join(name);
        let apps = [
            listed(Some(folder("Located")), None),
            // Inside one: the folder is the vendor's.
            listed(Some(folder(r"Vendor\App")), None),
            listed(None, Some(format!(r#""{}" /remove"#, folder(r"Run\remove.exe").display()))),
            // One that names the whole place says nothing.
            listed(Some(PathBuf::from(r"C:\")), None),
        ];
        assert_eq!(names(&disk, &apps, Some(vec![folder(r"Service\service.exe")])), ["Free"]);
        assert!(names(&disk, &apps, None).is_empty(), "without the services nothing is offered");
    }

    #[test]
    #[ignore = "lists this PC's programs without an entry; reads only"]
    fn this_pc() {
        let started = std::time::Instant::now();
        let listed = inventory::desktop().unwrap();
        let before = started.elapsed();
        for record in records(&listed) {
            eprintln!("{} | {} | {} | {}", record.name, record.version, record.publisher, record.location.unwrap().display());
        }
        eprintln!("list {before:?}, unlisted {:?}", started.elapsed() - before);
    }
}
