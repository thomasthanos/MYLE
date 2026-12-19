use super::icons::Source as Icon;
use super::inventory::{self, Identity, InstalledApp, Record, Scope};
use super::{presentation, sizes};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
    SetupGetInfDriverStoreLocationW,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider,
    DEVPKEY_Device_DriverVersion, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_InstallDate,
    DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING,
};
use windows_sys::Win32::Foundation::{DEVPROPKEY, FILETIME};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_Windows,
};

pub(super) struct Package {
    published_inf: String,
    inf: PathBuf,
    names: Vec<String>,
    publisher: String,
    version: String,
    installed_on: Option<String>,
    class: u128,
}

struct Devices(HDEVINFO);
impl Drop for Devices {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn published_name(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    let index = name.strip_prefix("oem")?.strip_suffix(".inf")?;
    (!index.is_empty() && index.len() <= 10 && index.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some(name)
}

fn device_string(set: &Devices, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut kind = 0;
    let mut size = 0;
    let result = unsafe {
        SetupDiGetDevicePropertyW(
            set.0,
            device,
            key,
            &mut kind,
            buffer.as_mut_ptr().cast(),
            std::mem::size_of_val(&buffer) as u32,
            &mut size,
            0,
        )
    };
    if result == 0 || kind != DEVPROP_TYPE_STRING || size as usize > std::mem::size_of_val(&buffer)
    {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    let text = String::from_utf16(&buffer[..end]).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

fn device_install_day(set: &Devices, device: &SP_DEVINFO_DATA) -> Option<String> {
    let mut date = FILETIME::default();
    let mut kind = 0;
    let result = unsafe {
        SetupDiGetDevicePropertyW(
            set.0,
            device,
            &DEVPKEY_Device_InstallDate,
            &mut kind,
            (&mut date as *mut FILETIME).cast(),
            std::mem::size_of::<FILETIME>() as u32,
            null_mut(),
            0,
        )
    };
    (result != 0 && kind == DEVPROP_TYPE_FILETIME)
        .then(|| presentation::local_file_time_day(date))
        .flatten()
}

fn driver_store_inf(windows: &Path, published: &str) -> Option<PathBuf> {
    let filename: Vec<_> = windows
        .join("INF")
        .join(published)
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut buffer = [0u16; 4096];
    let found = unsafe {
        SetupGetInfDriverStoreLocationW(
            filename.as_ptr(),
            null(),
            null(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            null_mut(),
        )
    };
    if found == 0 {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    let path = PathBuf::from(OsString::from_wide(&buffer[..end]));
    let repository = windows.join(r"System32\DriverStore\FileRepository");
    if !path
        .parent()?
        .parent()
        .is_some_and(|parent| inventory::same_path(parent, &repository))
        || !path.extension()?.eq_ignore_ascii_case("inf")
        || !inventory::plain_path(&path).is_ok_and(|path| path.is_file())
    {
        return None;
    }
    Some(path)
}

pub(super) fn installed() -> Vec<Package> {
    let Some(windows) = crate::storage::known_folder(&FOLDERID_Windows) else {
        return Vec::new();
    };
    let handle = unsafe {
        SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT)
    };
    if handle == -1 {
        return Vec::new();
    }
    let devices = Devices(handle);
    let mut packages: BTreeMap<String, Package> = BTreeMap::new();
    for index in 0..8192 {
        let mut device = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInfo(devices.0, index, &mut device) } == 0 {
            break;
        }
        let Some(published) = device_string(&devices, &device, &DEVPKEY_Device_DriverInfPath)
            .and_then(|name| published_name(&name))
        else {
            continue;
        };
        let names = [DEVPKEY_Device_FriendlyName, DEVPKEY_Device_DeviceDesc]
            .iter()
            .filter_map(|key| device_string(&devices, &device, key))
            .collect::<Vec<_>>();
        let date = device_install_day(&devices, &device);
        if let Some(package) = packages.get_mut(&published) {
            for name in names {
                if !package
                    .names
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(&name))
                {
                    package.names.push(name);
                }
            }
            if date > package.installed_on {
                package.installed_on = date;
            }
        } else {
            let Some(inf) = driver_store_inf(&windows, &published) else {
                continue;
            };
            let guid = device.ClassGuid;
            let class =
                uuid::Uuid::from_fields(guid.data1, guid.data2, guid.data3, &guid.data4).as_u128();
            packages.insert(
                published.clone(),
                Package {
                    published_inf: published,
                    inf,
                    names,
                    publisher: device_string(&devices, &device, &DEVPKEY_Device_DriverProvider)
                        .unwrap_or_default(),
                    version: device_string(&devices, &device, &DEVPKEY_Device_DriverVersion)
                        .unwrap_or_default(),
                    installed_on: date,
                    class,
                },
            );
        }
    }
    packages.into_values().collect()
}

impl Package {
    pub(super) fn folder(&self) -> &Path {
        self.inf.parent().expect("validated Driver Store path")
    }

    pub(super) fn icon(&self) -> Icon {
        Icon::DeviceClass(self.class)
    }

    pub(super) fn summary(&self) -> InstalledApp {
        let date = self
            .installed_on
            .clone()
            .map(|date| (date, presentation::DateSource::DriverDevice))
            .or_else(|| {
                presentation::creation_day(self.folder())
                    .map(|date| (date, presentation::DateSource::FolderCreated))
            });
        InstalledApp {
            id: format!("driver:{}:{}", self.published_inf, self.version),
            name: self
                .names
                .first()
                .cloned()
                .unwrap_or_else(|| self.published_inf.clone()),
            publisher: self.publisher.clone(),
            version: self.version.clone(),
            about_url: None,
            help_url: None,
            scope: Scope::Machine,
            kind: "driver",
            steam_status: None,
            steam_local_removal: false,
            local_folder_removal: false,
            location: Some(self.folder().to_owned()),
            files_location: Some(self.folder().to_owned()),
            registration: self.published_inf.clone(),
            start_menu_only: false,
            protected: true,
            can_uninstall: false,
            quiet_uninstaller: false,
            can_review_stale: false,
            can_force: false,
            component: false,
            size_bytes: None,
            size_source: None,
            size_pending: false,
            date_source: date.as_ref().map(|(_, source)| *source),
            installed_on: date.map(|(date, _)| date),
            has_icon: true,
        }
    }
}

fn inf_bytes(path: &Path) -> Option<Vec<u8>> {
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    inventory::plain_path(path).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    if !file
        .metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_BYTES)
    {
        return None;
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (!bytes.is_empty() && bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}

fn unique_match(
    packages: &[Package],
    keep: impl FnMut(&&Package) -> bool,
) -> Option<&Package> {
    let mut matches = packages.iter().filter(keep);
    let candidate = matches.next()?;
    matches.next().is_none().then_some(candidate)
}

fn cached_inf_matches<'a>(path: &Path, packages: &'a [Package]) -> Option<&'a Package> {
    let name = path.file_name()?;
    let expected = inf_bytes(path)?;
    unique_match(packages, |package| {
        package
            .inf
            .file_name()
            .is_some_and(|inf| inf.eq_ignore_ascii_case(name))
            && inf_bytes(&package.inf).is_some_and(|bytes| bytes == expected)
    })
}

fn cached_package<'a>(folder: &Path, packages: &'a [Package]) -> Option<&'a Package> {
    let mut matches = std::fs::read_dir(folder)
        .ok()?
        .take(128)
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("inf"))
        })
        .filter_map(|path| cached_inf_matches(&path, packages));
    let first = matches.next()?;
    matches
        .all(|other| other.published_inf == first.published_inf)
        .then_some(first)
}

