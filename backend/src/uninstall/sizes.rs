use super::{inventory, launchers, store, vendor};
use inventory::{Identity, Record};
use serde::Serialize;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Registry,
    AdobeInstaller,
    Steam,
    SteamLibrary,
    SteamEstimate,
    CompatibilityDatabase,
    InstallFolder,
    PackageFolder,
    InstallerFolder,
    DriverStore,
    SteamClient,
    RustToolchains,
    PlayStationRuntime,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Measured {
    pub(super) app_id: String,
    pub(super) size_bytes: u64,
    pub(super) size_source: Source,
}

pub struct Task {
    app_id: String,
    steam_id: Option<u32>,
    folder: Option<PathBuf>,
    source: Source,
}

impl Task {
    pub(super) fn app_id(&self) -> &str {
        &self.app_id
    }

    pub(super) fn steam_folder(app_id: &str, folder: PathBuf) -> Self {
        Self { app_id: app_id.to_owned(), steam_id: None, folder: Some(folder), source: Source::InstallFolder }
    }

    pub(super) fn driver(app_id: &str, folder: PathBuf) -> Self {
        Self {
            app_id: app_id.to_owned(),
            steam_id: None,
            folder: Some(folder),
            source: Source::DriverStore,
        }
    }

    pub fn new(app_id: &str, record: &Record) -> Option<Self> {
        if record.display.component && record.display.measured_folder.is_none() {
            return None;
        }
        let package = matches!(record.identity, Identity::Store { .. });
        let steam_id = launchers::steam_id(record);
        let (folder, source) = if package {
            (store::measurement_folder(record), Source::PackageFolder)
        } else if let Some((folder, source)) = &record.display.measured_folder {
            (Some(folder.clone()), *source)
        } else if let Some(folder) = launchers::steam_client_folder(record) {
            (Some(folder), Source::SteamClient)
        } else if let Some(folder) = vendor::rustup_toolchains(record) {
            (Some(folder), Source::RustToolchains)
        } else if let Some(folder) = playstation_runtime_folder(record) {
            (Some(folder), Source::PlayStationRuntime)
        } else {
            (desktop_folder(record), Source::InstallFolder)
        };
        if steam_id.is_some() && record.display.size_source == Some(Source::Steam) && record.display.size_bytes.is_some() {
            return None;
        }
        folder.is_some().then(|| Self {
            app_id: app_id.to_owned(),
            steam_id,
            folder,
            source,
        })
    }
}

pub fn desktop_folder(record: &Record) -> Option<PathBuf> {
    if let Some(path) = &record.display.steam_recovered_folder {
        return inventory::plain_path(path).ok().filter(|resolved| resolved.is_dir()).map(|_| path.clone());
    }
    if let Some(folder) = inventory::winget_portable_folder(record) {
        return Some(folder);
    }
    let root = if record.location.is_some() {
        let root = inventory::registered_folder(record)?;
        if !inventory::is_launch_root(&root, true) {
            let (exe, args, _) = inventory::desktop_command(record)?;
            let exe = inventory::plain_path(&exe).ok()?;
            if !launchers::msys2_command(record, &exe, &args) {
                return None;
            }
        }
        root
    } else {
        let (exe, _, _) = inventory::desktop_command(record)?;
        let root = inventory::derived_location(record.icon.as_deref())
            .or_else(|| inventory::derived_location(Some(&exe)))?;
        let exe = inventory::plain_path(&exe).ok()?;
        let resolved = inventory::plain_path(&root).ok()?;
        if !inventory::within(&exe, &resolved) {
            return None;
        }
        root
    };
    private_measurement_root(&root).then_some(root)
}

fn playstation_runtime_folder(record: &Record) -> Option<PathBuf> {
    const PRODUCT: &str = "{0664B665-622E-490B-87CB-45EF0B52DA46}";
    if !matches!(record.identity, Identity::Desktop { scope: inventory::Scope::Machine, .. })
        || record.msi.as_deref() != Some(PRODUCT)
        || record.name != "PlayStation(R) PC SDK Runtime"
        || record.publisher != "Sony Interactive Entertainment Inc."
    {
        return None;
    }
    // The product's MSI registers PSPC_SDK in CommonAppDataFolder. InstallSource
    // can point at the game that shipped the runtime, which has its own size.
    let root = crate::storage::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramData)?
        .join(r"Sony Interactive Entertainment Inc\PSPC_SDK");
    root.is_dir().then_some(root)
}

pub(super) fn private_measurement_root(root: &Path) -> bool {
    let shared = ["programs", "steam", "steamapps", "common"];
    let installer_cache = [
        "installer2",
        "installshield installation information",
        "package cache",
    ];
    !(root
        .file_name()
        .is_some_and(|name| shared.iter().any(|dir| name.eq_ignore_ascii_case(dir)))
        || root.components().any(|part| {
            installer_cache
                .iter()
                .any(|dir| part.as_os_str().eq_ignore_ascii_case(dir))
        }))
}

