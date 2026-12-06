use super::icons::Source as Icon;
use super::inventory::{self, Identity, Record};
use super::{presentation, shortcuts};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::IShellLinkW;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::MsiGetShortcutTargetW;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, FOLDERID_RoamingAppData, FOLDERID_Windows,
};

struct Entry {
    name: String,
    product: Option<String>,
    target: Option<PathBuf>,
    icon: Icon,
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
}

impl Entry {
    fn read(path: &Path) -> Option<Self> {
        if !inventory::plain_path(path).is_ok_and(|path| path.is_file())
            || std::fs::metadata(path).ok()?.len() > 128 * 1024
        {
            return None;
        }
        let link = shortcuts::load_link(path)?;
        let target = shortcuts::link_target(&link);
        let icon = link_icon(&link).or_else(|| {
            let path = target.clone()?;
            if !path.extension()?.eq_ignore_ascii_case("exe") {
                return None;
            }
            Some(Icon::File { path, index: 0 })
        })?;
        let Icon::File {
            path: icon_path, ..
        } = &icon
        else {
            return None;
        };
        if !inventory::plain_path(icon_path).is_ok_and(|path| path.is_file()) {
            return None;
        }
        Some(Self {
            name: presentation::name_key(path.file_stem()?.to_str()?),
            product: advertised_product(path),
            target,
            icon,
        })
    }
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