fn matching_product<'a>(record: &Record, packages: &'a [Package]) -> Option<&'a Package> {
    if record.version.is_empty() || record.publisher.is_empty() {
        return None;
    }
    unique_match(packages, |package| {
        package.version == record.version
            && package.publisher.eq_ignore_ascii_case(&record.publisher)
            && package
                .names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&record.name))
    })
}

fn nvidia_cache(record: &Record, vendor: &Path) -> Option<(PathBuf, String)> {
    let Identity::Desktop {
        scope: Scope::Machine,
        key,
        ..
    } = &record.identity
    else {
        return None;
    };
    if !record.publisher.eq_ignore_ascii_case("NVIDIA Corporation") {
        return None;
    }
    let (family, package) = key.rsplit('\\').next()?.split_once('_')?;
    inventory::product_code(family)?;
    let folder = record.location.as_ref()?;
    if !inventory::same_path(folder.parent()?, &vendor.join("Installer2")) {
        return None;
    }
    let (component, guid) = folder.file_name()?.to_str()?.rsplit_once('.')?;
    if component != package {
        return None;
    }
    inventory::product_code(guid)?;
    inventory::plain_path(folder)
        .ok()?
        .is_dir()
        .then(|| (folder.clone(), package.into()))
}

fn intel_cache(record: &Record) -> Option<PathBuf> {
    let Identity::Desktop {
        scope: Scope::Machine,
        key,
        ..
    } = &record.identity
    else {
        return None;
    };
    if !["Intel Corporation", "Intel(R) Corporation"]
        .iter()
        .any(|publisher| publisher.eq_ignore_ascii_case(&record.publisher))
    {
        return None;
    }
    let id = inventory::product_code(key.rsplit('\\').next()?)?;
    let icon = record.icon.as_deref()?;
    let folder = icon.parent()?;
    let data = crate::storage::known_folder(&FOLDERID_ProgramData)?;
    let allowed = [
        data.join(format!("Intel Package Cache {id}")),
        data.join("Package Cache").join(id),
    ];
    if !allowed
        .iter()
        .any(|path| inventory::same_path(folder, path))
        || !inventory::plain_path(icon).is_ok_and(|path| path.is_file())
    {
        return None;
    }
    Some(folder.to_owned())
}

