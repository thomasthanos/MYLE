use super::inventory::{self, Identity, Record, Scope};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_LOCAL, MSIHANDLE, MSIINSTALLCONTEXT, MSIINSTALLCONTEXT_MACHINE,
    MSIINSTALLCONTEXT_USERMANAGED, MSIINSTALLCONTEXT_USERUNMANAGED, MsiCloseHandle,
    MsiDatabaseOpenViewW, MsiGetComponentPathExW, MsiGetProductInfoExW, MsiOpenDatabaseW,
    MsiRecordGetStringW, MsiViewExecute, MsiViewFetch,
};
use windows_sys::Win32::UI::Shell::FOLDERID_Windows;

pub(super) struct Product {
    code: Vec<u16>,
    context: MSIINSTALLCONTEXT,
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

fn output(mut call: impl FnMut(*mut u16, *mut u32) -> bool) -> Option<OsString> {
    let mut buffer = [0; 2048];
    let mut length = buffer.len() as u32;
    if !call(buffer.as_mut_ptr(), &mut length) || length == 0 || length as usize >= buffer.len() {
        return None;
    }
    Some(OsString::from_wide(&buffer[..length as usize]))
}

struct Handle(MSIHANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { MsiCloseHandle(self.0) };
    }
}

impl Product {
    pub(super) fn scope(&self) -> Scope {
        if self.context == MSIINSTALLCONTEXT_MACHINE {
            Scope::Machine
        } else {
            Scope::User
        }
    }

    pub(super) fn agrees_with(&self, record: &Record) -> bool {
        [
            ("InstalledProductName", record.name.as_str()),
            ("VersionString", record.version.as_str()),
            ("Publisher", record.publisher.as_str()),
            ("State", "5"),
        ]
        .into_iter()
        .all(|(property, expected)| {
            !expected.trim().is_empty()
                && self
                    .property(property)
                    .and_then(|value| value.into_string().ok())
                    .is_some_and(|actual| actual.trim().eq_ignore_ascii_case(expected.trim()))
        })
    }

    pub(super) fn find(record: &Record) -> Option<Self> {
        let Identity::Desktop { scope, .. } = record.identity else {
            return None;
        };
        Self::find_for(record.msi.as_deref()?, scope)
    }

    pub(super) fn find_for(id: &str, scope: Scope) -> Option<Self> {
        let code = wide(id);
        let possible = [
            MSIINSTALLCONTEXT_MACHINE,
            MSIINSTALLCONTEXT_USERUNMANAGED,
            MSIINSTALLCONTEXT_USERMANAGED,
        ];
        let in_registered_scope =
            |context| (context == MSIINSTALLCONTEXT_MACHINE) == (scope == Scope::Machine);
        let query = |context| {
            let product = Self {
                code: code.clone(),
                context,
            };
            product.property("InstalledProductName")?;
            Some(product)
        };
        let mut registered = possible
            .into_iter()
            .filter(|&context| in_registered_scope(context))
            .filter_map(query);
        if let Some(product) = registered.next() {
            return registered.next().is_none().then_some(product);
        }
        // An ARP key can be machine-wide even when MSI registered the product for this user.
        let mut other = possible
            .into_iter()
            .filter(|&context| !in_registered_scope(context))
            .filter_map(query);
        let product = other.next()?;
        other.next().is_none().then_some(product)
    }

    pub(super) fn property(&self, name: &str) -> Option<OsString> {
        let name = wide(name);
        output(|buffer, length| unsafe {
            MsiGetProductInfoExW(
                self.code.as_ptr(),
                null(),
                self.context,
                name.as_ptr(),
                buffer,
                length,
            ) == ERROR_SUCCESS
        })
    }

