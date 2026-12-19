//! Official uninstallers and scoped, reviewable cleanup for installed apps.
mod cleanup;
mod cleanup_flow;
mod drivers;
pub(crate) mod elevated;
mod file_backup;
mod history;
mod icons;
mod inventory;
mod launchers;
mod leftovers;
pub(crate) mod monitor;
mod msi_metadata;
mod obs;
mod paths;
mod presentation;
mod queue_approval;
pub(crate) mod relaunch;
mod removal;
mod rules;
mod shortcuts;
mod sizes;
mod start_menu;
pub(crate) mod steam_cleanup;
mod steam_metadata;
mod store;
mod successors;
mod unlisted;
pub(crate) mod vendor;
mod vendor_trust;

/// Uninstall Apps' safe enumeration of a key's values, for the rest of MYLE:
/// winreg's `enum_values` writes past a fixed 2048-character buffer for a
/// longer value name.
pub(crate) use leftovers::{readable_keys, readable_values, safe_values};

use crate::apps::{Jobs, process};
use cleanup::{Candidate, FileIdentity, Finding};
use history::{ChangeSummary, History, Job, JobSummary, Journal, Status};
use inventory::{Identity, InstalledApp, Record};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use successors::Successors;
use tauri::{AppHandle, State, ipc::Channel};
use tauri_plugin_opener::OpenerExt;

#[derive(Default)]
pub struct UninstallState {
    journal: Mutex<()>,
    review: Mutex<Option<Pending>>,
    installed_icons: Mutex<HashMap<String, Vec<icons::Source>>>,
    installed_locations: Mutex<HashMap<String, PathBuf>>,
    installed_sizes: Mutex<SizeScan>,
    running: AtomicBool,
    queue_cancelled: AtomicBool,
    pub monitor: monitor::Monitor,
}

#[derive(Default)]
struct SizeScan {
    id: String,
    cancelled: Arc<AtomicBool>,
    tasks: Vec<sizes::Task>,
    claims: Vec<(String, PathBuf)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|damage| damage.into_inner())
}

struct Active<'a>(&'a AtomicBool);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl UninstallState {
    fn begin(&self) -> Result<Active<'_>, String> {
        self.running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "An uninstall operation is already running.")?;
        Ok(Active(&self.running))
    }

    fn journal(&self) -> Result<Journal, String> {
        let _lock = lock(&self.journal);
        history::load()
    }

    fn edit<T>(&self, update: impl FnOnce(&mut Journal) -> Result<T, String>) -> Result<T, String> {
        let _lock = lock(&self.journal);
        let mut journal = history::load()?;
        let result = update(&mut journal)?;
        history::save(&mut journal)?;
        Ok(result)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    apps: Vec<InstalledApp>,
    desktop_error: Option<String>,
    store_error: Option<String>,
    size_scan_id: String,
}

#[derive(Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Progress {
    /// `index` (from 0) of `total` apps in this run.
    Started { app_name: String, job_id: String, action: UninstallAction, index: usize, total: usize },
    Verifying { job_id: String },
    WaitingForSteam { app_name: String },
    ScanningLeftovers { app_name: String },
    CleaningLeftovers { app_name: String },
    LeftoversFound { job_id: String, total: usize, complete: bool, findings: Vec<cleanup_flow::LiveFinding> },
    LeftoverHandled { job_id: String, key: String, status: cleanup_flow::LiveStatus },
    /// With what the automatic cleanup removed and freed, and what is left for
    /// review (zeros when the app was not removed).
    Finished { job_id: String, status: Status, removed: usize, freed_bytes: u64, review: usize },
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UninstallAction {
    Uninstall,
    Steam,
    SteamEntry,
    LocalFiles,
    /// A force uninstall: the app's entry goes without running its uninstaller.
    Force,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: String,
    pub name: String,
    pub findings: Vec<Finding>,
    #[serde(skip_serializing_if = "Option::is_none")]
    apps: Option<Vec<PreviewApp>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped_apps: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewApp {
    id: String,
    name: String,
    first_finding: usize,
    finding_count: usize,
}

#[derive(Clone, Serialize)]
pub struct ReviewProgress {
    checked: usize,
    total: usize,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupSummary {
    removed: usize,
    already_gone: usize,
    scheduled: usize,
    remaining: usize,
    failed: usize,
    /// The size of what was removed (files and folders the scan measured).
    freed_bytes: u64,
    error: Option<String>,
    preview: Option<Preview>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedCleanup {
    changes: Vec<ChangeSummary>,
    remaining: usize,
    message: Option<String>,
    /// The automatic cleanup's findings that stayed, each with its reason.
    kept: Vec<KeptItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeptItem {
    app: String,
    label: String,
    reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    results: Vec<JobSummary>,
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restore_issue: Option<String>,
}

struct Pending {
    id: String,
    reviews: Vec<PendingReview>,
    stale: bool,
    bulk: bool,
}

struct PendingReview {
    job: Job,
    candidates: Vec<Candidate>,
}

fn revision(record: &Record) -> String {
    revision_with_companion(record, None)
}

fn revision_with_companion(record: &Record, companion: Option<&obs::Companion>) -> String {
    let mut digest = Sha256::new();
    digest.update(serde_json::to_vec(record).expect("installation metadata serializes"));
    if let Some(companion) = companion {
        digest.update([0]);
        digest.update(companion.expected.as_bytes());
    }
    let hash: String = digest.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{}:{hash}", record.identity.id())
}

fn selection_revision(record: &Record) -> String {
    revision_with_companion(record, record.display.obs_companion.as_ref())
}

fn row(record: &Record) -> InstalledApp {
    let mut row = record.summary();
    row.id = selection_revision(record);
    row.can_review_stale = cleanup::stale(record).is_some();
    row.steam_status = launchers::steam_status(record);
    if let Some(companion) = &record.display.obs_companion {
        row.version = companion.version.clone();
        row.registration = "Steam and Windows registrations".into();
    }
    if let Some(app) = &record.display.identity_of {
        row.registration = format!("Package identity of {app}");
    }
    if let Some(path) = vendor::compatibility_file(record) {
        row.size_bytes = std::fs::metadata(&path).ok().map(|file| file.len());
        row.size_source = row.size_bytes.map(|_| sizes::Source::CompatibilityDatabase);
        row.files_location = path.parent().map(Path::to_owned);
    }
    if let Some(path) = &record.display.steam_recovered_folder {
        row.location = Some(path.clone());
    }
    if row.kind == "win32" {
        let steam_local_folder = steam_cleanup::location(record);
        row.steam_local_removal = steam_local_folder.is_some();
        if steam_local_folder.is_some_and(inventory::missing_on_local_drive) {
            row.steam_status = Some(launchers::SteamStatus::NoFiles);
        }
        if row.steam_local_removal {
            row.can_uninstall = !row.protected;
        } else {
            row.can_uninstall &= match row.steam_status {
                Some(launchers::SteamStatus::Installed) => inventory::desktop_command(record).is_some(),
                Some(_) => launchers::registered_steam_uninstall(record),
                None => inventory::desktop_command(record).is_some() || record.winget.is_some() || vendor::supported(record),
            };
        }
    }
    row.can_uninstall &= !row.can_review_stale && !row.component;
    if matches!(record.identity, Identity::ObsFolder { .. } | Identity::Folder { .. }) {
        row.local_folder_removal = true;
        row.can_uninstall = true;
    }
    row.can_force = forceable(record, row.can_uninstall);
    row
}

/// Force uninstall (spec §2) is offered for an entry of Windows' installed
/// list that is neither protected nor a component, when MYLE has no
/// uninstaller it can run for it or the registered one's file is missing.
/// Windows Installer products (their registration lives in Windows Installer
/// itself), Steam games, Store apps and MYLE's folder removals keep their own
/// actions.
fn forceable(record: &Record, can_uninstall: bool) -> bool {
    let uninstaller_missing = || {
        record
            .command
            .as_deref()
            .and_then(inventory::parse_command)
            .is_some_and(|(exe, _)| inventory::missing_on_local_drive(&exe))
    };
    matches!(record.identity, Identity::Desktop { .. })
        && !record.protected
        && !record.display.component
        && record.msi.is_none()
        && launchers::steam_id(record).is_none()
        && (!can_uninstall || uninstaller_missing())
}

async fn background<T: Send + 'static>(
    task: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| e.to_string())?
}

/// The installation `id` names. First the exact entry the page showed, and, when
/// an app rewrote its own Uninstall key (or one of its enriched fields moved
/// since the page loaded), the same registration with newer metadata. The
/// uninstall itself still re-checks that registration (`current`) before it
/// starts anything, so this only saves the page from dead-ending.
fn find_selected<'a>(records: &'a [Record], id: &str) -> Option<&'a Record> {
    let (identity, hash) = id.rsplit_once(':')?;
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut matches = records.iter().filter(|record| {
        !record.display.component && record.identity.id() == identity
    });
    let first = matches.next()?;
    match matches.next() {
        None => Some(first),
        Some(second) => std::iter::once(first).chain(std::iter::once(second)).chain(matches)
            .find(|record| selection_revision(record) == id),
    }
}

async fn selected(id: &str) -> Result<Record, String> {
    let (records, error) = if id.starts_with("store:") {
        (store::installed().await?, None)
    } else {
        let unlisted = id.starts_with("folder:");
        let scan = background(move || {
            let mut scan = inventory::scan_desktop();
            if unlisted && scan.error.is_none() {
                scan.records = unlisted::records(&scan.records);
            }
            Ok(scan)
        })
        .await?;
        (scan.records, scan.error)
    };
    find_selected(&records, id).cloned().ok_or_else(|| {
        error.unwrap_or_else(|| "This installation is no longer listed. Refresh the installed apps list.".into())
    })
}

async fn current(record: &Record) -> Result<Option<Record>, String> {
    if launchers::steam_id(record).is_some() || matches!(record.identity, Identity::ObsFolder { .. }) {
        let identity = record.identity.clone();
        return background(move || {
            Ok(inventory::desktop()?
                .into_iter()
                .find(|r| r.identity == identity))
        })
        .await;
    }
    match &record.identity {
        Identity::Desktop { .. } => {
            let identity = record.identity.clone();
            background(move || inventory::read_desktop(&identity)).await
        }
        Identity::Folder { .. } => {
            let identity = record.identity.clone();
            background(move || Ok(unlisted::records(&inventory::desktop()?).into_iter().find(|r| r.identity == identity))).await
        }
        Identity::Store { .. } => Ok(store::list()
            .await?
            .into_iter()
            .find(|r| r.identity == record.identity)),
        Identity::Steam { .. } => unreachable!("Steam records have an App ID"),
        Identity::ObsFolder { .. } => unreachable!("OBS folders use the refreshed inventory"),
    }
}

async fn verified_gone(record: &Record) -> Result<bool, String> {
    match &record.identity {
        Identity::Store { .. } => Ok(current(record).await?.is_none()),
        Identity::Desktop { .. } | Identity::Steam { .. } | Identity::ObsFolder { .. } | Identity::Folder { .. } => {
            let record = record.clone();
            background(move || history::desktop_absent(&record)).await
        }
    }
}

/// "Is the app still gone?", asked before each leftover changes. A Store
/// app's full check lists every package through PowerShell (a second or two),
/// so it runs once per app; each later check reads the per-user package
/// repository, which sees a reinstall of any version at once. A desktop
/// app's check is a Registry read and runs every time.
#[derive(Default)]
pub(super) struct GoneCheck {
    confirmed: HashSet<String>,
    /// Full checks run, for the tests that count them.
    pub(super) full_checks: usize,
}

impl GoneCheck {
    pub(super) async fn still_gone(&mut self, job_id: &str, record: &Record) -> Result<bool, String> {
        if let Identity::Store { package } = &record.identity
            && self.confirmed.contains(job_id)
        {
            let package = package.clone();
            return background(move || store::registered_family(&package).map(|found| !found)).await;
        }
        self.full_checks += 1;
        let gone = verified_gone(record).await?;
        if gone {
            self.confirmed.insert(job_id.to_owned());
        }
        Ok(gone)
    }
}