pub(super) fn enrich(record: &mut Record, packages: &[Package], icons: &mut Vec<Icon>) {
    if !matches!(record.identity, Identity::Desktop { .. }) {
        return;
    }
    let nvidia = record
        .publisher
        .eq_ignore_ascii_case("NVIDIA Corporation")
        .then(|| {
            let vendor =
                crate::storage::known_folder(&FOLDERID_ProgramFiles)?.join("NVIDIA Corporation");
            let (cache, package) = nvidia_cache(record, &vendor)?;
            Some((vendor, cache, package))
        })
        .flatten();
    let mut matched = None;
    if let Some((vendor, cache, product)) = nvidia {
        matched = cached_package(&cache, packages);
        let application = match product.as_str() {
            "Display.NvApp" => Some(("NVIDIA App", r"CEF\NVIDIA App.exe")),
            "NVIDIABroadcast" => Some(("NVIDIA Broadcast", "NVIDIA Broadcast.exe")),
            _ => None,
        };
        if let Some((folder, exe)) = application {
            let folder = vendor.join(folder);
            let path = folder.join(exe);
            if inventory::plain_path(&path).is_ok_and(|path| path.is_file()) {
                icons.insert(0, Icon::File { path, index: 0 });
                supply_folder(record, folder, sizes::Source::InstallFolder);
            }
        }
        if record.display.measured_folder.is_none() {
            supply_folder(record, cache, sizes::Source::InstallerFolder);
        }
    }

    if let Some(package) = matched.or_else(|| matching_product(record, packages)) {
        if record.display.size_bytes.is_none() {
            record.display.measured_folder =
                Some((package.folder().to_owned(), sizes::Source::DriverStore));
        }
        if (record.display.installed_on.is_none()
            || matches!(
                record.display.date_source,
                Some(
                    presentation::DateSource::FolderCreated
                        | presentation::DateSource::ExecutableCreated
                )
            ))
            && let Some(date) = package.installed_on.as_ref()
        {
            record.display.installed_on = Some(date.clone());
            record.display.date_source = Some(presentation::DateSource::DriverDevice);
        }
        icons.push(package.icon());
    } else if let Some(folder) = intel_cache(record) {
        if record.display.measured_folder.is_none() {
            supply_folder(record, folder, sizes::Source::InstallerFolder);
        } else if record.display.installed_on.is_none() {
            supply_date(record, &folder);
        }
    }
}

fn supply_folder(record: &mut Record, path: PathBuf, source: sizes::Source) {
    if record.display.installed_on.is_none() {
        supply_date(record, &path);
    }
    record.display.measured_folder = Some((path, source));
}

fn supply_date(record: &mut Record, path: &Path) {
    if let Some(date) = presentation::creation_day(path) {
        record.display.installed_on = Some(date);
        record.display.date_source = Some(presentation::DateSource::FolderCreated);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_driver_name_is_only_the_windows_oem_filename() {
        assert_eq!(published_name("OEM29.INF").as_deref(), Some("oem29.inf"));
        for name in [
            "nvhda.inf",
            "oem.inf",
            r"..\oem29.inf",
            "oem29.inf:other",
            "oem-1.inf",
        ] {
            assert_eq!(published_name(name), None);
        }
    }

    #[test]
    #[ignore = "reads driver packages and the vendor metadata on this Windows machine"]
    fn local_driver_rows_use_the_exact_driver_store_and_vendor_files() {
        let packages = installed();
        assert!(
            !packages.is_empty(),
            "SetupAPI returned no verified OEM packages"
        );
        let read_only = packages
            .iter()
            .find(|package| {
                package
                    .names
                    .iter()
                    .any(|name| name.contains("GeForce RTX"))
            })
            .unwrap();
        let row = read_only.summary();
        assert!(row.protected && !row.can_uninstall && row.files_location.is_some());
        assert!(row.installed_on.is_some());
        assert!(read_only.icon().read().is_some());

        let mut records = inventory::desktop().unwrap();
        for (prefix, source) in [
            ("NVIDIA Graphics Driver", sizes::Source::DriverStore),
            ("NVIDIA HD Audio Driver", sizes::Source::DriverStore),
            ("NVIDIA App ", sizes::Source::InstallFolder),
            ("NVIDIA Broadcast 2.3.0", sizes::Source::InstallFolder),
            ("Realtek USB Audio", sizes::Source::DriverStore),
        ] {
            let record = records
                .iter_mut()
                .find(|record| record.name.starts_with(prefix))
                .expect(prefix);
            let before = record.clone();
            let mut icons = presentation::enrich(record);
            enrich(record, &packages, &mut icons);
            let (folder, actual) = record.display.measured_folder.as_ref().expect(prefix);
            assert_eq!(*actual, source, "{prefix}");
            assert!(
                folder.is_dir() && record.display.installed_on.is_some(),
                "{prefix}"
            );
            assert!(icons.iter().any(|icon| icon.read().is_some()), "{prefix}");
            assert!(record.same_registration(&before));
            if source == sizes::Source::DriverStore {
                let task = sizes::Task::new(prefix, record).expect(prefix);
                let results = sizes::measure(
                    vec![task],
                    vec![],
                    &std::sync::atomic::AtomicBool::new(false),
                    |_| {},
                );
                assert_eq!(results.len(), 1, "{prefix}");
            }
        }
        eprintln!(
            "{} exact Driver Store packages for present devices",
            packages.len()
        );
    }
}