    pub(super) fn executables(&self) -> Vec<PathBuf> {
        let Some(package) = self.property("LocalPackage").map(PathBuf::from) else {
            return Vec::new();
        };
        let Some(cache) =
            crate::storage::known_folder(&FOLDERID_Windows).map(|path| path.join("Installer"))
        else {
            return Vec::new();
        };
        if !package
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"))
            || !package
                .parent()
                .is_some_and(|parent| inventory::same_path(parent, &cache))
            || !inventory::plain_path(&package).is_ok_and(|path| path.is_file())
        {
            return Vec::new();
        }

        // Open the registered cache read-only. Resolve file keypaths through MSI in the same product context.
        let mut database = 0;
        if unsafe { MsiOpenDatabaseW(wide(package.as_os_str()).as_ptr(), null(), &mut database) }
            != ERROR_SUCCESS
        {
            return Vec::new();
        }
        let database = Handle(database);
        let sql = wide(
            "SELECT `File`.`FileName`, `Component`.`ComponentId` FROM `File`, `Component` WHERE `File`.`File` = `Component`.`KeyPath`",
        );
        let mut view = 0;
        if unsafe { MsiDatabaseOpenViewW(database.0, sql.as_ptr(), &mut view) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let view = Handle(view);
        if unsafe { MsiViewExecute(view.0, 0) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut paths = Vec::new();
        for _ in 0..2048 {
            let mut handle = 0;
            if unsafe { MsiViewFetch(view.0, &mut handle) } != ERROR_SUCCESS {
                break;
            }
            let row = Handle(handle);
            if let Some(path) = self.component_executable(&row)
                && !paths
                    .iter()
                    .any(|known: &PathBuf| inventory::same_path(known, &path))
            {
                paths.push(path);
                if paths.len() == 32 {
                    break;
                }
            }
        }
        paths
    }

    /// Key paths of the product's components: (files, registry keys as MSI returns them).
    pub(super) fn component_paths(&self) -> (Vec<PathBuf>, Vec<String>) {
        let (mut files, mut keys) = (Vec::new(), Vec::new());
        // A large product has thousands of components: what is known is looked up,
        // not searched for.
        let mut known = std::collections::HashSet::new();
        let Some(database) = self.open_package() else {
            return (files, keys);
        };
        let sql = wide("SELECT `ComponentId` FROM `Component`");
        let mut view = 0;
        if unsafe { MsiDatabaseOpenViewW(database.0, sql.as_ptr(), &mut view) } != ERROR_SUCCESS {
            return (files, keys);
        }
        let view = Handle(view);
        if unsafe { MsiViewExecute(view.0, 0) } != ERROR_SUCCESS {
            return (files, keys);
        }
        for _ in 0..4096 {
            let mut handle = 0;
            if unsafe { MsiViewFetch(view.0, &mut handle) } != ERROR_SUCCESS {
                break;
            }
            let row = Handle(handle);
            let Some(id) = output(|buffer, length| unsafe {
                MsiRecordGetStringW(row.0, 1, buffer, length) == ERROR_SUCCESS
            }) else {
                continue;
            };
            let Some(id) = id.to_str().and_then(inventory::product_code) else {
                continue;
            };
            let component = wide(id);
            let Some(path) = output(|buffer, length| unsafe {
                    MsiGetComponentPathExW(
                        self.code.as_ptr(),
                        component.as_ptr(),
                        null(),
                        self.context,
                        buffer,
                        length,
                    ) == INSTALLSTATE_LOCAL
            }) else {
                continue;
            };
            let Some(text) = path.to_str() else { continue };
            if is_registry_key_path(text) {
                if known.insert(text.to_owned()) {
                    keys.push(text.to_owned());
                }
            } else {
                let path = PathBuf::from(&path);
                if path.is_absolute() && known.insert(text.to_lowercase()) {
                    files.push(path);
                }
            }
        }
        (files, keys)
    }

    fn open_package(&self) -> Option<Handle> {
        let package = self.property("LocalPackage").map(PathBuf::from)?;
        let cache =
            crate::storage::known_folder(&FOLDERID_Windows).map(|path| path.join("Installer"))?;
        if !package
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"))
            || !package
                .parent()
                .is_some_and(|parent| inventory::same_path(parent, &cache))
            || !inventory::plain_path(&package).is_ok_and(|path| path.is_file())
        {
            return None;
        }
        let mut database = 0;
        (unsafe { MsiOpenDatabaseW(wide(package.as_os_str()).as_ptr(), null(), &mut database) }
            == ERROR_SUCCESS)
            .then_some(Handle(database))
    }

    fn component_executable(&self, row: &Handle) -> Option<PathBuf> {
        let name = output(|buffer, length| unsafe {
            MsiRecordGetStringW(row.0, 1, buffer, length) == ERROR_SUCCESS
        })?;
        // MSI stores a short and long filename separated by a pipe.
        let file = name.to_str()?.rsplit('|').next()?;
        if !Path::new(file).extension()?.eq_ignore_ascii_case("exe") {
            return None;
        }
        let component = output(|buffer, length| unsafe {
            MsiRecordGetStringW(row.0, 2, buffer, length) == ERROR_SUCCESS
        })?;
        let component = wide(inventory::product_code(component.to_str()?)?);
        let path = PathBuf::from(output(|buffer, length| unsafe {
            MsiGetComponentPathExW(
                self.code.as_ptr(),
                component.as_ptr(),
                null(),
                self.context,
                buffer,
                length,
            ) == INSTALLSTATE_LOCAL
        })?);
        (path.file_name()?.eq_ignore_ascii_case(file)
            && inventory::plain_path(&path).is_ok_and(|path| path.is_file()))
        .then_some(path)
    }
}

pub(super) fn uninstall_scope(record: &Record) -> Result<Option<Scope>, String> {
    let Identity::Desktop {
        scope: registered, ..
    } = record.identity
    else {
        return Ok(None);
    };
    let Some(id) = record.msi.as_deref() else {
        return Ok(None);
    };
    let contexts = inventory::msi_contexts(id)?;
    let [scope] = contexts.as_slice() else {
        return Ok(None);
    };
    let scope = *scope;
    let verified = scope == registered
        || Product::find(record)
            .is_some_and(|product| product.scope() == scope && product.agrees_with(record));
    Ok(verified.then_some(scope))
}

/// MSI returns registry key paths as `NN:\Software\...`: 00 HKCR, 01 HKCU, 02 HKLM,
/// 03 HKU for 32-bit components (the 32-bit view), and 20–23 the same roots for
/// 64-bit components (the 64-bit view). `leftovers::registry` reads the view from it.
fn is_registry_key_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[2] == b':'
        && matches!(&text[..2], "00" | "01" | "02" | "03" | "20" | "21" | "22" | "23")
}

#[cfg(test)]
mod tests {
    use super::is_registry_key_path;

    // R35: both the 32-bit (00–03) and the 64-bit (20–23) roots are key paths.
    #[test]
    fn registry_key_paths_are_told_apart_from_files() {
        for root in ["00", "01", "02", "03", "20", "21", "22", "23"] {
            assert!(is_registry_key_path(&format!(r"{root}:\Software\Vendor\App")), "{root}");
        }
        assert!(!is_registry_key_path(r"C:\Program Files\App\app.exe"));
        for root in ["04", "10", "19", "24", "30"] {
            assert!(!is_registry_key_path(&format!(r"{root}:\Software")), "{root}");
        }
    }
}
