use super::icons::Source as Icon;
use super::inventory::{self, Identity, InstalledApp, Record, Scope};
use super::{presentation, shortcuts};
use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::IShellLinkW;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::MsiGetShortcutTargetW;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86,
    FOLDERID_Programs, FOLDERID_RoamingAppData, FOLDERID_Windows,
};

struct Entry {
    label: String,
    name: String,
    product: Option<String>,
    target: Option<PathBuf>,
    icon: Icon,
    without_arguments: bool,
}

pub(super) struct StartMenu {
    entries: Vec<Entry>,
    installer_caches: Vec<PathBuf>,
}

impl StartMenu {
    pub(super) fn read() -> Self {
        let _com = crate::disk_analyzer::delete::Com::init();
        let mut roots = [FOLDERID_Programs, FOLDERID_CommonPrograms]
            .iter()
            .filter_map(crate::storage::known_folder)
            .collect::<Vec<_>>();
        let mut entries = Vec::new();
        let mut remaining = 4096usize;
        while let Some(directory) = roots.pop() {
            if remaining == 0 || inventory::plain_path(&directory).is_err() {
                continue;
            }
            let Ok(children) = std::fs::read_dir(directory) else {
                continue;
            };
            for child in children.take(remaining) {
                remaining -= 1;
                let Ok(child) = child else { continue };
                let path = child.path();
                if child.file_type().is_ok_and(|kind| kind.is_dir()) {
                    roots.push(path);
                } else if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                    && let Some(entry) = Entry::read(&path)
                {
                    entries.push(entry);
                }
            }
        }
        let installer_caches = [
            crate::storage::known_folder(&FOLDERID_Windows).map(|dir| dir.join("Installer")),
            crate::storage::known_folder(&FOLDERID_RoamingAppData)
                .map(|dir| dir.join(r"Microsoft\Installer")),
        ]
        .into_iter()
        .flatten()
        .collect();
        Self {
            entries,
            installer_caches,
        }
    }

    pub(super) fn icons(&self, record: &Record) -> Vec<Icon> {
        if !matches!(record.identity, Identity::Desktop { .. }) || record.display.component {
            return Vec::new();
        }
        let name = presentation::name_key(&record.name);
        let folder = record
            .display
            .measured_folder
            .as_ref()
            .map(|(path, _)| path.as_path());
        let mut icons = Vec::new();
        for entry in &self.entries {
            let Icon::File { path, index } = &entry.icon else {
                continue;
            };
            let matching_product = record.msi.as_ref().is_some_and(|product| {
                let cached = self
                    .installer_caches
                    .iter()
                    .any(|cache| inventory::within(path, &cache.join(product)));
                let advertised = entry.product.as_ref() == Some(product);
                (advertised || entry.name == name) && cached
                    || advertised && folder.is_some_and(|root| inventory::within(path, root))
            });
            let matching_folder = entry.target.as_deref().is_some_and(|target| {
                let registered_exe = record
                    .icon
                    .as_deref()
                    .is_some_and(|exe| inventory::same_path(target, exe));
                let same_product = entry.name == name && !name.is_empty();
                (registered_exe || same_product)
                    && folder.is_some_and(|root| {
                        inventory::within(target, root) && inventory::within(path, root)
                    })
            });
            if (matching_product || matching_folder)
                && !icons.iter().any(|icon| {
                    matches!(icon, Icon::File { path: candidate, index: value }
                    if inventory::same_path(path, candidate) && value == index)
                })
            {
                icons.push(entry.icon.clone());
                if icons.len() == 3 {
                    break;
                }
            }
        }
        icons
    }

    /// Direct Start Menu shortcuts can establish that a program is on disk.
    /// They supply an inventory row only. Uninstall actions still use Records.
    pub(super) fn discovered_apps(
        &self,
        apps: &[InstalledApp],
        claims: &[(String, PathBuf)],
        products: &HashSet<String>,
    ) -> Vec<(InstalledApp, Icon)> {
        use crate::storage::known_folder;

        let roots: Vec<_> = [
            (known_folder(&FOLDERID_ProgramFiles), Scope::Machine),
            (known_folder(&FOLDERID_ProgramFilesX86), Scope::Machine),
            (
                known_folder(&FOLDERID_LocalAppData).map(|path| path.join("Programs")),
                Scope::User,
            ),
        ]
        .into_iter()
        .filter_map(|(path, scope)| Some((path?, scope)))
        .collect();
        let listed_names: HashSet<_> = apps
            .iter()
            .map(|app| presentation::name_key(&app.name))
            .collect();
        let mut seen = HashSet::new();
        // Prefer the shortcut whose name best describes the executable if several point to it.
        let mut entries: Vec<_> = self.entries.iter().filter(|entry| entry.without_arguments).collect();
        entries.sort_by_cached_key(|entry| {
            let stem = entry.target.as_deref().and_then(Path::file_stem).and_then(|part| part.to_str());
            (stem.is_none_or(|stem| presentation::name_key(stem) != entry.name), entry.name.clone())
        });
        entries
            .into_iter()
            .filter_map(|entry| {
                if listed_names.contains(&entry.name)
                    || entry.product.as_ref().is_some_and(|code| products.contains(code))
                {
                    return None;
                }
                let target = entry.target.as_deref()?;
                let folder = inventory::derived_location(Some(target))?;
                let scope = shortcut_scope(&folder, &roots)?;
                if !shortcut_matches(&entry.name, target, &folder)
                    || claims.iter().any(|(_, root)| inventory::within(target, root))
                    || windows_component(&folder, &roots)
                    || vendor_listed(&entry.name, &folder, &roots, &listed_names)
                {
                    return None;
                }
                let path = inventory::plain_path(target).ok()?;
                if !inventory::same_path(&path, target) || !path.is_file() {
                    return None;
                }
                let executable = target.to_str()?.to_lowercase();
                if !seen.insert(executable.clone()) {
                    return None;
                }
                let icon = Icon::File { path: target.to_owned(), index: 0 };
                Some((entry.summary(executable, folder, scope), icon))
            })
            .collect()
    }
}