#[tauri::command]
pub async fn uninstall_list(
    state: State<'_, UninstallState>,
    on_desktop: Channel<Vec<InstalledApp>>,
) -> Result<Inventory, String> {
    let desktop = background(move || {
        let mut scan = inventory::scan_desktop();
        if scan.error.is_none() {
            let rows = scan.records.iter().map(|record| {
                let mut app = record.summary();
                app.id = selection_revision(record);
                app.can_uninstall = false;
                app.can_force = false;
                app.can_review_stale = false;
                app.has_icon = false;
                app
            }).collect();
            let _ = on_desktop.send(rows);
        }
        // Only against a complete list: a folder must not look unclaimed because its app could not be read.
        if scan.error.is_none() {
            let unlisted = unlisted::records(&scan.records);
            scan.records.extend(unlisted);
        }
        Ok(scan)
    });
    let (desktop, store) = tokio::join!(desktop, store::installed());
    let inventory::DesktopScan { mut records, error: desktop_error, .. } = desktop?;
    let store_error = match store {
        Ok(packages) => {
            records.extend(packages);
            None
        }
        Err(e) => Some(e),
    };
    inventory::mark_identity_packages(&mut records);
    records.sort_by_cached_key(|r| (r.display_name().to_lowercase(), r.identity.id()));
    let (apps, icons, sizes) = background(move || {
        let steam_folders = launchers::untracked_steam_folders(&records, &launchers::steam_libraries());
        let (mut apps, icons, mut sizes) = assemble_inventory(records);
        for folder in steam_folders {
            sizes.tasks.push(sizes::Task::steam_folder(&folder.id, folder.path.clone()));
            sizes.claims.push((folder.id.clone(), folder.path.clone()));
            apps.push(folder.summary());
        }
        Ok((apps, icons, sizes))
    })
    .await?;
    *lock(&state.installed_icons) = icons;
    *lock(&state.installed_locations) = install_locations(&apps).collect();
    let size_scan_id = sizes.id.clone();
    let mut active_scan = lock(&state.installed_sizes);
    active_scan.cancelled.store(true, Ordering::Relaxed);
    *active_scan = sizes;
    Ok(Inventory {
        apps,
        desktop_error,
        store_error,
        size_scan_id,
    })
}

fn assemble_inventory(
    records: Vec<Record>,
) -> (
    Vec<InstalledApp>,
    HashMap<String, Vec<icons::Source>>,
    SizeScan,
) {
    let driver_packages = drivers::installed();
    let start_menu = start_menu::StartMenu::read();
    let products: HashSet<_> = records.iter().filter_map(|record| record.msi.clone()).collect();
    let mut icons = HashMap::new();
    let mut sizes = SizeScan {
        id: uuid::Uuid::new_v4().to_string(),
        ..SizeScan::default()
    };
    let mut tasks_with_estimate = Vec::new();
    let mut apps: Vec<_> = records
        .into_iter()
        .map(|mut record| {
            let mut icon_sources = presentation::enrich(&mut record);
            let additional = start_menu.icons(&record);
            if !additional.is_empty() {
                let position = usize::from(record.display.icon.is_some()).min(icon_sources.len());
                icon_sources.splice(position..position, additional);
            }
            drivers::enrich(&mut record, &driver_packages, &mut icon_sources);
            let mut app = row(&record);
            app.has_icon = !icon_sources.is_empty();
            if let Some(task) = sizes::Task::new(&app.id, &record) {
                app.size_pending = true;
                if app.size_bytes.is_some() {
                    tasks_with_estimate.push(task);
                } else {
                    sizes.tasks.push(task);
                }
            }
            if !matches!(record.identity, Identity::Store { .. })
                && let Some(path) = record
                    .display
                    .measured_folder
                    .as_ref()
                    .map(|(path, _)| path.clone())
                    .or_else(|| {
                        inventory::registered_folder(&record)
                            .filter(|root| inventory::is_launch_root(root, true))
                    })
                    .or_else(|| inventory::derived_location(record.icon.as_deref()))
                    .or_else(|| record.display.browsable_folder.clone())
            {
                sizes.claims.push((app.id.clone(), path));
            }
            if app.has_icon {
                icons.insert(app.id.clone(), icon_sources);
            }
            app
        })
        .collect();
    for (app, icon) in start_menu.discovered_apps(&apps, &sizes.claims, &products) {
        icons.insert(app.id.clone(), vec![icon]);
        apps.push(app);
    }
    sizes.tasks.extend(tasks_with_estimate);
    for package in driver_packages {
        let mut app = package.summary();
        app.size_pending = true;
        icons.insert(app.id.clone(), vec![package.icon()]);
        sizes
            .tasks
            .push(sizes::Task::driver(&app.id, package.folder().to_owned()));
        apps.push(app);
    }
    (apps, icons, sizes)
}

#[tauri::command]
pub async fn uninstall_sizes(
    size_scan_id: String,
    skip: Option<HashSet<String>>,
    on_measured: Channel<sizes::Measured>,
    state: State<'_, UninstallState>,
) -> Result<Vec<sizes::Measured>, String> {
    let (mut tasks, claims, cancelled) = {
        let mut scan = lock(&state.installed_sizes);
        if scan.id != size_scan_id {
            return Ok(Vec::new());
        }
        (
            std::mem::take(&mut scan.tasks),
            std::mem::take(&mut scan.claims),
            Arc::clone(&scan.cancelled),
        )
    };
    // Sizes the page measured recently and still shows.
    if let Some(skip) = skip {
        tasks.retain(|task| !skip.contains(task.app_id()));
    }
    if tasks.is_empty() {
        return Ok(Vec::new());
    }
    background(move || {
        Ok(sizes::measure(tasks, claims, &cancelled, |result| {
            let _ = on_measured.send(result.clone());
        }))
    })
    .await
}

#[tauri::command]
pub async fn uninstall_icon(
    app_id: String,
    state: State<'_, UninstallState>,
) -> Result<Option<String>, String> {
    static ICON_WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let source = lock(&state.installed_icons).get(&app_id).cloned();
    let Some(source) = source else {
        return Ok(None);
    };
    let _worker = ICON_WORKERS.acquire().await.map_err(|e| e.to_string())?;
    background(move || Ok(source.iter().find_map(icons::Source::read))).await
}

fn install_locations(apps: &[InstalledApp]) -> impl Iterator<Item = (String, PathBuf)> + '_ {
    apps.iter().filter_map(|app| {
        let path = app.location.as_ref().or(app.files_location.as_ref())?;
        Some((app.id.clone(), path.clone()))
    })
}

fn installation_folder(path: &Path) -> Result<&Path, String> {
    let resolved = inventory::plain_path(path)
        .map_err(|_| "The installation location is no longer available or can't be accessed.")?;
    if resolved.is_dir() {
        return Ok(path);
    }
    if resolved.is_file()
        && let Some(parent) = path.parent()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && inventory::local_path(parent).is_some()
    {
        return Ok(parent);
    }
    Err("This installation doesn't have a folder MYLE can open.".into())
}

#[tauri::command]
pub async fn uninstall_open_folder(
    app_id: String,
    state: State<'_, UninstallState>,
) -> Result<(), String> {
    let path = lock(&state.installed_locations)
        .get(&app_id)
        .cloned()
        .ok_or("Refresh the installed apps list and try again.")?;
    background(move || {
        let folder = installation_folder(&path)?;
        tauri_plugin_opener::open_path(folder, None::<&str>).map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn uninstall_registered_drivers(
    app_id: String,
) -> Result<Vec<leftovers::system::DriverDetail>, String> {
    static DRIVER_SCAN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _scan = DRIVER_SCAN.acquire().await.map_err(|error| error.to_string())?;
    background(move || registered_drivers_for_app(&app_id, inventory::desktop()?)).await
}

fn registered_drivers_for_app(
    app_id: &str,
    mut apps: Vec<Record>,
) -> Result<Vec<leftovers::system::DriverDetail>, String> {
    let index = apps.iter().position(|record| {
        matches!(record.identity, Identity::Desktop { .. }) && selection_revision(record) == app_id
    });
    let record = apps.swap_remove(index.ok_or(
        "This installation changed. Refresh Installed Apps and choose it again.",
    )?);
    leftovers::registered_drivers(&record, &apps)
}

fn new_job(record: Record, status: Status, message: &str) -> Job {
    let root_id = cleanup::installation_root(&record).map(|(_, id)| id);
    Job {
        id: uuid::Uuid::new_v4().simple().to_string(),
        at: history::now(),
        boot_record: None,
        status,
        message: message.into(),
        code: None,
        record,
        root_id,
        uninstaller: None,
        display_name: None,
        evidence: None,
        auto_cleanup: false,
    }
}

enum Launch {
    Desktop {
        exe: PathBuf,
        args: Vec<std::ffi::OsString>,
        file_id: Option<FileIdentity>,
        launcher: Option<launchers::Launcher>,
        work_dir: Option<PathBuf>,
        msi: Option<(String, inventory::Scope)>,
        allow_elevation: bool,
    },
    Store(String),
    Vendor(Record),
    SteamLocal { record: Record, folder: Option<FileIdentity> },
    ObsFolder { id: FileIdentity, expected: String },
    /// An unlisted program's folder; one for all users goes through the administrator helper.
    Folder { scope: inventory::Scope, id: FileIdentity, expected: String },
}

fn direct_launch(record: &Record) -> Option<Launch> {
    let (exe, args, launcher) = inventory::desktop_command(record)?;
    let file_id = cleanup::file_identity(&exe).ok()?;
    let work_dir = inventory::plain_path(&exe)
        .ok()
        .filter(|resolved| launchers::visual_studio_command(record, resolved, &args))
        .and_then(|_| {
            process::system32("msiexec.exe")
                .parent()
                .map(std::path::Path::to_path_buf)
        });
    Some(Launch::Desktop {
        exe,
        args,
        file_id: Some(file_id),
        launcher,
        work_dir,
        msi: None,
        allow_elevation: !launchers::is_msys2(record),
    })
}

async fn launch_plan(record: &Record) -> Result<Option<Launch>, String> {
    if record.protected {
        return Err("Windows or MYLE protects this installation.".into());
    }
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return Ok(None);
    }
    if launchers::steam_id(record).is_some() {
        let record = record.clone();
        return background(move || {
            if let Some(path) = steam_cleanup::location(&record) {
                let folder = if inventory::missing_on_local_drive(path) { None }
                    else { Some(cleanup::file_identity(path)?) };
                return Ok(Some(Launch::SteamLocal { record, folder }));
            }
            Ok((launchers::verified_steam_installation(&record) || launchers::registered_steam_uninstall(&record))
                .then(|| direct_launch(&record))
                .flatten())
        }).await;
    }
    match &record.identity {
        Identity::Store { package } => Ok(Some(Launch::Store(package.clone()))),
        Identity::Steam { .. } => unreachable!("Steam records have an App ID"),
        Identity::ObsFolder { root } => Ok(Some(Launch::ObsFolder { id: cleanup::file_identity(root)?, expected: revision(record) })),
        Identity::Folder { scope, root } => {
            Ok(Some(Launch::Folder { scope: *scope, id: cleanup::file_identity(root)?, expected: revision(record) }))
        }
        Identity::Desktop { scope, .. } => {
            if let Some(product) = &record.msi {
                let selected = record.clone();
                let Some(confirmed_scope) =
                    background(move || msi_metadata::uninstall_scope(&selected)).await?
                else {
                    return Ok(None);
                };
                return Ok(Some(Launch::Desktop {
                    exe: process::system32("msiexec.exe"),
                    args: ["/x", product, "/norestart"]
                        .into_iter()
                        .map(Into::into)
                        .collect(),
                    file_id: None,
                    launcher: None,
                    work_dir: None,
                    msi: Some((product.clone(), confirmed_scope)),
                    allow_elevation: confirmed_scope == inventory::Scope::Machine,
                }));
            }
            if vendor::supported(record) {
                return Ok(Some(Launch::Vendor(record.clone())));
            }
            if let Some(launch) = direct_launch(record) {
                return Ok(Some(launch));
            }
            let Some(package) = record.winget.as_ref() else {
                return Ok(None);
            };
            let package = package.clone();
            let scope = *scope;
            let unique = background(move || Ok(inventory::desktop()?.iter().filter(|candidate| {
                matches!(candidate.identity, Identity::Desktop { scope: candidate_scope, .. } if candidate_scope == scope)
                    && candidate.winget.as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&package))
            }).count() == 1)).await?;
            if !unique {
                return Ok(None);
            }
            Ok(inventory::winget_command(record)
                .await
                .map(|(exe, args)| Launch::Desktop {
                    exe,
                    args,
                    file_id: None,
                    launcher: None,
                    work_dir: None,
                    msi: None,
                    allow_elevation: false,
                }))
        }
    }
}