const WORKERS: usize = 4;
const TASK_BUDGET: Duration = Duration::from_secs(20);

/// Measures every task on a small worker pool. A task that is cancelled or runs
/// out of its budget reports nothing, so the registry estimate stays on screen.
pub fn measure(
    tasks: Vec<Task>,
    claims: Vec<(String, PathBuf)>,
    stop: &AtomicBool,
    report: impl Fn(&Measured) + Sync,
) -> Vec<Measured> {
    let steam = tasks
        .iter()
        .any(|task| task.steam_id.is_some())
        .then(launchers::steam_libraries)
        .unwrap_or_default();
    let claims: Vec<_> = claims
        .into_iter()
        .filter_map(|(app_id, path)| Some((app_id, inventory::plain_path(&path).ok()?)))
        .collect();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(tasks.len()) {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    let Some(task) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        break;
                    };
                    if let Some(measured) = measure_task(task, &claims, &steam, stop) {
                        report(&measured);
                        results
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(measured);
                    }
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn measure_task(
    task: &Task,
    claims: &[(String, PathBuf)],
    steam: &[PathBuf],
    stop: &AtomicBool,
) -> Option<Measured> {
    let (size_bytes, size_source) = if let Some(bytes) = task
        .steam_id
        .and_then(|id| launchers::steam_size(id, steam))
    {
        (bytes, Source::Steam)
    } else {
        let folder = inventory::plain_path(task.folder.as_ref()?).ok()?;
        let mut exclude: Vec<PathBuf> =
            if matches!(task.source, Source::PackageFolder | Source::DriverStore) {
                Vec::new()
            } else {
                claims
                    .iter()
                    .filter(|(app_id, other)| {
                        &task.app_id != app_id
                            && inventory::within(other, &folder)
                            && !inventory::same_path(other, &folder)
                    })
                    .map(|(_, other)| other.clone())
                    .collect()
            };
        if task.source == Source::SteamClient {
            // Steam libraries, user data and caches are separate from the client.
            exclude.extend([
                "steamapps", "userdata", "appcache", "depotcache", "dumps", "logs", "package", r"config\htmlcache",
            ].map(|relative| folder.join(relative)));
        }
        let bytes = directory_bytes(&folder, &exclude, Instant::now() + TASK_BUDGET, stop)?;
        (bytes, task.source)
    };
    Some(Measured {
        app_id: task.app_id.clone(),
        size_bytes,
        size_source,
    })
}

/// Total file length under `root`, leaving out the folders other apps own.
fn directory_bytes(
    root: &Path,
    exclude: &[PathBuf],
    expires: Instant,
    stop: &AtomicBool,
) -> Option<u64> {
    let mut pending = vec![root.to_owned()];
    let mut bytes = 0u64;
    while let Some(directory) = pending.pop() {
        if stop.load(Ordering::Relaxed) || Instant::now() >= expires {
            return None;
        }
        let metadata = fs::symlink_metadata(&directory).ok()?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !metadata.is_dir() {
            return None;
        }
        for entry in fs::read_dir(directory).ok()? {
            if stop.load(Ordering::Relaxed) || Instant::now() >= expires {
                return None;
            }
            let entry = entry.ok()?;
            let metadata = entry.metadata().ok()?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            if metadata.is_dir() {
                let path = entry.path();
                if !exclude
                    .iter()
                    .any(|other| inventory::same_path(&path, other))
                {
                    pending.push(path);
                }
            } else if metadata.is_file() {
                bytes = bytes.checked_add(metadata.len())?;
            }
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "measures the registered local Alienware Package Manager folder"]
    fn alienware_package_manager_reports_the_size_of_its_own_package() {
        let mut record = inventory::desktop()
            .unwrap()
            .into_iter()
            .find(|record| record.name == "Alienware Command Center Package Manager")
            .unwrap();
        super::super::presentation::enrich(&mut record);
        let task = Task::new("alienware", &record).unwrap();
        let results = measure(vec![task], Vec::new(), &AtomicBool::new(false), |_| {});
        assert!(
            matches!(results.as_slice(), [size] if size.size_bytes >= 1_000_000
            && size.size_source == Source::InstallerFolder)
        );
        assert!(record.display.installed_on.is_some());
        eprintln!(
            "Alienware Package Manager: {} bytes, {:?}",
            results[0].size_bytes, record.display.installed_on
        );
    }

    #[test]
    fn a_folder_measurement_counts_nested_file_lengths_and_respects_cancellation() {
        let root = std::env::temp_dir().join(format!("myle-app-size-{}", uuid::Uuid::new_v4()));
        let nested = root.join("nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("file"), [0; 5]).unwrap();
        fs::write(nested.join("second"), [0; 7]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            directory_bytes(&root, &[], deadline, &AtomicBool::new(false)),
            Some(12)
        );
        assert_eq!(
            directory_bytes(&root, &[], deadline, &AtomicBool::new(true)),
            None
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn temp_root() -> PathBuf {
        std::env::temp_dir().join(format!("myle-app-size-{}", uuid::Uuid::new_v4()))
    }

    fn desktop_record(measured: Option<PathBuf>) -> Record {
        Record {
            identity: Identity::Desktop {
                key: format!("{}\\Task One Fixture", inventory::UNINSTALL),
                scope: inventory::Scope::Machine,
                view: inventory::View::Registry32,
            },
            name: "Fixture".into(),
            publisher: String::new(),
            version: "1".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: inventory::DisplayDetails {
                size_bytes: Some(1024),
                measured_folder: measured.map(|path| (path, Source::InstallFolder)),
                ..Default::default()
            },
        }
    }

    #[test]
    fn a_folder_is_measured_without_the_folders_other_apps_claim() {
        let root = temp_root();
        fs::create_dir_all(root.join("Other")).unwrap();
        fs::write(root.join("file"), [0; 5]).unwrap();
        fs::write(root.join("Other").join("file"), [0; 7]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        assert_eq!(
            directory_bytes(
                &root,
                &[root.join("Other")],
                deadline,
                &AtomicBool::new(false)
            ),
            Some(5)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_registry_estimate_no_longer_prevents_measuring_the_real_folder() {
        let root = temp_root();
        fs::create_dir_all(&root).unwrap();
        let record = desktop_record(Some(root.clone()));
        assert_eq!(record.display.size_bytes, Some(1024));
        assert!(Task::new("app", &record).is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "reads the locally installed Adobe Photoshop 2026 package"]
    fn photoshop_keeps_its_verified_adobe_estimate_and_measures_its_folder() {
        let mut record = inventory::desktop()
            .unwrap()
            .into_iter()
            .find(|record| record.name == "Adobe Photoshop 2026")
            .expect("locally installed Photoshop");
        let reported = record.display.size_bytes.expect("installer estimate");
        super::super::presentation::enrich(&mut record);
        assert_eq!(record.summary().size_source, Some(Source::AdobeInstaller));
        assert_eq!(record.summary().size_bytes, Some(reported));

        let task = Task::new("photoshop", &record).expect("install folder to measure");
        let measured = measure(vec![task], Vec::new(), &AtomicBool::new(false), |_| {});
        let [folder] = measured.as_slice() else {
            panic!("Photoshop folder measurement was unavailable");
        };
        assert_eq!(folder.size_source, Source::InstallFolder);
        assert!(folder.size_bytes > 0);
        eprintln!(
            "Adobe installer: {reported} bytes. App folder: {} bytes.",
            folder.size_bytes
        );
    }

    #[test]
    fn an_app_inside_another_apps_folder_is_still_measured() {
        let root = temp_root();
        let inner = root.join("Inner");
        fs::create_dir_all(&inner).unwrap();
        fs::write(root.join("outer.bin"), [0; 3]).unwrap();
        fs::write(inner.join("inner.bin"), [0; 11]).unwrap();
        let task = |id: &str, folder: &Path| Task {
            app_id: id.into(),
            steam_id: None,
            folder: Some(folder.to_owned()),
            source: Source::InstallFolder,
        };
        let claims = vec![
            ("outer".to_owned(), root.clone()),
            ("inner".to_owned(), inner.clone()),
        ];
        let results = measure(
            vec![task("outer", &root), task("inner", &inner)],
            claims,
            &AtomicBool::new(false),
            |_| {},
        );
        let size = |id: &str| {
            results
                .iter()
                .find(|measured| measured.app_id == id)
                .map(|measured| measured.size_bytes)
        };
        assert_eq!(size("inner"), Some(11));
        assert_eq!(size("outer"), Some(3));
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    #[ignore = "reads installed packages and Steam manifests on this PC"]
    async fn missing_sizes_are_available_from_the_local_installations() {
        let records = super::super::store::installed().await.unwrap();
        let calculator = records
            .iter()
            .find(|record| record.name == "Microsoft.WindowsCalculator")
            .unwrap();
        let task = Task::new("calculator", calculator).unwrap();
        let measured = measure(vec![task], Vec::new(), &AtomicBool::new(false), |_| {});
        assert!(
            matches!(measured.as_slice(), [entry] if entry.size_bytes > 0
            && matches!(entry.size_source, Source::PackageFolder))
        );
        eprintln!("Calculator package: {} bytes", measured[0].size_bytes);

        let steam = launchers::steam_libraries();
        for (app_id, name) in [(1812620, "DSX"), (3240220, "Grand Theft Auto V Enhanced")] {
            let bytes = launchers::steam_size(app_id, &steam).expect(name);
            assert!(bytes > 0);
            eprintln!("{name}: {bytes} bytes");
        }
    }
}