impl Entry {
    fn read(path: &Path) -> Option<Self> {
        if !inventory::plain_path(path).is_ok_and(|path| path.is_file())
            || std::fs::metadata(path).ok()?.len() > 128 * 1024
        {
            return None;
        }
        let link = shortcuts::load_link(path)?;
        let label = path.file_stem()?.to_str()?.trim().to_owned();
        let target = shortcuts::link_target(&link);
        let icon = link_icon(&link).filter(|icon| {
            matches!(icon, Icon::File { path, .. } if inventory::plain_path(path).is_ok_and(|path| path.is_file()))
        }).or_else(|| {
            let path = target.clone()?;
            if !path.extension()?.eq_ignore_ascii_case("exe")
                || !inventory::plain_path(&path).is_ok_and(|path| path.is_file())
            {
                return None;
            }
            Some(Icon::File { path, index: 0 })
        })?;
        Some(Self {
            name: presentation::name_key(&label),
            label,
            product: advertised_product(path),
            target,
            icon,
            without_arguments: link_has_no_arguments(&link),
        })
    }

    fn summary(&self, executable: String, folder: PathBuf, scope: Scope) -> InstalledApp {
        InstalledApp {
            id: format!("start-menu:{executable}"),
            name: self.label.clone(),
            publisher: String::new(),
            version: String::new(),
            about_url: None,
            help_url: None,
            scope,
            kind: "win32",
            steam_status: None,
            steam_local_removal: false,
            local_folder_removal: false,
            location: Some(folder),
            files_location: None,
            registration: "Start Menu".into(),
            start_menu_only: true,
            protected: false,
            can_uninstall: false,
            quiet_uninstaller: false,
            can_review_stale: false,
            can_force: false,
            component: false,
            size_bytes: None,
            size_source: None,
            size_pending: false,
            installed_on: None,
            date_source: None,
            has_icon: true,
        }
    }
}

fn shortcut_scope(folder: &Path, roots: &[(PathBuf, Scope)]) -> Option<Scope> {
    roots.iter().find_map(|(root, scope)| {
        (inventory::within(folder, root) && !inventory::same_path(folder, root)).then_some(*scope)
    })
}

/// The folders between a Program Files root and `folder`, as name keys
/// (`Elgato`, `StreamDeck` for `Program Files\Elgato\StreamDeck`).
fn folders_below_root(folder: &Path, roots: &[(PathBuf, Scope)]) -> Vec<String> {
    roots
        .iter()
        .find(|(root, _)| inventory::within(folder, root))
        .map(|(root, _)| {
            folder
                .components()
                .skip(root.components().count())
                .map(|part| presentation::name_key(&part.as_os_str().to_string_lossy()))
                .collect()
        })
        .unwrap_or_default()
}

/// Windows' own tools (`Windows Kits`' debuggers, Microsoft folders): the
/// SDK or product that put them there is the installed app, not each tool.
fn windows_component(folder: &Path, roots: &[(PathBuf, Scope)]) -> bool {
    folders_below_root(folder, roots)
        .first()
        .is_some_and(|top| top.starts_with("microsoft") || top.starts_with("windows"))
}

/// An app Windows lists under its vendor's and the program's names ("Elgato
/// Stream Deck" for `Elgato\StreamDeck`'s "Stream Deck" shortcut): its entry
/// names no folder, but the shortcut is that app, not a second one.
fn vendor_listed(name: &str, folder: &Path, roots: &[(PathBuf, Scope)], listed: &HashSet<String>) -> bool {
    let vendors: Vec<String> = folders_below_root(folder, roots)
        .into_iter()
        .filter(|vendor| vendor.len() >= 3 && !name.contains(vendor.as_str()))
        .collect();
    name.len() >= 5
        && listed.iter().any(|app| {
            app.len() > name.len() && app.contains(name) && vendors.iter().any(|vendor| app.contains(vendor.as_str()))
        })
}