enum RunResult {
    /// The exit code, and what the program may have left running.
    Process(i32, Option<Successors>),
    SteamLocal(steam_cleanup::Removed),
}

async fn run(launch: Launch, queue: Option<(&mut queue_approval::Approval, &Record)>) -> Result<RunResult, String> {
    let code = match launch {
        Launch::Store(package) => store::remove(&package).await,
        Launch::Vendor(record) => vendor::run(record, queue.map(|(approval, _)| approval)).await,
        Launch::ObsFolder { id, expected } => vendor::remove_obs_folder(id, expected, queue.map(|(approval, _)| approval)).await,
        Launch::Folder { scope: inventory::Scope::Machine, id, expected } => vendor::remove_folder(id, expected, queue.map(|(approval, _)| approval)).await,
        Launch::Folder { scope: inventory::Scope::User, id, expected } => background(move || unlisted::recycle(&id, &expected)).await,
        Launch::SteamLocal { record, folder } => match steam_cleanup::remove(record, folder, queue.map(|(approval, _)| approval)).await {
            Ok(removed) => return Ok(RunResult::SteamLocal(removed)),
            Err(error) if error == crate::elevated_pipe::DECLINED => Ok(process::ERROR_CANCELLED),
            Err(error) => Err(error),
        },
        Launch::Desktop {
            exe,
            args,
            file_id,
            launcher,
            work_dir,
            msi,
            allow_elevation,
        } => {
            let mut queue = queue;
            if let Some((product, scope)) = msi.as_ref() {
                let product = product.clone();
                if background(move || inventory::msi_contexts(&product)).await? != [*scope] {
                    return Err(
                        "The Windows Installer context changed. Refresh Installed Apps.".into(),
                    );
                }
                // A machine-wide MSI may ask for Windows Installer elevation
                // after msiexec starts. Route the verified product through the
                // queue's helper before that separate prompt can happen.
                if *scope == inventory::Scope::Machine && let Some((approval, record)) = queue.as_mut() {
                    let request = vendor::queued_desktop(record)
                        .ok_or("Run this Windows Installer product on its own.")?;
                    return approval.vendor(request).await.map(|code| RunResult::Process(code, None));
                }
            }
            if file_id.is_none()
                && exe
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case("winget.exe"))
                && inventory::winget_alias().as_ref() != Some(&exe)
            {
                return Err("The Microsoft Desktop App Installer alias changed.".into());
            }
            let held = file_id
                .as_ref()
                .map(|before| cleanup::hold_uninstaller(&exe, before))
                .transpose()?;
            let mut command = tokio::process::Command::new(&exe);
            // A route change or application exit does not terminate a vendor uninstaller.
            command.args(&args).stdin(std::process::Stdio::null());
            if let Some(dir) = work_dir.as_deref().or_else(|| exe.parent()) {
                command.current_dir(dir);
            }
            let child = command.spawn();
            if child
                .as_ref()
                .is_err_and(|error| error.raw_os_error() == Some(process::ERROR_ELEVATION_REQUIRED))
                && launcher.is_none()
                && allow_elevation
                && (file_id.is_some() || exe == process::system32("msiexec.exe"))
            {
                if let Some((queue, record)) = queue {
                    // This queue never opens a second runas prompt for arbitrary
                    // registered commands. Only verified native recipes share it.
                    drop(held);
                    return match vendor::queued_desktop(record) {
                        Some(request) => queue.vendor(request).await.map(|code| RunResult::Process(code, None)),
                        None => Err("This uninstaller needs administrator approval and must be run on its own.".into()),
                    };
                }
                let args = args
                    .iter()
                    .map(|arg| arg.to_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .ok_or("Windows could not verify the administrator arguments.")?;
                return background(move || {
                    use crate::windows_optimization::elevated::{
                        ElevatedProcessOutcome, run_with_prompt,
                    };
                    let _com = crate::disk_analyzer::delete::Com::init();
                    let mut successors = None;
                    let ended = run_with_prompt(&exe, &args, true, work_dir.as_deref(), |pid| {
                        successors = Successors::of(pid);
                        drop(held);
                    })?;
                    if let Some(successors) = &mut successors {
                        successors.root_ended();
                    }
                    let code = match ended {
                        ElevatedProcessOutcome::Exited(code) => code as i32,
                        ElevatedProcessOutcome::Cancelled => process::ERROR_CANCELLED,
                        ElevatedProcessOutcome::NeedsAdmin => process::ERROR_ELEVATION_REQUIRED,
                    };
                    Ok(RunResult::Process(code, successors))
                })
                .await;
            }
            // Let the vendor remove its own executable after Windows starts it.
            drop(held);
            let status = match child {
                Ok(_) if launcher.is_some() => return Ok(RunResult::Process(0, None)),
                Ok(mut child) => {
                    let mut successors = child.id().and_then(Successors::of);
                    let status = child.wait().await;
                    if let Some(successors) = &mut successors {
                        successors.root_ended();
                    }
                    if let Ok(status) = &status {
                        return Ok(RunResult::Process(status.code().unwrap_or(-1), successors));
                    }
                    status
                }
                Err(error) => Err(error),
            };
            match status {
                Ok(status) => Ok(status.code().unwrap_or(-1)),
                Err(e) if e.raw_os_error() == Some(process::ERROR_ELEVATION_REQUIRED) => {
                    Ok(process::ERROR_ELEVATION_REQUIRED)
                }
                Err(e) if e.raw_os_error() == Some(process::ERROR_CANCELLED) => {
                    Ok(process::ERROR_CANCELLED)
                }
                Err(e) => Err(e.to_string()),
            }
        }
    }?;
    Ok(RunResult::Process(code, None))
}

fn outcome(code: i32, verified: Option<bool>) -> (Status, String) {
    match code {
        1602 | process::ERROR_CANCELLED => {
            (Status::Cancelled, "The uninstaller was cancelled.".into())
        }
        1641 | 3010 => (
            Status::RebootRequired,
            "Restart Windows, then verify the installation again.".into(),
        ),
        process::ERROR_ELEVATION_REQUIRED => (
            Status::NeedsSettings,
            "Windows did not grant the permissions required to start this uninstaller.".into(),
        ),
        0 => match verified {
            Some(true) => (
                Status::Removed,
                "Windows no longer lists this installation.".into(),
            ),
            Some(false) => (
                Status::StillInstalled,
                "The selected installation still appears to be present.".into(),
            ),
            None => (
                Status::VerificationUnavailable,
                "Windows could not verify the removal. Cleanup is paused.".into(),
            ),
        },
        code => (Status::Failed, format!("The uninstaller returned {code}.")),
    }
}

/// How one app of a run is to be removed.
struct RunOptions {
    queued: bool,
    local_removal: bool,
    steam_entry_only: bool,
    auto_cleanup: bool,
    /// Force uninstall: the app's entry goes instead of its uninstaller running.
    force: bool,
    /// Its place in the run (from 0), and the run's length.
    index: usize,
    total: usize,
}

enum ExecuteError {
    BeforeStart(String),
    Blocking(String),
}

impl From<String> for ExecuteError {
    fn from(message: String) -> Self {
        Self::Blocking(message)
    }
}

impl ExecuteError {
    fn message(self) -> String {
        match self {
            Self::BeforeStart(message) | Self::Blocking(message) => message,
        }
    }
}

impl BatchResult {
    fn record_attempt(&mut self, app_id: &str, result: Result<Option<JobSummary>, ExecuteError>) -> bool {
        match result {
            Ok(Some(job)) => self.results.push(job),
            Ok(None) => return false,
            Err(ExecuteError::BeforeStart(message)) => self.results.push(JobSummary::not_started(app_id, message)),
            Err(ExecuteError::Blocking(message)) => {
                self.error = Some(message);
                return false;
            }
        }
        true
    }
}

/// Uninstalls one app of a run. `approval` is the run's administrator
/// approval: machine-wide leftovers go through the helper with it.
async fn execute(
    app_id: &str,
    state: &UninstallState,
    on_event: &Channel<Progress>,
    options: &RunOptions,
    approval: &mut elevated::CleanupApproval,
) -> Result<Option<JobSummary>, ExecuteError> {
    let record = selected(app_id).await.map_err(ExecuteError::BeforeStart)?;
    if options.force {
        let mut result = execute_force(record, state, on_event, options, approval).await?;
        result.app_id = Some(app_id.to_owned());
        return Ok(Some(result));
    }
    if launchers::creative_cloud_desktop(&record) {
        let target = record.clone();
        background(move || check_adobe_dependencies(&target)).await.map_err(ExecuteError::BeforeStart)?;
    }
    let launch = launch_plan(&record).await.map_err(ExecuteError::BeforeStart)?;
    let local_steam = matches!(launch, Some(Launch::SteamLocal { .. }));
    let obs_folder = matches!(launch, Some(Launch::ObsFolder { .. }));
    let program_folder = matches!(launch, Some(Launch::Folder { .. }));
    if (local_steam || obs_folder || program_folder) != options.local_removal {
        return Err(ExecuteError::BeforeStart("The local installation changed. Refresh Installed Apps and confirm the current uninstall action.".into()));
    }
    if options.steam_entry_only && !matches!(launch, Some(Launch::SteamLocal { folder: None, .. })) {
        return Err(ExecuteError::BeforeStart("The local Steam files changed. Refresh Installed Apps and choose the current action.".into()));
    }
    let boot_record = if launch.is_some() && !local_steam {
        history::boot_record().await
    } else {
        None
    };
    let display_name = record.display.name.clone();
    let mut job = new_job(record, Status::Running, "Waiting for the uninstaller.");
    if let Some(Launch::Folder { scope: inventory::Scope::User, id, .. }) = &launch {
        job.root_id = Some(id.clone());
    }
    job.display_name = display_name;
    job.boot_record = boot_record;
    job.auto_cleanup = options.auto_cleanup;
    if launch.is_some() && !obs_folder && !steam_cleanup::cache_folder(&job.record) {
        let subject = job.record.clone();
        job.evidence = Some(background(move || Ok(leftovers::Evidence::capture(&subject))).await?);
    }
    if let Some(Launch::Desktop {
        exe,
        file_id: Some(id),
        launcher: None,
        ..
    }) = &launch
    {
        job.uninstaller = Some((exe.clone(), id.clone()));
    }
    if options.queued && state.queue_cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    if current(&job.record)
        .await?
        .is_none_or(|found| !found.same_registration(&job.record))
    {
        return Err(ExecuteError::BeforeStart("The installation changed before the uninstaller could start.".into()));
    }
    state.edit(|journal| {
        journal.jobs.push(job.clone());
        Ok(())
    })?;
    let action = match &launch {
        Some(Launch::Desktop { launcher: Some(launchers::Launcher::Steam), .. }) => UninstallAction::Steam,
        Some(Launch::SteamLocal { folder: None, .. }) => UninstallAction::SteamEntry,
        Some(Launch::SteamLocal { .. } | Launch::ObsFolder { .. } | Launch::Folder { .. }) => UninstallAction::LocalFiles,
        _ => UninstallAction::Uninstall,
    };
    let _ = on_event.send(Progress::Started {
        app_name: job.name().to_owned(),
        job_id: job.id.clone(),
        action,
        index: options.index,
        total: options.total,
    });

    let launcher = match &launch {
        Some(Launch::Desktop { launcher, .. }) => *launcher,
        _ => None,
    };
    (job.status, job.message) = match launch {
        None => (
            Status::NeedsSettings,
            if crate::elevated_pipe::is_elevated(std::process::id()) {
                "Open MYLE normally before running an uninstaller."
            } else {
                "MYLE could not verify an uninstaller for this installation."
            }
            .into(),
        ),
        Some(launch) => match run(launch, approval.queue.as_mut().map(|queue| (queue, &job.record))).await {
            Ok(mut result) => {
                let (code, successors) = match &mut result {
                    RunResult::Process(code, successors) => (*code, successors.take()),
                    RunResult::SteamLocal(_) => (0, None),
                };
                job.code = Some(code);
                let verified = if code == 0 {
                    // The window the user answers may belong to a copy the
                    // uninstaller started before it ended (NSIS).
                    let handed_over = match successors {
                        Some(successors) => successors::wait(
                            successors,
                            || {
                                let record = job.record.clone();
                                async move { verified_gone(&record).await.is_ok_and(|gone| gone) }
                            },
                            || options.queued && state.queue_cancelled.load(Ordering::Acquire),
                        )
                        .await,
                        None => false,
                    };
                    let is_steam = launcher == Some(launchers::Launcher::Steam);
                    let _ = on_event.send(if is_steam {
                        Progress::WaitingForSteam { app_name: job.name().to_owned() }
                    } else {
                        Progress::Verifying { job_id: job.id.clone() }
                    });
                    // Give a launcher that delegates to another process a bounded
                    // opportunity to update the installed-app inventory.
                    let attempts = if is_steam { 45 } else if handed_over { 6 } else { 20 };
                    let mut confirmed = verified_gone(&job.record).await;
                    for _ in 0..attempts {
                        if confirmed.as_ref().is_ok_and(|gone| *gone)
                            || (options.queued && state.queue_cancelled.load(Ordering::Acquire))
                        {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(650)).await;
                        confirmed = verified_gone(&job.record).await;
                    }
                    confirmed.ok()
                } else {
                    None
                };
                let (status, mut message) = outcome(code, verified);
                if status == Status::Removed && let RunResult::SteamLocal(removed) = result {
                    message = removed.message().into();
                }
                (status, message)
            }
            Err(e) => (
                Status::Failed,
                format!("Could not run the uninstaller: {e}"),
            ),
        },
    };
    if obs_folder && job.status == Status::Removed {
        job.message = "MYLE moved this OBS installation folder to the Recycle Bin.".into();
    }
    if program_folder && job.status == Status::Removed {
        job.message = "MYLE moved this program's folder to the Recycle Bin.".into();
    }
    if job.status == Status::StillInstalled && job.code == Some(0) {
        let target = job.record.clone();
        if let Ok(Some(message)) = background(move || Ok(vendor_exit_message(&target))).await {
            job.message = message;
        }
    }
    if job.status == Status::StillInstalled
        && let Some(launcher) = launcher
    {
        job.status = Status::AwaitingLauncher;
        job.message = format!(
            "Finish uninstalling in {}, then check the uninstall status here.",
            launcher.name()
        );
    }
    let mut result = conclude(job, state, on_event, options, approval).await?;
    result.app_id = Some(app_id.to_owned());
    Ok(Some(result))
}