fn shortcut_matches(name: &str, target: &Path, folder: &Path) -> bool {
    let Some(stem) = target.file_stem().and_then(|part| part.to_str()) else { return false };
    let executable = presentation::name_key(stem);
    if name.is_empty() || executable.starts_with("unins")
        || ["installer", "setup", "update", "updater", "repair"].contains(&executable.as_str())
    {
        return false;
    }
    name == executable || folder.file_name().and_then(|part| part.to_str()).is_some_and(|label| {
        let folder_name = presentation::name_key(label);
        folder_name.len() >= 4 && name.starts_with(&folder_name)
    })
}

fn link_has_no_arguments(link: &IShellLinkW) -> bool {
    let mut buffer = [0u16; 1024];
    // Read the stored arguments without resolving the shortcut.
    unsafe { link.GetArguments(&mut buffer).is_ok() && buffer[0] == 0 }
}

fn link_icon(link: &IShellLinkW) -> Option<Icon> {
    let mut buffer = [0u16; 1024];
    let mut index = 0;
    unsafe { link.GetIconLocation(&mut buffer, &mut index).ok()? };
    let end = buffer.iter().position(|&unit| unit == 0)?;
    let raw = OsString::from_wide(&buffer[..end]);
    let path = inventory::local_path(Path::new(&raw))?;
    let extension = path.extension()?;
    ["ico", "exe", "dll"]
        .iter()
        .any(|kind| extension.eq_ignore_ascii_case(kind))
        .then_some(Icon::File { path, index })
}

fn advertised_product(path: &Path) -> Option<String> {
    let path = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let (mut product, mut feature, mut component) = ([0; 39], [0; 39], [0; 39]);
    if unsafe {
        MsiGetShortcutTargetW(
            path.as_ptr(),
            product.as_mut_ptr(),
            feature.as_mut_ptr(),
            component.as_mut_ptr(),
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let end = product.iter().position(|&unit| unit == 0)?;
    inventory::product_code(&String::from_utf16(&product[..end]).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_discovery_keeps_matching_programs_and_refuses_uninstallers() {
        let root = PathBuf::from(r"C:\Program Files");
        let folder = root.join("7-Zip");
        let roots = [(root.clone(), Scope::Machine)];
        assert_eq!(shortcut_scope(&folder, &roots), Some(Scope::Machine));
        assert_eq!(shortcut_scope(&root, &roots), None);
        assert!(shortcut_matches("7zipfilemanager", &folder.join("7zFM.exe"), &folder));
        assert!(!shortcut_matches("7zipuninstall", &folder.join("Uninstall.exe"), &folder));
        assert!(!shortcut_matches("managemyapp", &folder.join("helper.exe"), &folder));
    }

    #[test]
    fn a_shortcut_of_a_listed_vendor_app_or_a_windows_tool_is_not_a_second_app() {
        let roots = [
            (PathBuf::from(r"C:\Program Files"), Scope::Machine),
            (PathBuf::from(r"C:\Program Files (x86)"), Scope::Machine),
        ];
        let listed: HashSet<String> = ["elgatostreamdeck", "7zip2600x64"].map(String::from).into();
        // "Elgato Stream Deck" is listed (an MSI without a folder); its "Stream Deck" shortcut is that app.
        assert!(vendor_listed("streamdeck", Path::new(r"C:\Program Files\Elgato\StreamDeck"), &roots, &listed));
        // Another vendor's "Stream Deck" is not.
        assert!(!vendor_listed("streamdeck", Path::new(r"C:\Program Files\Other\StreamDeck"), &roots, &listed));
        assert!(!vendor_listed("7zipfilemanager", Path::new(r"C:\Program Files\7-Zip"), &roots, &listed));
        // The SDK's debuggers belong to the installed Windows SDK.
        assert!(windows_component(Path::new(r"C:\Program Files (x86)\Windows Kits\10\Debuggers\x64"), &roots));
        assert!(!windows_component(Path::new(r"C:\Program Files\Elgato\StreamDeck"), &roots));
    }

    #[test]
    #[ignore = "reads the installed Windows apps and Start Menu shortcuts on this PC"]
    fn local_shortcuts_add_only_inventory_rows() {
        let desktop = inventory::scan_desktop();
        if let Some(error) = desktop.error {
            println!("{error}");
        }
        let (apps, icons, _) = super::super::assemble_inventory(desktop.records);
        let mut count = 0;
        for app in apps.iter().filter(|app| app.start_menu_only) {
            assert!(!app.can_uninstall && !app.can_force && !app.can_review_stale);
            assert!(app.location.as_deref().is_some_and(Path::is_dir));
            assert!(icons.contains_key(&app.id));
            count += 1;
            if count <= 8 {
                println!("{}", app.name);
            }
        }
        println!("Additional Start Menu apps: {count}");
    }
}