fn check_adobe_dependencies(record: &Record) -> Result<(), String> {
    if !launchers::creative_cloud_desktop(record) {
        return Ok(());
    }
    let scan = inventory::scan_desktop();
    if let Some(error) = scan.error {
        return Err(format!("MYLE could not check which Adobe apps still need Creative Cloud. {error}"));
    }
    let mut products = launchers::creative_cloud_products(&scan.records);
    if products.is_empty() {
        return Ok(());
    }
    products.sort_unstable();
    products.dedup();
    let listed = products.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
    let extra = if products.len() > 3 { " and other Adobe apps" } else { "" };
    Err(format!("Remove these Adobe apps before Creative Cloud: {listed}{extra}."))
}

fn vendor_exit_message(record: &Record) -> Option<String> {
    if vendor::blancco_product(record).is_some() {
        return Some("Windows Installer still lists the Blancco product after the uninstaller returned 0. Check Windows Installer details or retry this app on its own.".into());
    }
    let (exe, args) = inventory::parse_registered_command(record.command.as_deref()?)?;
    let resolved = inventory::plain_path(&exe).ok()?;
    launchers::adobe_command(record, &resolved, &args).then(|| {
        "Adobe returned exit code 0 and still lists this app. Open Creative Cloud, go to Apps, and uninstall this product there.".into()
    })
}

fn order_uninstall_queue(apps: &mut [String]) {
    // Keep the relative order of everything else, including unsuccessful
    // Adobe items. A live dependency check runs even if their attempt failed.
    apps.sort_by_key(|app| launchers::creative_cloud_app_id(app));
}

/// Saves how a run's job ended and, when the app was removed, scans for what
/// it left and cleans it (`cleanup_flow::finish`). A job that was cancelled,
/// failed or is still installed gets no scan.
async fn conclude(
    job: Job,
    state: &UninstallState,
    on_event: &Channel<Progress>,
    options: &RunOptions,
    approval: &mut elevated::CleanupApproval,
) -> Result<JobSummary, String> {
    state.edit(|journal| {
        let saved = journal
            .jobs
            .iter_mut()
            .find(|p| p.id == job.id)
            .ok_or("The history item is missing.")?;
        *saved = job.clone();
        Ok(())
    })?;
    let mut result = JobSummary::from(&job);
    if job.status == Status::Removed {
        result.cleanup = Some(cleanup_flow::finish(state, &job, Some(on_event), !options.queued, Some(approval)).await);
    }
    let cleanup = result.cleanup.as_ref();
    let _ = on_event.send(Progress::Finished {
        job_id: job.id.clone(),
        status: job.status,
        removed: cleanup.map_or(0, |cleanup| cleanup.removed),
        freed_bytes: cleanup.map_or(0, |cleanup| cleanup.freed_bytes),
        review: cleanup.map_or(0, |cleanup| cleanup.remaining),
    });
    Ok(result)
}

const FORCE_UNAVAILABLE: &str =
    "Force uninstall is only for an installation whose uninstaller is missing or can't run. Refresh Installed Apps.";

/// Force uninstall (spec §2): the uninstaller is not run. The app's entry in
/// Windows' installed list is its first finding (Explicit, removed with its
/// exact backup; a machine-wide one through the administrator helper), then
/// the same scan and cleanup as after any verified uninstall. Evidence is
/// captured first, while the entry still says where the app was.
async fn execute_force(
    record: Record,
    state: &UninstallState,
    on_event: &Channel<Progress>,
    options: &RunOptions,
    approval: &mut elevated::CleanupApproval,
) -> Result<JobSummary, String> {
    if options.queued || options.local_removal || options.steam_entry_only {
        return Err(FORCE_UNAVAILABLE.into());
    }
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return Err("Open MYLE normally before a force uninstall.".into());
    }
    let checked = record.clone();
    if !background(move || Ok(row(&checked).can_force)).await? {
        return Err(FORCE_UNAVAILABLE.into());
    }
    let entry = cleanup_flow::entry_finding(&record).ok_or(FORCE_UNAVAILABLE)?;
    let boot_record = history::boot_record().await;
    let display_name = record.display.name.clone();
    let mut job = new_job(record, Status::Running, "Removing the installation's entry from Windows.");
    job.display_name = display_name;
    job.boot_record = boot_record;
    job.auto_cleanup = options.auto_cleanup;
    let subject = job.record.clone();
    job.evidence = Some(background(move || Ok(leftovers::Evidence::capture(&subject))).await?);
    if current(&job.record)
        .await?
        .is_none_or(|found| !found.same_registration(&job.record))
    {
        return Err("The installation changed before MYLE could remove it.".into());
    }
    state.edit(|journal| {
        journal.jobs.push(job.clone());
        Ok(())
    })?;
    let _ = on_event.send(Progress::Started {
        app_name: job.name().to_owned(),
        job_id: job.id.clone(),
        action: UninstallAction::Force,
        index: options.index,
        total: options.total,
    });
    let places = Arc::new(leftovers::guard::Places::of_this_pc());
    let change = cleanup_flow::apply_item(
        state,
        &job,
        &entry,
        Arc::new(Vec::new()),
        places,
        cleanup_flow::ApplyMode::Reviewed(&mut *approval),
    )
    .await;
    let _ = on_event.send(Progress::Verifying { job_id: job.id.clone() });
    let gone = verified_gone(&job.record).await;
    (job.status, job.message) = forced_outcome(&change, &gone);
    conclude(job, state, on_event, options, approval).await
}

/// How a force uninstall ended, from its entry's change and whether Windows
/// still lists the app.
fn forced_outcome(change: &Result<ChangeSummary, String>, gone: &Result<bool, String>) -> (Status, String) {
    let kept = |why: &str| format!("The installation's entry was kept. {why}").trim_end().to_string();
    match (change, gone) {
        (_, Ok(true)) => (
            Status::Removed,
            "MYLE removed this installation's entry from Windows without running its uninstaller.".into(),
        ),
        (Ok(change), _) if change.message.as_deref() == Some(crate::elevated_pipe::DECLINED) => {
            (Status::Cancelled, kept("Administrator approval was declined."))
        }
        (Ok(change), Err(_)) if change.status == "removed" => (
            Status::VerificationUnavailable,
            "Windows could not verify the removal. Cleanup is paused.".into(),
        ),
        (Ok(change), _) if change.status == "removed" => {
            (Status::Failed, "Windows still lists this installation.".into())
        }
        (Ok(change), _) => (Status::Failed, kept(change.message.as_deref().unwrap_or_default())),
        (Err(error), _) => (Status::Failed, kept(error)),
    }
}

#[tauri::command]
pub async fn uninstall_create_restore_point(
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<(), String> {
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    restore_point_result(elevated::restore_point(false).await?)
}

fn restore_point_result(point: crate::debloat::helper::RestorePoint) -> Result<(), String> {
    use crate::debloat::helper::RestorePoint;
    match point {
        RestorePoint::Created => Ok(()),
        RestorePoint::ProtectionOff => Err("System Protection is off for the Windows drive.".into()),
        RestorePoint::Failed { message } => Err(message),
    }
}

/// Uninstalls one app. `force` (optional; one app whose row has `canForce`)
/// removes its entry instead of running its uninstaller.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // Tauri command arguments are the page's JSON fields.
pub async fn uninstall_start(
    app_id: String,
    local_removal: bool,
    steam_entry_only: bool,
    auto_cleanup: Option<bool>,
    force: Option<bool>,
    on_event: Channel<Progress>,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<JobSummary, String> {
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    let options = RunOptions {
        queued: false,
        local_removal,
        steam_entry_only,
        auto_cleanup: auto_cleanup.unwrap_or(true),
        force: force.unwrap_or(false),
        index: 0,
        total: 1,
    };
    let mut approval = elevated::CleanupApproval::default();
    let result = execute(&app_id, &state, &on_event, &options, &mut approval).await;
    approval.finish().await;
    result.map_err(ExecuteError::message)?.ok_or("The uninstaller did not start.".into())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // The queue's confirmed options are Tauri command arguments.
pub async fn uninstall_batch(
    mut app_ids: Vec<String>,
    local_removals: Vec<String>,
    steam_entries: Vec<String>,
    auto_cleanup: Option<bool>,
    restore_point: Option<bool>,
    on_event: Channel<Progress>,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<BatchResult, String> {
    if app_ids.is_empty()
        || app_ids.len() > 100
        || app_ids.iter().collect::<HashSet<_>>().len() != app_ids.len()
        || local_removals.len() > app_ids.len()
        || local_removals.iter().any(|id| !app_ids.contains(id))
        || steam_entries.len() > local_removals.len()
        || steam_entries.iter().any(|id| !local_removals.contains(id))
    {
        return Err("Choose up to 100 different installations for the queue.".into());
    }
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    state.queue_cancelled.store(false, Ordering::Release);
    let auto_cleanup = auto_cleanup.unwrap_or(true);
    let restore_point = restore_point.unwrap_or(false);
    order_uninstall_queue(&mut app_ids);
    let total = app_ids.len();
    let mut approval = elevated::CleanupApproval::for_queue(app_ids.clone(), auto_cleanup, restore_point);
    let queue = approval.queue.as_mut().expect("queue approval");
    let mut batch = BatchResult { results: Vec::new(), error: None, restore_issue: None };
    if restore_point && let Err(error) = queue.restore_point().await {
        batch.restore_issue = Some(error);
        return Ok(batch);
    }
    for (index, id) in app_ids.into_iter().enumerate() {
        if state.queue_cancelled.load(Ordering::Acquire) {
            break;
        }
        let options = RunOptions {
            queued: true,
            local_removal: local_removals.contains(&id),
            steam_entry_only: steam_entries.contains(&id),
            auto_cleanup,
            force: false,
            index,
            total,
        };
        approval.queue.as_mut().expect("queue approval").select(&id);
        let result = execute(&id, &state, &on_event, &options, &mut approval).await;
        if !batch.record_attempt(&id, result) {
            break;
        }
    }
    // Dropping approval closes the pipe. It is never kept for another queue.
    Ok(batch)
}

/// A separate, explicitly confirmed recovery action after Windows refused to
/// recycle a per-user program. Uses the existing reversible file backup.
#[tauri::command]
pub async fn uninstall_back_up_folder(
    job_id: String,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<JobSummary, String> {
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return Err("Open MYLE normally before moving a program folder to backup.".into());
    }
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    let (job, change) = state.edit(|journal| {
        let job = journal.jobs.iter().find(|job| job.id == job_id && job.can_back_up_folder())
            .cloned().ok_or("Retry the uninstall before moving this folder to backup.")?;
        let Identity::Folder { root, .. } = &job.record.identity else { return Err("No program folder was found.".into()) };
        let file = (root.clone(), job.root_id.clone().ok_or("The folder identity is missing.")?);
        if let Some(pending) = journal.changes.iter().find(|change| change.job_id == job.id
            && change.status == "pending" && change.file.as_ref() == Some(&file)
            && matches!(change.restore, Some(history::Restore::MovedFile))) {
            return Ok((job, pending.clone()));
        }
        let change = history::Change {
            id: uuid::Uuid::new_v4().simple().to_string(), job_id: job.id.clone(),
            label: format!("Program folder for {}", job.name()), status: "pending".into(),
            message: None, backup: None, file: Some(file), restore: Some(history::Restore::MovedFile),
            boot_record: None,
        };
        journal.changes.push(change.clone());
        Ok((job, change))
    })?;
    let record = job.record.clone();
    let saved = change.clone();
    let moved = background(move || {
        if !file_backup::contains(&saved) {
            unlisted::back_up(&saved, &record)?;
        }
        Ok(())
    }).await;
    state.edit(|journal| {
        let change = journal.changes.iter_mut().find(|entry| entry.id == change.id).ok_or("The backup record is missing.")?;
        if let Err(reason) = &moved {
            change.status = "failed".into();
            change.message = Some(reason.clone());
            change.restore = None;
            return Ok(JobSummary::from(&job));
        }
        change.status = "backedUp".into();
        change.message = Some(file_backup::MOVED.into());
        let saved = journal.jobs.iter_mut().find(|entry| entry.id == job.id).ok_or("The uninstall record is missing.")?;
        saved.status = Status::Removed;
        saved.message = file_backup::MOVED.into();
        Ok(JobSummary::from(&*saved))
    }).and_then(|result| moved.map(|()| result))
}

#[tauri::command]
pub fn uninstall_cancel_queue(state: State<'_, UninstallState>) {
    state.queue_cancelled.store(true, Ordering::Release);
}

fn review(state: &UninstallState, job: Job, candidates: Vec<Candidate>, stale: bool) -> Preview {
    let name = job.name().to_owned();
    let reviews = vec![PendingReview { job, candidates: cleanup::prepare_preview(candidates) }];
    save_review(state, name, reviews, stale, None)
}

fn save_review(
    state: &UninstallState,
    name: String,
    reviews: Vec<PendingReview>,
    stale: bool,
    skipped_apps: Option<usize>,
) -> Preview {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let bulk = skipped_apps.is_some();
    let mut findings = Vec::new();
    let mut apps = bulk.then(Vec::new);
    for review in &reviews {
        if let Some(apps) = &mut apps {
            apps.push(PreviewApp {
                id: review.job.id.clone(),
                name: review.job.name().to_owned(),
                first_finding: findings.len(),
                finding_count: review.candidates.len(),
            });
        }
        findings.extend(review.candidates.iter().map(|candidate| candidate.view.clone()));
    }
    *lock(&state.review) = Some(Pending {
        id: id.clone(),
        reviews,
        stale,
        bulk,
    });
    Preview { id, name, findings, apps, skipped_apps }
}

#[tauri::command]
pub async fn uninstall_preview(
    job_id: String,
    state: State<'_, UninstallState>,
) -> Result<Preview, String> {
    let _active = state.begin()?;
    let mut job = state
        .journal()?
        .jobs
        .into_iter()
        .find(|j| j.id == job_id)
        .ok_or("Uninstall history item not found.")?;
    verify_preview_removal(&job).await?;
    let (candidates, _) = cleanup_flow::scan(&state, &job).await?;
    if job.status == Status::Failed {
        job.status = Status::Removed;
        job.message = "MYLE confirmed this installation was removed after the earlier attempt.".into();
        state.edit(|journal| {
            let saved = journal.jobs.iter_mut().find(|saved| saved.id == job.id)
                .ok_or("Uninstall history item not found.")?;
            *saved = job.clone();
            Ok(())
        })?;
    }
    Ok(review(&state, job, candidates, false))
}

async fn verify_preview_removal(job: &Job) -> Result<(), String> {
    if !matches!(job.status, Status::Removed | Status::Failed) {
        return Err("Use the uninstall status check in History to confirm the app was removed first.".into());
    }
    if !verified_gone(&job.record).await? {
        return Err("MYLE still detects this installation. Finish removing it before reviewing leftovers.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn uninstall_preview_all(
    state: State<'_, UninstallState>,
    on_progress: Channel<ReviewProgress>,
    job_ids: Option<Vec<String>>,
) -> Result<Preview, String> {
    let _active = state.begin()?;
    let job_ids = job_ids.map(|ids| ids.into_iter().collect::<HashSet<_>>());
    let jobs: Vec<_> = state.journal()?.jobs.into_iter().rev()
        .filter(history_leftover_candidate)
        .filter(|job| job_ids.as_ref().is_none_or(|ids| ids.contains(&job.id)))
        .collect();
    let total = jobs.len();
    let mut reviews = Vec::new();
    let mut seen = HashSet::new();
    let mut skipped = 0;
    let mut verified_later = HashSet::new();
    let mut installed = None;
    let _ = on_progress.send(ReviewProgress { checked: 0, total });
    for (index, mut job) in jobs.into_iter().enumerate() {
        if matches!(verified_gone(&job.record).await, Ok(true)) {
            if job.status != Status::Removed {
                verified_later.insert(job.id.clone());
                (job.status, job.message) = outcome(0, Some(true));
            }
            let current = match &installed {
                Some(records) => Arc::clone(records),
                None => Arc::clone(installed.insert(Arc::new(background(inventory::desktop).await?))),
            };
            match cleanup_flow::scan_with_inventory(&state, &job, current).await {
                Ok(mut candidates) => {
                    candidates.retain(|candidate| !candidate.view.eligible
                        || cleanup::finding_key(candidate).is_none_or(|key| seen.insert(key)));
                    if !candidates.is_empty() {
                        reviews.push(PendingReview { job, candidates });
                    }
                }
                Err(_) => skipped += 1,
            }
        } else {
            skipped += 1;
        }
        let _ = on_progress.send(ReviewProgress { checked: index + 1, total });
    }
    if !verified_later.is_empty() {
        state.edit(|journal| {
            for job in &mut journal.jobs {
                if verified_later.contains(&job.id) && history_leftover_candidate(job) {
                    (job.status, job.message) = outcome(0, Some(true));
                }
            }
            Ok(())
        })?;
    }
    let name = if job_ids.is_some() { "Queue leftovers" } else { "History leftovers" };
    Ok(save_review(&state, name.into(), reviews, false, Some(skipped)))
}

fn history_leftover_candidate(job: &Job) -> bool {
    job.status == Status::Removed
        || (job.code == Some(0) && matches!(job.status, Status::StillInstalled | Status::VerificationUnavailable | Status::AwaitingLauncher))
}

#[tauri::command]
pub async fn uninstall_stale_preview(
    app_id: String,
    state: State<'_, UninstallState>,
) -> Result<Preview, String> {
    let _active = state.begin()?;
    let record = selected(&app_id).await?;
    let finding = cleanup::stale(&record)
        .ok_or("This entry has no verified stale state that MYLE can remove.")?;
    let job = new_job(
        record,
        Status::StaleEntry,
        "Removed a stale Windows uninstall entry.",
    );
    Ok(review(&state, job, vec![finding], true))
}

#[tauri::command]
pub async fn uninstall_apply(
    preview_id: String,
    finding_ids: Vec<String>,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<AppliedCleanup, String> {
    apply_cleanup(preview_id, CleanupChoice::Selected(finding_ids), &state, &jobs).await
}

#[tauri::command]
pub async fn uninstall_apply_automatic(
    preview_id: String,
    on_progress: Channel<ReviewProgress>,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<AppliedCleanup, String> {
    apply_cleanup(preview_id, CleanupChoice::Automatic(on_progress), &state, &jobs).await
}

enum CleanupChoice {
    Selected(Vec<String>),
    Automatic(Channel<ReviewProgress>),
}

async fn apply_cleanup(
    preview_id: String,
    choice: CleanupChoice,
    state: &UninstallState,
    jobs: &Jobs,
) -> Result<AppliedCleanup, String> {
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return Err("Open MYLE without administrator rights to apply this cleanup.".into());
    }
    let pending = {
        let mut review = lock(&state.review);
        if review.as_ref().is_none_or(|p| p.id != preview_id) {
            return Err("This preview is out of date. Open it again.".into());
        }
        review.take().expect("The preview ID matched")
    };
    let automatic = matches!(choice, CleanupChoice::Automatic(_));
    let mut targets: Vec<_> = match &choice {
        CleanupChoice::Automatic(_) => {
            if pending.stale {
                return Err("Automatic cleanup requires a leftovers scan.".into());
            }
            pending.reviews.iter().flat_map(|review| {
                review.candidates.iter()
                    .filter(|candidate| cleanup_flow::automatic_from_history(candidate))
                    .map(|candidate| (&review.job, candidate))
            }).collect()
        }
        CleanupChoice::Selected(finding_ids) => {
            let findings: HashMap<_, _> = pending.reviews.iter().flat_map(|review| {
                review.candidates.iter().map(|candidate| (candidate.view.id.as_str(), (&review.job, candidate)))
            }).collect();
            let unique: HashSet<_> = finding_ids.iter().collect();
            if unique.len() != finding_ids.len() || unique.is_empty() {
                return Err("Select each item once.".into());
            }
            finding_ids.iter().map(|id| {
                let (job, candidate) = findings.get(id.as_str()).copied()
                    .ok_or("An item is no longer in this preview.")?;
                if candidate.target.is_none() || !candidate.view.eligible {
                    return Err("This item is for review only.".into());
                }
                Ok::<_, String>((job, candidate))
            }).collect::<Result<_, _>>()?
        }
    };
    let total = targets.len();
    let mut result = AppliedCleanup {
        changes: Vec::new(),
        remaining: if automatic { pending.reviews.iter().map(|review| review.candidates.len()).sum() } else { total },
        message: None,
        // What the automatic cleanup leaves for review, and why (drivers,
        // shared items, personal data, too little evidence).
        kept: if automatic {
            pending.reviews.iter().flat_map(|review| {
                review.candidates.iter()
                    .filter(|candidate| !cleanup_flow::automatic_from_history(candidate))
                    .map(|candidate| KeptItem {
                        app: review.job.name().to_owned(),
                        label: candidate.view.label.clone(),
                        reason: cleanup_flow::kept_reason(candidate),
                    })
            }).collect()
        } else {
            Vec::new()
        },
    };
    if total == 0 {
        return Ok(result);
    }
    targets.sort_by_key(|(_, candidate)| cleanup_flow::cleanup_order(candidate));
    if pending.stale {
        let job = &pending.reviews[0].job;
        if current(&job.record)
            .await?
            .is_none_or(|found| !found.same_registration(&job.record))
            || cleanup::stale(&job.record).is_none()
        {
            return Err("The uninstall entry is no longer stale.".into());
        }
        state.edit(|journal| {
            let mut job = job.clone();
            job.message = "Reviewed a stale Windows uninstall entry.".into();
            journal.jobs.push(job);
            Ok(())
        })?;
    }

    let installed = if pending.stale { Vec::new() } else { background(inventory::desktop).await? };
    // Each app is judged against the installed apps other than itself.
    let mut others_by_job: HashMap<&str, Arc<Vec<Record>>> = HashMap::new();
    let places = Arc::new(leftovers::guard::Places::of_this_pc());
    let mut approval = elevated::CleanupApproval::default();
    let mut skipped = HashSet::new();
    let mut gone_check = GoneCheck::default();
    for (checked, (job, candidate)) in targets.into_iter().enumerate() {
        if let CleanupChoice::Automatic(channel) = &choice {
            let _ = channel.send(ReviewProgress { checked, total });
        }
        if skipped.contains(job.id.as_str()) {
            continue;
        }
        if !pending.stale {
            match gone_check.still_gone(&job.id, &job.record).await {
                Ok(true) => {}
                _ if pending.bulk => {
                    skipped.insert(job.id.as_str());
                    continue;
                }
                Ok(false) => {
                    result.message = Some("The app was detected again. The remaining items were kept.".into());
                    break;
                }
                Err(error) => {
                    result.message = Some(format!("Removal could not be verified again. The remaining items were kept. {error}"));
                    break;
                }
            }
        }
        let others = others_by_job
            .entry(job.id.as_str())
            .or_insert_with(|| Arc::new(cleanup_flow::others_than(&installed, &job.record)))
            .clone();
        let mode = if automatic {
            cleanup_flow::ApplyMode::Automatic(None)
        } else {
            cleanup_flow::ApplyMode::Reviewed(&mut approval)
        };
        match cleanup_flow::apply_item(state, job, candidate, others, places.clone(), mode).await {
            Ok(mut change) => {
                result.remaining -= 1;
                change.app = Some(job.name().to_owned());
                result.changes.push(change);
            }
            Err(error) => {
                result.message = Some(format!("Cleanup stopped. {error}"));
                break;
            }
        }
    }
    if !skipped.is_empty() {
        let kept = format!("MYLE could not confirm removal for {} app(s) again. Their remaining items were kept.", skipped.len());
        result.message = Some(match result.message.take() {
            Some(message) => format!("{kept} {message}"),
            None => kept,
        });
    }
    approval.finish().await;
    Ok(result)
}

#[tauri::command]
pub async fn uninstall_history(state: State<'_, UninstallState>) -> Result<History, String> {
    if let Ok(_active) = state.begin() {
        let snapshot = state.journal()?;
        if snapshot.jobs.iter().any(|j| j.status == Status::Running)
            || snapshot
                .changes
                .iter()
                .any(|c| c.status == "pending" && c.message.is_none())
        {
            state.edit(|journal| {
                for job in &mut journal.jobs {
                    if job.status == Status::Running {
                        job.status = Status::VerificationUnavailable;
                        job.message = "MYLE closed while this uninstaller was running. Verify the installation again.".into();
                    }
                }
                for change in journal.changes.iter_mut().filter(|c| c.status == "pending" && c.message.is_none()) {
                    if let Some(backup) = &change.backup {
                        match backup.still_present() {
                            Ok(false) => change.status = "removed".into(),
                            Ok(true) => change.message = Some("A Registry entry exists. Restore checks whether the backup can be used.".into()),
                            Err(_) => change.message = Some("MYLE could not verify the Registry change. The backup was kept.".into()),
                        }
                    } else if matches!(change.restore, Some(history::Restore::MovedFile)) && file_backup::contains(change) {
                        change.status = "backedUp".into();
                        change.message = Some(file_backup::MOVED.into());
                    } else if let Some((path, before)) = &change.file {
                        if cleanup::file_identity(path).is_ok_and(|current| current == *before) {
                            change.status = "failed".into();
                            change.message = Some("The original file is still in place.".into());
                        } else {
                            change.message = Some("MYLE closed before Windows confirmed this move. Check the Recycle Bin.".into());
                        }
                    }
                }
                Ok(())
            })?;
        }
        // What Windows was to finish at a restart is checked once it has restarted.
        if snapshot.changes.iter().any(history::checkable_after_restart)
            && let Some(now) = history::boot_record().await
        {
            state.edit(|journal| {
                history::settle_scheduled(journal, now, history::scheduled_present);
                Ok(())
            })?;
        }
    }
    let journal = state.journal()?;
    background(move || Ok(history::summary(&journal))).await
}

#[tauri::command]
pub async fn uninstall_recheck(
    job_id: String,
    on_event: Channel<Progress>,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<JobSummary, String> {
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    let mut job = state
        .journal()?
        .jobs
        .into_iter()
        .find(|j| j.id == job_id)
        .ok_or("Uninstall history item not found.")?;
    if !matches!(
        job.status,
        Status::StillInstalled
            | Status::VerificationUnavailable
            | Status::AwaitingLauncher
            | Status::RebootRequired
            | Status::NeedsSettings
    ) {
        return Err("This item does not need verification.".into());
    }
    if job.status == Status::RebootRequired {
        let before = job
            .boot_record
            .ok_or("The boot record was unavailable. Verify this app in Windows Installed Apps.")?;
        if !history::boot_record()
            .await
            .is_some_and(|after| after > before)
        {
            return Err(
                "Windows could not verify a restart. Restart Windows before checking again.".into(),
            );
        }
    }
    (job.status, job.message) = outcome(0, verified_gone(&job.record).await.ok());
    let mut result = state.edit(|journal| {
        *journal
            .jobs
            .iter_mut()
            .find(|j| j.id == job.id)
            .ok_or("Uninstall history item not found.")? = job.clone();
        Ok(JobSummary::from(&job))
    })?;
    if job.status == Status::Removed
        && !crate::elevated_pipe::is_elevated(std::process::id())
    {
        let mut approval = elevated::CleanupApproval::default();
        result.cleanup = Some(cleanup_flow::finish(&state, &job, Some(&on_event), true, Some(&mut approval)).await);
        approval.finish().await;
    }
    Ok(result)
}

#[tauri::command]
pub async fn uninstall_restore(
    change_id: String,
    state: State<'_, UninstallState>,
    jobs: State<'_, Jobs>,
) -> Result<ChangeSummary, String> {
    let _active = state.begin()?;
    let _jobs = jobs.start_exclusive("Uninstall Apps")?;
    let _health = crate::cleaner::health::operation()?;
    if crate::elevated_pipe::is_elevated(std::process::id()) {
        return Err("Open MYLE without administrator rights to restore Registry values.".into());
    }
    let mut change = state
        .journal()?
        .changes
        .into_iter()
        .find(|c| c.id == change_id)
        .ok_or("Restore item not found.")?;
    if !history::status_allows_restore(&change) {
        return Err("This change has already been handled.".into());
    }
    let restored = if matches!(change.restore, Some(history::Restore::MovedFile)) {
        let record = change.clone();
        background(move || file_backup::restore(&record, &leftovers::guard::Places::of_this_pc())).await
    } else if let Some(backup) = change.backup.clone() {
        background(move || backup.restore()).await
    } else if let Some(restore) = change.restore.clone() {
        let as_user = {
            let copy = restore.clone();
            background(move || removal::restore_as_user(&copy)).await
        };
        match as_user {
            // A machine-wide key, value, task or firewall rule: the administrator
            // helper writes it back (one UAC prompt).
            Err(error) if error == "needs administrator" => removal::restore_as_admin(&restore).await,
            other => other,
        }
    } else {
        return Err("Restore these files from the Windows Recycle Bin.".into());
    };
    match restored {
        Ok(()) => {
            change.status = "restored".into();
            // A firewall rule (or a service) put back takes effect after a restart.
            change.message = removal::restored_message(change.restore.as_ref());
        }
        Err(e) => {
            change.status = "conflict".into();
            change.message = Some(e);
        }
    }
    state.edit(|journal| {
        *journal
            .changes
            .iter_mut()
            .find(|c| c.id == change_id)
            .ok_or("Restore item not found.")? = change.clone();
        Ok(ChangeSummary::from(&change))
    })
}

#[tauri::command]
pub fn uninstall_open_tool(tool: String, app: AppHandle) -> Result<(), String> {
    match tool.as_str() {
        "installed" => app
            .opener()
            .open_url("ms-settings:appsfeatures", None::<&str>)
            .map_err(|e| e.to_string()),
        "recycle" => std::process::Command::new(process::explorer())
            .arg("shell:RecycleBinFolder")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "services" | "tasks" | "components" => {
            let snap_in = match tool.as_str() {
                "services" => "services.msc",
                "tasks" => "taskschd.msc",
                _ => "comexp.msc",
            };
            std::process::Command::new(process::system32("mmc.exe"))
                .arg(process::system32(snap_in))
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        _ => Err("Unknown Windows tool.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creative_cloud_desktop_moves_after_other_selected_apps() {
        let adobe = format!("desktop:Machine:Registry32:{}\\adobe creative cloud:{}", inventory::UNINSTALL.to_lowercase(), "a".repeat(64));
        let mut apps = vec![adobe.clone(), "photoshop".into(), "obs".into(), "other".into()];
        order_uninstall_queue(&mut apps);
        assert_eq!(apps, ["photoshop", "obs", "other", &adobe]);
    }

    #[test]
    fn only_a_verified_per_user_folder_rejected_by_the_bin_offers_backup() {
        let path = crate::test_dirs::temp_dir("uninstall-folder-backup");
        let record = installed(Identity::Folder { scope: inventory::Scope::User, root: path.clone() }, None);
        let message = format!("Could not run the uninstaller: {}", unlisted::TOO_LARGE_FOR_BIN);
        let mut job = new_job(record, Status::Failed, &message);
        job.root_id = Some(cleanup::file_identity(&path).unwrap());
        assert!(JobSummary::from(&job).can_back_up_folder);
        job.message = "In use by another process.".into();
        assert!(!JobSummary::from(&job).can_back_up_folder);
        job.message = message;
        job.record.identity = Identity::Folder { scope: inventory::Scope::Machine, root: path };
        assert!(!JobSummary::from(&job).can_back_up_folder);
    }

    #[test]
    fn batch_continues_after_app_errors_but_stops_on_queue_errors() {
        let mut batch = BatchResult { results: Vec::new(), error: None, restore_issue: None };
        assert!(batch.record_attempt("missing", Err(ExecuteError::BeforeStart("App changed".into()))));
        let mut cancelled = JobSummary::not_started("cancelled", "User cancelled this installer".into());
        cancelled.status = Status::Cancelled;
        assert!(batch.record_attempt("cancelled", Ok(Some(cancelled))));
        let mut removed = JobSummary::not_started("removed", "App removed".into());
        removed.status = Status::Removed;
        assert!(batch.record_attempt("removed", Ok(Some(removed))));
        assert!(!batch.record_attempt("queue-stop", Ok(None)));
        assert!(!batch.record_attempt("journal-error", Err(ExecuteError::Blocking("History unavailable".into()))));
        assert_eq!(batch.error.as_deref(), Some("History unavailable"));
        assert_eq!(batch.results.iter().map(|job| (job.app_id.as_deref(), job.status)).collect::<Vec<_>>(), [
            (Some("missing"), Status::Failed), (Some("cancelled"), Status::Cancelled), (Some("removed"), Status::Removed),
        ]);
    }

    /// An app that rewrites its own Uninstall key (System Informer does) must
    /// still be the one the page meant: the registration is the stable part,
    /// and the uninstall itself re-checks it before starting anything.
    #[test]
    fn an_entry_that_changed_its_own_metadata_is_still_the_same_installation() {
        use inventory::{Identity, Scope, View};
        let record = |version: &str, key: &str| Record {
            identity: Identity::Desktop {
                scope: Scope::Machine,
                view: View::Registry64,
                key: key.into(),
            },
            name: "System Informer".into(),
            publisher: "Winsider".into(),
            version: version.into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let listed = record("3.1", r"SOFTWARE\Uninstall\{ABC}");
        let moved = record("3.2", r"SOFTWARE\Uninstall\{ABC}");
        let other = record("3.2", r"SOFTWARE\Uninstall\{XYZ}");
        let longer = record("3.2", r"SOFTWARE\Uninstall\{ABC}:another");

        let id = selection_revision(&listed);
        assert_ne!(selection_revision(&moved), id, "the metadata did move");
        assert!(
            find_selected(std::slice::from_ref(&moved), &id)
                .is_some_and(|found| std::ptr::eq(found, &moved)),
            "same registration, newer metadata"
        );
        assert!(
            find_selected(std::slice::from_ref(&other), &id).is_none(),
            "another installation is never matched"
        );
        assert!(find_selected(std::slice::from_ref(&listed), &selection_revision(&longer)).is_none());
        assert!(
            find_selected(std::slice::from_ref(&listed), &id)
                .is_some_and(|found| std::ptr::eq(found, &listed)),
            "the exact entry still wins"
        );
    }

    #[test]
    #[ignore = "reads this PC's Steam registrations without launching or removing anything"]
    fn local_steam_rows_offer_the_right_uninstall_action() {
        let records = inventory::desktop().unwrap();
        let steam = |id| records.iter().find(|app| launchers::steam_id(app) == Some(id)).unwrap();

        let bombanana = steam(4656000);
        let app = row(bombanana);
        assert!(app.steam_local_removal && app.can_uninstall);
        assert_eq!(app.size_source, Some(sizes::Source::SteamEstimate));
        assert_eq!(app.size_bytes, Some(1_706_158_457));
        assert!(steam_cleanup::location(bombanana).is_some_and(inventory::missing_on_local_drive));

        let obs = steam(1905180);
        let app = row(obs);
        assert!(app.steam_local_removal && app.can_uninstall);
        assert!(steam_cleanup::location(obs).is_some_and(Path::is_dir));

        let dsx = steam(1812620);
        let app = row(dsx);
        assert!(app.can_uninstall && !app.steam_local_removal);
        assert_eq!(app.size_source, Some(sizes::Source::Steam));
        assert!(matches!(direct_launch(dsx), Some(Launch::Desktop { args, .. }) if args == ["steam://uninstall/1812620"]));
    }

    #[test]
    #[ignore = "reads and measures this PC's Steam files without changing anything"]
    fn local_steam_folders_without_manifests_have_names_dates_and_sizes() {
        let records = inventory::desktop().unwrap();
        for (id, name, folder) in [(239140, "Dying Light", "Dying Light"), (960910, "Heavy Rain", "HEAVY RAIN"),
            (3489700, "Stellar Blade™", "StellarBlade")] {
            let mut matching = records.iter().filter(|record| launchers::steam_id(record) == Some(id));
            let mut record = matching.next().unwrap_or_else(|| panic!("{name} missing from Steam inventory")).clone();
            assert!(matching.next().is_none(), "{name} is duplicated");
            assert_eq!(record.name, name);
            let icons = presentation::enrich(&mut record);
            let app = row(&record);
            assert_eq!(app.location.as_deref().and_then(Path::file_name), Some(std::ffi::OsStr::new(folder)));
            assert!(matches!(app.steam_status, Some(launchers::SteamStatus::FilesOnly)));
            assert!(app.can_uninstall && app.steam_local_removal);
            assert!(app.installed_on.is_some());
            assert!(icons.iter().any(|icon| icon.read().is_some()), "{name} has no readable local icon");
            let task = sizes::Task::new(&app.id, &record).expect("measurement task");
            let sizes = sizes::measure(vec![task], Vec::new(), &AtomicBool::new(false), |_| {});
            let size = serde_json::to_value(&sizes[0]).unwrap();
            assert_eq!(size["sizeSource"], "installFolder");
            assert!(size["sizeBytes"].as_u64().unwrap() > 0);
            eprintln!("{name}: {} bytes, {}", size["sizeBytes"], app.installed_on.unwrap());
        }
    }

    #[test]
    fn opening_install_locations_resolves_only_existing_local_folders() {
        let dir = std::env::temp_dir().join(format!("myle-install-folder-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let executable = dir.join("app.exe");
        let shortcut = dir.join("app.lnk");
        std::fs::write(&executable, []).unwrap();
        std::fs::write(&shortcut, []).unwrap();
        let directory = installation_folder(&dir).map(Path::to_owned);
        let executable_parent = installation_folder(&executable).map(Path::to_owned);
        let rejects_shortcut = installation_folder(&shortcut).is_err();
        let rejects_missing = installation_folder(&dir.join("missing")).is_err();
        std::fs::remove_file(executable).unwrap();
        std::fs::remove_file(shortcut).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(directory.unwrap(), dir);
        assert_eq!(executable_parent.unwrap(), dir);
        assert!(rejects_shortcut && rejects_missing);
        assert!(installation_folder(Path::new("relative/path")).is_err());
    }

    #[tokio::test]
    #[ignore = "checks the OBS folders and compatibility database on this PC without removing anything"]
    async fn local_obs_and_compatibility_database_have_distinct_verified_actions() {
        let records = inventory::desktop().unwrap();
        let obs: Vec<_> = records.iter().filter(|record| record.name == "OBS Studio").collect();
        assert_eq!(obs.len(), 2);
        let steam = obs.iter().copied().find(|r| launchers::steam_id(r) == Some(obs::STEAM_ID)).unwrap();
        let standalone = obs.iter().copied().find(|r| matches!(r.identity, Identity::ObsFolder { .. })).unwrap();
        let steam_row = row(steam);
        let standalone_row = row(standalone);
        assert_eq!(steam_row.version, "33.0.3");
        assert_eq!(standalone_row.version, "32.2.2");
        assert!(steam_row.steam_local_removal && steam.display.obs_companion.is_some());
        assert!(standalone_row.local_folder_removal && standalone_row.can_uninstall);
        assert!(matches!(launch_plan(standalone).await.unwrap(), Some(Launch::ObsFolder { .. })));
        assert!(matches!(launch_plan(steam).await.unwrap(), Some(Launch::SteamLocal { .. })));
        for record in [steam, standalone] {
            let pinned = vendor_trust::pin_signed(&record.location.as_ref().unwrap().join(r"bin\64bit\obs64.exe"), "OBS Project, LLC");
            assert!(pinned.is_ok(), "OBS publisher verification");
            let task = sizes::Task::new(&row(record).id, record).expect("OBS folder measurement");
            let measured = sizes::measure(vec![task], Vec::new(), &AtomicBool::new(false), |_| {});
            assert!(!measured.is_empty());
            eprintln!("{} {}", record.location.as_ref().unwrap().display(), serde_json::to_value(&measured[0]).unwrap()["sizeBytes"]);
        }
        let db = records.iter().find(|r| r.name == "Microsoft Windows Application Compatibility Fix Database").unwrap();
        let app = row(db);
        assert!(app.can_uninstall);
        assert_eq!(app.size_bytes, Some(3072));
        assert_eq!(app.size_source, Some(sizes::Source::CompatibilityDatabase));
        assert!(matches!(launch_plan(db).await.unwrap(), Some(Launch::Vendor(_))));
    }

    #[tokio::test]
    #[ignore = "checks specific installed apps on the development machine without modifying them"]
    async fn local_inventory_measures_previously_unknown_sizes() {
        use sizes::Source;

        let started = std::time::Instant::now();
        let (desktop, store) = tokio::join!(background(inventory::desktop), store::installed());
        let mut records = desktop.unwrap();
        records.extend(store.unwrap());
        let (apps, _, scan) = assemble_inventory(records);
        eprintln!("Inventory ready after {:?}", started.elapsed());
        let measured = sizes::measure(scan.tasks, scan.claims, &scan.cancelled, |_| {});
        eprintln!("Size scan finished after {:?}", started.elapsed());
        for (name, kind, source) in [
            ("FFmpeg", "win32", Source::InstallFolder),
            ("Rustup: the Rust toolchain installer", "win32", Source::RustToolchains),
            ("PlayStation(R) PC SDK Runtime", "msi", Source::PlayStationRuntime),
            ("Steam", "win32", Source::SteamClient),
            ("Minecraft Launcher", "store", Source::PackageFolder),
        ] {
            let app = apps.iter().find(|app| app.name == name && app.kind == kind)
                .unwrap_or_else(|| panic!("No inventory row for {name}"));
            let size = measured.iter().find(|size| size.app_id == app.id)
                .unwrap_or_else(|| panic!("No measurement for {name}"));
            assert!(size.size_bytes >= 1_000_000, "{name}: {} bytes", size.size_bytes);
            assert_eq!(size.size_source, source, "{name}");
            eprintln!("{name}: {} bytes ({source:?})", size.size_bytes);
        }
        let unknown: Vec<_> = apps.iter().filter(|app| app.size_bytes.is_none() && !measured.iter().any(|size| size.app_id == app.id))
            .map(|app| app.name.as_str()).collect();
        eprintln!("Entries without sizes: {unknown:?}");
    }

    #[tokio::test]
    #[ignore = "audits real application metadata without running any uninstaller"]
    async fn local_inventory_coverage_and_msi_dispatch() {
        let mut records = inventory::desktop().unwrap();
        let alt = records
            .iter()
            .find(|record| record.name == "AltServer")
            .unwrap();
        assert!(matches!(
            alt.identity,
            Identity::Desktop {
                scope: inventory::Scope::Machine,
                ..
            }
        ));
        assert_eq!(
            msi_metadata::uninstall_scope(alt).unwrap(),
            Some(inventory::Scope::User)
        );
        let plan = launch_plan(alt).await.unwrap().unwrap();
        assert!(
            matches!(plan, Launch::Desktop { ref exe, ref args, msi: Some((ref id, inventory::Scope::User)), .. }
            if *exe == process::system32("msiexec.exe") && args == &["/x", id.as_str(), "/norestart"])
        );

        let apple = records
            .iter()
            .find(|record| record.name == "Apple Software Update")
            .unwrap();
        assert!(
            start_menu::StartMenu::read()
                .icons(apple)
                .iter()
                .any(|icon| icon.read().is_some())
        );

        records.extend(store::installed().await.unwrap());
        for (name, exe_name, arguments) in [
            ("BlueStacks", "BlueStacksUninstaller.exe", "-tmp"),
            ("MSYS2", "uninstall.exe", "--start-uninstaller"),
        ] {
            let record = records.iter().find(|record| record.name == name).unwrap();
            assert!(
                matches!(launch_plan(record).await.unwrap(), Some(Launch::Desktop { exe, args, allow_elevation, .. })
                if exe.file_name().unwrap().eq_ignore_ascii_case(exe_name) && args == [arguments]
                && (name != "MSYS2" || !allow_elevation)),
                "{name}"
            );
            let mut changed = record.clone();
            changed.icon = None;
            assert!(
                direct_launch(&changed).is_none(),
                "{name} needs its corroborating registration"
            );
        }
        for record in records.iter().filter(|record| {
            matches!(record.identity, Identity::Desktop { .. })
                && !record.protected
                && record.msi.is_none()
                && direct_launch(record).is_none()
        }) {
            eprintln!("No direct Win32 plan: {}", record.name);
        }
        let (apps, icons, scan) = assemble_inventory(records);
        let measured = sizes::measure(scan.tasks, scan.claims, &scan.cancelled, |_| {})
            .into_iter()
            .map(|row| row.app_id)
            .collect::<HashSet<_>>();
        for kind in ["Windows apps", "Microsoft apps", "Driver packages"] {
            let rows: Vec<_> = apps
                .iter()
                .filter(|app| {
                    !app.component
                        && match kind {
                            "Microsoft apps" => app.kind == "store",
                            "Driver packages" => app.kind == "driver",
                            _ => !matches!(app.kind, "store" | "driver"),
                        }
                })
                .collect();
            assert!(!rows.is_empty());
            let (mut actual_icons, mut dates, mut sizes) = (0, 0, 0);
            for app in &rows {
                let icon = icons
                    .get(&app.id)
                    .is_some_and(|icons| icons.iter().any(|source| source.read().is_some()));
                let date = app.installed_on.is_some();
                let size = app.size_bytes.is_some() || measured.contains(&app.id);
                actual_icons += usize::from(icon);
                dates += usize::from(date);
                sizes += usize::from(size);
                if !(icon && date && size) {
                    let gaps = [(icon, "icon"), (date, "date"), (size, "size")]
                        .into_iter()
                        .filter_map(|(present, field)| (!present).then_some(field))
                        .collect::<Vec<_>>();
                    eprintln!("{}: missing {}", app.name, gaps.join(", "));
                }
            }
            eprintln!(
                "{kind}: {} rows, {actual_icons} icons, {dates} dates, {sizes} sizes",
                rows.len()
            );
        }
        let openscad = apps
            .iter()
            .find(|app| app.name == "OpenSCAD (remove only)")
            .unwrap();
        assert!(openscad.has_icon && openscad.installed_on.is_some());
        assert!(measured.contains(&openscad.id));
        let sdk = apps
            .iter()
            .find(|app| app.name.starts_with("Windows Software Development Kit"))
            .unwrap();
        assert_eq!(
            sdk.date_source,
            Some(presentation::DateSource::ExecutableCreated)
        );
    }
    #[test]
    fn completion_depends_on_inventory_and_restart_state() {
        assert_eq!(outcome(0, Some(false)).0, Status::StillInstalled);
        assert_eq!(outcome(0, Some(true)).0, Status::Removed);
        assert_eq!(outcome(0, None).0, Status::VerificationUnavailable);
        assert_eq!(outcome(3010, Some(true)).0, Status::RebootRequired);
        assert_eq!(outcome(1602, Some(true)).0, Status::Cancelled);
    }

    fn installed(identity: Identity, command: Option<String>) -> Record {
        Record {
            identity,
            name: "Wand".into(),
            publisher: "Acme".into(),
            version: "1.0".into(),
            location: None,
            icon: None,
            command,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        }
    }

    // Requirement 8: force uninstall is offered only for an unprotected entry of
    // Windows' list with no uninstaller MYLE can run, or whose file is missing.
    #[test]
    fn force_uninstall_is_only_for_an_entry_without_a_working_uninstaller() {
        use inventory::{Scope, View};
        let entry = |leaf: &str| Identity::Desktop {
            scope: Scope::Machine,
            view: View::Registry64,
            key: format!(r"{}\{leaf}", inventory::UNINSTALL),
        };
        let gone = std::env::temp_dir().join(format!("myle-missing-{}", uuid::Uuid::new_v4())).join("unins000.exe");
        let present = process::system32("cmd.exe");
        let quoted = |path: &Path| Some(format!("\"{}\"", path.display()));
        let broken = installed(entry("Wand"), quoted(&gone));
        let working = installed(entry("Wand"), quoted(&present));

        assert!(forceable(&broken, false), "no uninstaller MYLE can run");
        assert!(forceable(&broken, true), "a registered uninstaller whose file is missing");
        assert!(!forceable(&working, true), "a working uninstaller runs instead");
        assert!(forceable(&installed(entry("Wand"), None), false));

        let mut protected = broken.clone();
        protected.protected = true;
        let mut component = broken.clone();
        component.display.component = true;
        let mut msi = broken.clone();
        msi.msi = Some("{00000000-0000-0000-0000-000000000000}".into());
        let steam = installed(entry("Steam App 10"), quoted(&gone));
        let store = installed(Identity::Store { package: "Wand_1.0_x64__abc".into() }, None);
        for (record, why) in [(protected, "protected"), (component, "component"), (msi, "Windows Installer"), (steam, "Steam"), (store, "Store")] {
            assert!(!forceable(&record, false), "{why}");
        }
    }

    fn change(status: &str, message: Option<&str>) -> Result<ChangeSummary, String> {
        Ok(ChangeSummary {
            id: "c".into(),
            job_id: "j".into(),
            label: "entry".into(),
            status: status.into(),
            message: message.map(str::to_string),
            can_restore: false,
            app: None,
        })
    }

    // Requirement 8: a force uninstall is Removed only once Windows no longer
    // lists the app; a declined approval is a cancel, anything else a failure.
    #[test]
    fn a_force_uninstall_is_removed_only_once_windows_no_longer_lists_it() {
        assert_eq!(forced_outcome(&change("removed", None), &Ok(true)).0, Status::Removed);
        assert_eq!(
            forced_outcome(&change("kept", Some(crate::elevated_pipe::DECLINED)), &Ok(false)).0,
            Status::Cancelled
        );
        assert_eq!(forced_outcome(&change("removed", None), &Err("x".into())).0, Status::VerificationUnavailable);
        assert_eq!(forced_outcome(&change("removed", None), &Ok(false)).0, Status::Failed);
        let (status, message) = forced_outcome(&change("failed", Some("The key is a link.")), &Ok(false));
        assert_eq!(status, Status::Failed);
        assert!(message.contains("The key is a link."), "{message}");
        assert_eq!(forced_outcome(&Err("journal".into()), &Ok(false)).0, Status::Failed);
    }

    #[test]
    fn a_second_action_cannot_overlap_a_live_job() {
        let state = UninstallState::default();
        let first = state.begin().unwrap();
        assert!(state.begin().is_err());
        drop(first);
        assert!(state.begin().is_ok());
    }

    #[tokio::test]
    async fn a_pinned_fixture_executable_launches_and_returns_its_exit_code() {
        let dir =
            std::env::temp_dir().join(format!("myle-uninstaller-process-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("fixture.exe");
        std::fs::copy(process::system32("cmd.exe"), &exe).unwrap();
        let file_id = Some(cleanup::file_identity(&exe).unwrap());
        let args = ["/d", "/c", "exit", "17"]
            .into_iter()
            .map(Into::into)
            .collect();
        let record = installed(Identity::Desktop {
            scope: inventory::Scope::User, view: inventory::View::Registry64, key: "Fixture".into(),
        }, None);
        let mut approval = queue_approval::Approval::new(vec![revision(&record)], false, false);
        let outcome = run(Launch::Desktop {
            exe: exe.clone(),
            args,
            file_id,
            launcher: None,
            work_dir: None,
            msi: None,
            allow_elevation: false,
        }, Some((&mut approval, &record)))
        .await;
        std::fs::remove_file(exe).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert!(matches!(outcome.unwrap(), RunResult::Process(17, _)));
        assert!(!approval.requested(), "a normal uninstaller must not open the queue helper");
    }

    #[tokio::test]
    async fn failed_uninstall_can_review_leftovers_after_windows_entry_disappears() {
        let dir = std::env::temp_dir().join(format!("myle-verified-gone-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("fixture.exe");
        std::fs::write(&exe, b"stub").unwrap();
        let key = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
        let record = Record {
            identity: Identity::Desktop {
                scope: inventory::Scope::User,
                view: inventory::View::Registry64,
                key: key.clone(),
            },
            name: "Fixture".into(),
            publisher: "Maker".into(),
            version: "1.0".into(),
            location: Some(dir.clone()),
            icon: Some(exe.clone()),
            command: Some(format!("\"{}\" --uninstall", dir.join("unins000.exe").display())),
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let (listed, _) = hkcu.create_subkey(&key).unwrap();
        listed.set_value("DisplayName", &"Fixture").unwrap();
        drop(listed);
        let job = new_job(record, Status::Failed, "The uninstaller failed to launch.");
        let registered = verify_preview_removal(&job).await;

        hkcu.delete_subkey_all(&key).unwrap();
        assert!(registered.unwrap_err().contains("still detects this installation"));
        assert!(exe.is_file());
        assert_eq!(verify_preview_removal(&job).await, Ok(()));
        assert!(exe.is_file(), "checking for leftovers must leave files untouched");

        let _ = std::fs::remove_file(exe);
        let _ = std::fs::remove_dir(dir);
    }
}


#[cfg(test)]
mod gone_check_tests {
    use super::*;
    use inventory::DisplayDetails;

    fn package(full_name: &str) -> Record {
        Record {
            identity: Identity::Store { package: full_name.into() },
            name: full_name.split('_').next().unwrap_or_default().into(),
            publisher: String::new(),
            version: String::new(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: DisplayDetails::default(),
        }
    }

    #[tokio::test]
    async fn a_removed_store_app_is_listed_through_powershell_once_per_cleanup() {
        let record = package("MYLE.Fixture_1.0.0.0_x64__0000000000000");
        let mut check = GoneCheck::default();
        for _ in 0..5 {
            assert_eq!(check.still_gone("job", &record).await, Ok(true));
        }
        // Five checks before five changes: one package listing, four Registry reads.
        assert_eq!(check.full_checks, 1);
        // Another app gets its own full check.
        assert_eq!(check.still_gone("other job", &record).await, Ok(true));
        assert_eq!(check.full_checks, 2);
    }

    #[test]
    fn the_package_repository_sees_any_version_of_an_installed_package() {
        let installed = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")
            .ok()
            .and_then(|key| crate::uninstall::readable_keys(&key).find(|name| name.split('_').count() == 5));
        if let Some(full_name) = installed {
            assert_eq!(store::registered_family(&full_name), Ok(true));
            // Another version of the same package still counts as installed.
            let parts: Vec<&str> = full_name.split('_').collect();
            let other = format!("{}_0.0.0.1_{}_{}_{}", parts[0], parts[2], parts[3], parts[4]);
            assert_eq!(store::registered_family(&other), Ok(true));
        }
        assert_eq!(store::registered_family("MYLE.Fixture_1.0.0.0_x64__0000000000000"), Ok(false));
        assert!(store::registered_family("not a package").is_err());
    }

    /// Writes what the list and the leftover scan make of this PC to the JSON
    /// file named by `MYLE_AUDIT_OUT`: every app is scanned as if it was being
    /// uninstalled. Two such files show what a change to the scan did. Reads only.
    #[tokio::test]
    #[ignore = "scans this PC for every installed app, without changing anything"]
    async fn audit_of_this_pc() {
        use serde_json::{Value, json};
        use std::time::Instant;
        let out = std::env::var("MYLE_AUDIT_OUT").expect("where to write the audit");
        let timed = Instant::now();
        let desktop = inventory::scan_desktop();
        let desktop_ms = timed.elapsed().as_millis();
        let mut records = desktop.records;
        let timed = Instant::now();
        let unlisted = unlisted::records(&records);
        let unlisted_ms = timed.elapsed().as_millis();
        records.extend(store::installed().await.unwrap_or_default());
        inventory::mark_identity_packages(&mut records);

        let scan = |record: &Record| -> Value {
            eprintln!("AUDIT {}", record.display_name());
            let others = cleanup_flow::others_than(&records, record);
            let timed = Instant::now();
            let evidence = leftovers::Evidence::capture(record);
            let capture_ms = timed.elapsed().as_millis();
            let timed = Instant::now();
            let found = leftovers::scan(&evidence, &others, &|_| {});
            json!({
                "app": record.display_name(), "id": record.identity.id(), "publisher": record.publisher,
                "root": evidence.root, "location": record.location, "command": record.command,
                "captureMs": capture_ms, "scanMs": timed.elapsed().as_millis(),
                "found": found.iter().map(|c| json!({
                    "label": c.view.label, "detail": c.view.detail, "group": c.view.group,
                    "level": c.view.level, "reasons": c.view.reasons, "size": c.view.size_bytes,
                    "target": c.view.eligible,
                })).collect::<Vec<_>>(),
            })
        };
        let queue: Vec<&Record> = records.iter().filter(|r| !r.display.component && !r.protected).collect();
        let (next, scans) = (std::sync::atomic::AtomicUsize::new(0), Mutex::new(Vec::new()));
        let timed = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    while let Some(record) = queue.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let one = scan(record);
                        lock(&scans).push(one);
                    }
                });
            }
        });
        let scans_ms = timed.elapsed().as_millis();
        let scans = scans.into_inner().unwrap();
        records.extend(unlisted);
        let (apps, _, _) = assemble_inventory(records);
        let audit = json!({
            "desktopMs": desktop_ms, "unlistedMs": unlisted_ms, "scansMs": scans_ms,
            "desktopError": desktop.error, "apps": apps, "scans": scans,
        });
        std::fs::write(out, serde_json::to_vec_pretty(&audit).unwrap()).unwrap();
    }

    /// One app's capture and scan, the way an uninstall runs them.
    #[test]
    #[ignore = "times the leftover scan on this PC"]
    fn audit_timing() {
        use std::time::Instant;
        let records = inventory::desktop().unwrap();
        for record in records.iter().filter(|r| ["Discord", "Git", "iTunes", "Spotify"].contains(&r.display_name())) {
            let others = cleanup_flow::others_than(&records, record);
            let timed = Instant::now();
            let evidence = leftovers::Evidence::capture(record);
            let capture = timed.elapsed();
            let timed = Instant::now();
            let found = leftovers::scan(&evidence, &others, &|_| {});
            eprintln!("TIME {:10} capture {:5} ms, scan {:5} ms, {} found", record.display_name(), capture.as_millis(), timed.elapsed().as_millis(), found.len());
        }
    }
}
