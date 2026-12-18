// ! Discord-style updater. ! ! 1. `check_for_update` reads the update feed on Cloudflare R2 ! (`UPDATE_FEED`, published by `release.yml`) and compares its version ! with the running one. When the feed cannot be reached it asks the ! GitHub Releases API instead, which `release.yml` publishes as well. ! 2. `install_update` downloads the installer while streaming progress to ! the splash, verifies its SHA-256 (from the feed, or the digest GitHub ! publishes for every asset), runs it silently and exits the app. The ! installer relaunches the new version (`/R`).
use std::fs::File;
use std::io::{self, Seek};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, State};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use crate::apps::Jobs;
use crate::download::{self, err, parse_sha256_digest};
use crate::shown_window;
/// GitHub repository ("owner/name") whose Releases are checked.
/// It also holds the releases of the old Electron app (v4.x); this rewrite
/// starts at 7.0.0, so those always compare as older.
pub const GITHUB_REPO: &str = "thomasthanos/MYLE";
/// Set while an update is downloading, so the startup watchdog does not show
/// the main window on top of the splash mid-update.
static UPDATING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn is_updating() -> bool {
    UPDATING.load(std::sync::atomic::Ordering::Relaxed)
}
/// A timed-out or failed splash lookup can be retried once after the main window opens.
static STARTUP_RETRY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Update feed on the R2 bucket behind downloads.thomast.uk. It is a file of
/// its own: the old Electron app reads `latest.yml` from the same bucket, and
/// that is left alone.
pub const UPDATE_FEED: &str = "https://downloads.thomast.uk/latest.json";
/// Release asset to install. Its version comes from the tag or update feed.
const ASSET_NAME: &str = "MYLE.exe";
/// Installers are only ever downloaded from these two places: the update
/// bucket and this repository's own releases (not any GitHub repository).
const DOWNLOAD_PREFIXES: [&str; 2] = [
    "https://downloads.thomast.uk/",
    "https://github.com/thomasthanos/MYLE/releases/download/",
];
/// SHA-1 thumbprints of the certificates MYLE releases are signed with
/// (scripts/sign.ps1, from the WIN_CSC_LINK secret). The SHA-256 an update is
/// checked against comes from the same place as the file, so it only proves
/// the download arrived whole; the signature proves who made it. A new
/// certificate must be added here, in a release signed with the old one,
/// before any release is signed with the new one.
const RELEASE_SIGNERS: &[&str] = &[
    "C997612EEBB8AA08ADAD30BF64F208344B264D50",
    // ThomasT (backend/installer/ThomasT.cer), from 12.0.1 on.
    "858E7A6EEA4472A1FBA22A6709A5997687BBCA0C",
];
const CHECK_TIMEOUT: Duration = Duration::from_secs(8);
const STARTUP_CHECK_BUDGET: Duration = Duration::from_millis(1200);
/// What it still gets once the window behind the splash is ready: from then on
/// the user only waits for this lookup, which goes on after the window opened.
const STARTUP_CHECK_GRACE: Duration = Duration::from_millis(300);
const USER_AGENT: &str = "MYLE-Updater";
/// Where downloaded installers wait to run. The next start clears any stage
/// left behind while the setup was still running.
pub fn update_dir() -> std::path::PathBuf {
    std::env::temp_dir()
        .join("MakeYourLifeEasier")
        .join("update")
}
pub(crate) fn clear_previous_stage() {
    static CLEAR: std::sync::Once = std::sync::Once::new();
    CLEAR.call_once(|| {
        let _ = std::fs::remove_dir_all(update_dir());
    });
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateAsset {
    pub name: String,
    /// Version is separate because the release filename stays MYLE.exe.
    #[serde(default)]
    pub version: Option<String>,
    pub url: String,
    pub size: u64,
    /// `"sha256:<hex>"`, as reported by GitHub.
    pub digest: Option<String>,
}
#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum UpdateCheck {
    UpToDate {
        current: String,
        latest: String,
    },
    Available {
        current: String,
        latest: String,
        notes: String,
        asset: UpdateAsset,
    },
    NotConfigured {
        current: String,
    },
    Deferred,
    /// Started by the previous version right after it updated us: no need to
    /// ask the network again.
    JustUpdated {
        current: String,
    },
}
#[derive(Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum DownloadEvent {
    Started { total: Option<u64> },
    Progress { downloaded: u64, total: Option<u64> },
    Verifying,
    AuthorizingPublisher,
    Installing,
    /// The new version is in place and starting; this one closes once its
    /// window is up.
    Restarting { version: String },
}
/// The argument the previous version starts us with after a live update.
const JUST_UPDATED_ARG: &str = "--just-updated";
/// Answered once: a later "Check for updates" really checks.
static JUST_UPDATED_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `latest.json` on R2, written by `release.yml`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Feed {
    version: String,
    #[serde(default)]
    notes: String,
    installer: FeedInstaller,
}
#[derive(Debug, Deserialize)]
struct FeedInstaller {
    name: String,
    url: String,
    size: u64,
    /// Lowercase hex.
    sha256: String,
}
#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}
#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateCheckMode {
    #[default]
    Manual,
    Startup,
    Deferred,
}
#[tauri::command]
pub async fn check_for_update(app: AppHandle, mode: Option<UpdateCheckMode>) -> Result<UpdateCheck, String> {
    use std::sync::atomic::Ordering::Relaxed;

    let mode = mode.unwrap_or_default();
    if matches!(mode, UpdateCheckMode::Deferred) && !STARTUP_RETRY.swap(false, Relaxed) {
        return Ok(UpdateCheck::Deferred);
    }
    if matches!(mode, UpdateCheckMode::Manual) {
        STARTUP_RETRY.store(false, Relaxed);
    }
    let current = app.package_info().version.clone();
    #[cfg(debug_assertions)]
    if let Some(mode) = demo::mode() {
        return demo::check(&current, &mode);
    }
    if std::env::args().any(|arg| arg == JUST_UPDATED_ARG)
        && !JUST_UPDATED_SEEN.swap(true, std::sync::atomic::Ordering::Relaxed)
    {
        return Ok(UpdateCheck::JustUpdated {
            current: current.to_string(),
        });
    }
    if GITHUB_REPO.starts_with("OWNER/") {
        return Ok(UpdateCheck::NotConfigured {
            current: current.to_string(),
        });
    }
    let check = if matches!(mode, UpdateCheckMode::Startup) {
        match within_startup_budget(discover_update(&current), STARTUP_CHECK_BUDGET, crate::MAIN_DRAWN.notified()).await {
            Ok(Some(check)) => check,
            incomplete => {
                if let Err(error) = incomplete {
                    log(&format!("startup update lookup deferred: {error}"));
                }
                STARTUP_RETRY.store(true, Relaxed);
                return Ok(UpdateCheck::Deferred);
            }
        }
    } else {
        discover_update(&current).await?
    };
    remember_offer(&check);
    Ok(check)
}
async fn within_startup_budget(
    lookup: impl std::future::Future<Output = Result<UpdateCheck, String>>,
    budget: Duration,
    window_ready: impl std::future::Future<Output = ()>,
) -> Result<Option<UpdateCheck>, String> {
    let enough = async {
        window_ready.await;
        tokio::time::sleep(STARTUP_CHECK_GRACE).await;
    };
    tokio::select! {
        biased;
        result = lookup => result.map(Some),
        _ = enough => Ok(None),
        _ = tokio::time::sleep(budget) => Ok(None),
    }
}
async fn discover_update(current: &Version) -> Result<UpdateCheck, String> {
    let client = download::http_client(USER_AGENT)?;
    // R2 first: no rate limit, unlike GitHub's 60 anonymous calls an hour per address. GitHub is the fallback while the feed is unreachable or broken.
    match check_feed(&client, current).await {
        Ok(check) => Ok(check),
        Err(error) => {
            log(&format!("update feed unavailable, asking GitHub: {error}"));
            check_github(&client, current).await
        }
    }
}
/// The installer the last check offered. `install_update` takes its asset
/// from the page, so it only installs exactly this one: the page cannot
/// point the updater at some other file, even one with a matching hash.
static OFFERED: std::sync::Mutex<Option<UpdateAsset>> = std::sync::Mutex::new(None);
fn remember_offer(check: &UpdateCheck) {
    let offer = match check {
        UpdateCheck::Available { asset, .. } => Some(asset.clone()),
        _ => None,
    };
    *OFFERED.lock().unwrap_or_else(|p| p.into_inner()) = offer;
}
fn was_offered(asset: &UpdateAsset) -> bool {
    OFFERED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .is_some_and(|offered| offered == asset)
}
async fn check_feed(client: &reqwest::Client, current: &Version) -> Result<UpdateCheck, String> {
    let feed: Feed = client
        .get(UPDATE_FEED)
        .header("Cache-Control", "no-cache")
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    evaluate_feed(current, feed)
}
/// The newest release of the Windows app (`v1.2.3`): the repository also
/// holds MYLE Passwords' (`mobile-v1.2.3`), which may be the newest of all.
fn windows_release(releases: Vec<GhRelease>) -> Option<GhRelease> {
    releases.into_iter().find(|release| {
        let tag = release.tag_name.trim();
        !release.draft
            && !release.prerelease
            && tag.strip_prefix(['v', 'V']).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}
async fn check_github(client: &reqwest::Client, current: &Version) -> Result<UpdateCheck, String> {
    let response = client
        .get(format!(
            "https://api.github.com/repos/{GITHUB_REPO}/releases?per_page=30"
        ))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
        .map_err(err)?;
    // No published release yet.
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(UpdateCheck::UpToDate {
            current: current.to_string(),
            latest: current.to_string(),
        });
    }
    let releases: Vec<GhRelease> = response
        .error_for_status()
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    match windows_release(releases) {
        Some(release) => evaluate(current, release),
        None => Ok(UpdateCheck::UpToDate {
            current: current.to_string(),
            latest: current.to_string(),
        }),
    }
}
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    asset: UpdateAsset,
    on_event: Channel<DownloadEvent>,
) -> Result<(), String> {
    // Share the app-wide exclusive lane with installers and destructive system actions so an updater and firmware restart cannot cross while either one is waiting on the operating system.
    let _exclusive = jobs.start_exclusive("application-update")?;
    #[cfg(debug_assertions)]
    if demo::mode().is_some() {
        return demo::install(&on_event).await;
    }
    if !was_offered(&asset) {
        return Err("this update was not offered by the last update check; check for updates again".into());
    }
    let expected = asset
        .digest
        .as_deref()
        .and_then(parse_sha256_digest)
        .ok_or("the release asset has no SHA-256 digest, refusing to install")?;
    if !allowed_download(&asset.url) {
        return Err(format!("unexpected download location: {}", asset.url));
    }
    UPDATING.store(true, std::sync::atomic::Ordering::Relaxed);
    let _reset = ResetUpdating;
    let (stage, slot) = tauri::async_runtime::spawn_blocking(|| {
        clear_previous_stage();
        StagedUpdate::create(&update_dir())
    })
        .await
        .map_err(err)??;
    let mut started = false;
    download::download_reserved(
        &download::http_client(USER_AGENT)?,
        &asset.url,
        &stage.path,
        Some(asset.size),
        |downloaded, total| {
            let event = if started {
                DownloadEvent::Progress { downloaded, total }
            } else {
                started = true;
                DownloadEvent::Started { total }
            };
            let _ = on_event.send(event);
        },
    )
    .await?;
    let _ = on_event.send(DownloadEvent::Verifying);
    let installer = stage.verify(slot, expected).await?;
    // Keep the verified file pinned while Windows asks for publisher trust.
    // The current app stays open, and setup has not started writing files.
    let path = installer.stage.path.clone();
    let approval_event = on_event.clone();
    tauri::async_runtime::spawn_blocking(move || {
        use crate::publisher_offer::{APPROVAL_REQUIRED, requires_machine_trust, trust_machine};
        if requires_machine_trust(&path) {
            let _ = approval_event.send(DownloadEvent::AuthorizingPublisher);
            if !trust_machine()? {
                return Err(APPROVAL_REQUIRED.into());
            }
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(err)??;
    let _ = on_event.send(DownloadEvent::Installing);
    // The seamless way, as the old app's updater did it: everything slow happens while we are still on screen. The setup swaps the files in place while we run (Windows lets a running program be renamed), the new version starts, and we close once its window is up.
    if let Some(exe) = installed_exe() {
        let dir = exe.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        match live_install(&installer, &dir).await? {
            LiveInstall::Installed => {
                let _ = on_event.send(DownloadEvent::Restarting {
                    version: asset.version.clone().unwrap_or_else(|| asset_version(&asset.name)),
                });
                return hand_over(&app, &exe).await;
            }
            LiveInstall::NeedsSetup => {}
            LiveInstall::Pending { child, error } => {
                log(&format!("live setup still owned after wait failure: {error}"));
                // A live file swap must finish or roll back itself. Keep both guards even after returning control to the page.
                tokio::spawn(async move {
                    let _reset = _reset;
                    let (status, _exclusive) = owned_setup_exit(*child, _exclusive).await;
                    if status.success() {
                        // Keep the actionable timeout view until handover succeeds. Its error cannot reach the old invoke.
                        if let Err(error) = hand_over(&app, &exe).await {
                            log(&format!("late update handover failed: {error}"));
                        }
                    } else {
                        log(&format!("late live setup exited with {status}"));
                    }
                });
                return Err("Setup is taking longer than expected. MYLE can stay open; wait for setup to close before retrying the update.".into());
            }
        }
    }
    // Publisher approval is handled above. `/P` shows the setup's progress window, which starts at once, waits for this app to quit, and opens the new version half a second before it closes itself. `/UPDATE` keeps shortcuts as the user left them; `/R` asks for the relaunch.
    // The folder this copy runs from (last, as the setup reads it), not
    // whichever install the registry names: with two installs the one that
    // was running would be restarted as "updated" without being touched.
    let install_dir = installed_exe().and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut setup = installer.spawn(&["/P", "/UPDATE", "/R"], install_dir.as_deref())?;
    // Stay on screen until the setup's window is up, so there is never a moment with neither; the setup waits for us to quit before it copies.
    wait_for_setup_window(&mut setup, Duration::from_secs(10)).await?;
    // The setup owns the remainder of the install once its window is shown.
    app.exit(0);
    Ok(())
}

struct StagedUpdate {
    path: PathBuf,
    directories: Vec<File>,
}

impl StagedUpdate {
    fn create(root: &Path) -> Result<(Self, File), String> {
        let root = std::path::absolute(root).map_err(err)?;
        if root.components().any(|part| matches!(part, Component::ParentDir)) {
            return Err("The update folder contains a parent directory reference.".into());
        }

        // Pin every ancestor in order so no directory on the way to the executable can be replaced.
        let ancestors: Vec<_> = root.ancestors().filter(|dir| dir.is_absolute()).collect();
        let mut directories = Vec::with_capacity(ancestors.len() + 1);
        for path in ancestors.into_iter().rev() {
            let directory = match pin_update_directory(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    match std::fs::create_dir(path) {
                        Ok(()) => {}
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(err(error)),
                    }
                    pin_update_directory(path)
                }
                result => result,
            };
            directories.push(directory.map_err(err)?);
        }
        let directory = root.join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir(&directory).map_err(err)?;
        directories.push(pin_update_directory(&directory).map_err(err)?);
        let stage = Self {
            path: directory.join(ASSET_NAME),
            directories,
        };

        // Keep the new file at this name while the downloader opens its own writers.
        let slot = File::options()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&stage.path)
            .map_err(err)?;
        Ok((stage, slot))
    }

    async fn verify(self, slot: File, expected: String) -> Result<VerifiedUpdate, String> {
        tauri::async_runtime::spawn_blocking(move || {
            drop(slot);
            let mut file = self.pin_file()?;
            if download::hash_open_file(&mut file)? != expected {
                return Err("the downloaded update failed SHA-256 verification".into());
            }
            file.rewind().map_err(err)?;
            release_signature(authenticode_signer(&self.path, &file))?;
            Ok(VerifiedUpdate {
                _file: file,
                stage: self,
            })
        })
        .await
        .map_err(err)?
    }

    fn pin_file(&self) -> Result<File, String> {
        let file = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.path)
            .map_err(err)?;
        let attributes = file.metadata().map_err(err)?.file_attributes();
        if attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err("The downloaded update is not a regular file.".into());
        }
        Ok(file)
    }
}

impl Drop for StagedUpdate {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        drop(self.directories.pop());
        if let Some(directory) = self.path.parent() {
            let _ = std::fs::remove_dir(directory);
        }
    }
}

fn pin_update_directory(path: &Path) -> io::Result<File> {
    let directory = File::options()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let attributes = directory.metadata()?.file_attributes();
    if attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
        return Err(io::Error::other(format!(
            "The update folder {} is not a regular directory.",
            path.display()
        )));
    }
    Ok(directory)
}

struct VerifiedUpdate {
    // Drop the read lock before the stage attempts to clean up the file.
    _file: File,
    stage: StagedUpdate,
}

impl VerifiedUpdate {
    fn spawn(
        &self,
        arguments: &[&str],
        install_dir: Option<&Path>,
    ) -> Result<tokio::process::Child, String> {
        let mut installer = tokio::process::Command::new(&self.stage.path);
        installer.args(arguments);
        if let Some(dir) = install_dir {
            installer.arg(format!("/D={}", dir.display()));
        }
        installer.spawn().map_err(err)
    }
}

/// This program, when it runs from its install folder (the setup leaves its
/// file list there). A copy elsewhere, a dev build, would only restart itself.
pub(crate) fn installed_exe() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent()?.join("install.json").is_file().then_some(exe)
}
/// The installed MYLE, wherever this copy runs from: the program its setup
/// listed in "Installed apps", while it and its file list are still there.
pub(crate) fn installed_copy() -> Option<std::path::PathBuf> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let entry = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MakeYourLifeEasier")
        .ok()?;
    let location: String = entry.get_value("InstallLocation").ok()?;
    let name: String = entry.get_value("MainBinaryName").ok()?;
    // A program in that folder, never a path out of it.
    let plain = std::path::Path::new(&name).file_name() == Some(std::ffi::OsStr::new(&name));
    let dir = std::path::PathBuf::from(location.trim().trim_matches('"'));
    let exe = dir.join(&name);
    (plain && name.to_ascii_lowercase().ends_with(".exe") && exe.is_file() && dir.join("install.json").is_file())
        .then_some(exe)
}
/// Runs the setup silently in live mode and waits for it: it only swaps
/// files, so a minute is far more than it needs.
async fn live_install(setup: &VerifiedUpdate, dir: &std::path::Path) -> Result<LiveInstall, String> {
    let mut child = setup.spawn(&["/S", "/UPDATE", "/LIVE"], Some(dir))?;
    let status = match wait_for_setup(&mut child, Duration::from_secs(60)).await {
        Ok(status) => status,
        Err(error) => return Ok(LiveInstall::Pending { child: Box::new(child), error }),
    };
    if status.success() {
        log("live update installed");
        Ok(LiveInstall::Installed)
    } else {
        // Only fall back after a confirmed exit. A wait/termination error must reach the UI instead of starting a second file writer.
        log(&format!("live update exited with {status}, using the setup window"));
        Ok(LiveInstall::NeedsSetup)
    }
}
enum LiveInstall {
    Installed,
    NeedsSetup,
    Pending { child: Box<tokio::process::Child>, error: String },
}
/// Retain maintenance ownership until this exact installer has exited.
/// An OS wait failure is not evidence that it stopped writing files.
async fn owned_setup_exit<Owner: Send>(
    mut child: tokio::process::Child,
    owner: Owner,
) -> (std::process::ExitStatus, Owner) {
    let mut reported = false;
    // Waiting can fail for good (a handle Windows will not wait on): this
    // holds the update lane, so it gives up after a while instead of
    // holding it forever, and reports the setup as failed.
    for _ in 0..600 {
        match child.wait().await {
            Ok(status) => return (status, owner),
            Err(error) => {
                if !reported {
                    log(&format!("waiting for owned setup exit: {error}"));
                    reported = true;
                }
                if let Ok(Some(status)) = child.try_wait() {
                    return (status, owner);
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    log("gave up waiting for the owned setup after ten minutes");
    use std::os::windows::process::ExitStatusExt;
    (std::process::ExitStatus::from_raw(1), owner)
}
async fn wait_for_setup(
    child: &mut tokio::process::Child,
    limit: Duration,
) -> Result<std::process::ExitStatus, String> {
    match tokio::time::timeout(limit, child.wait()).await {
        Ok(status) => status.map_err(err),
        Err(_) => Err("the setup exceeded its initial wait; retaining it until exit".into()),
    }
}
async fn wait_for_setup_window(
    child: &mut tokio::process::Child,
    limit: Duration,
) -> Result<(), String> {
    let pid = child.id().ok_or("the setup already exited")?;
    let waited = tokio::task::spawn_blocking(move || shown_window::wait_for_window(pid, limit))
        .await
        .unwrap_or(shown_window::Wait::TimedOut);
    log(&format!("setup window: {waited:?}"));
    match waited {
        shown_window::Wait::Shown => Ok(()),
        shown_window::Wait::Exited => {
            let status = child.wait().await.map_err(err)?;
            Err(format!("the setup closed before its window opened ({status}); MYLE is still running"))
        }
        shown_window::Wait::TimedOut => {
            child.kill().await.map_err(err)?;
            Err("the setup did not open in time and was stopped; MYLE is still running".into())
        }
    }
}
/// After a live update the previous version's files that were still in use
/// stay behind as `*.myle-old`. Once it has quit they can go: a few tries,
/// off the main thread.
pub fn sweep_leftovers_later() {
    let Some(dir) = installed_exe().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    else {
        return;
    };
    std::thread::spawn(move || {
        for wait in [3, 20, 90] {
            std::thread::sleep(Duration::from_secs(wait));
            if !sweep(&dir) {
                return;
            }
        }
    });
}
/// Deletes `*.myle-old` under `dir`; true if any is still there.
fn sweep(dir: &std::path::Path) -> bool {
    let mut left = false;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            // The app's own data lives in the install folder too.
            Ok(kind) if kind.is_dir() && entry.file_name() == "data" => {}
            Ok(kind) if kind.is_dir() => left |= sweep(&path),
            Ok(_) if entry.file_name().to_string_lossy().ends_with(".myle-old") => {
                left |= std::fs::remove_file(&path).is_err();
            }
            _ => {}
        }
    }
    left
}
/// Supports older feeds whose installer filename contained the version.
fn asset_version(name: &str) -> String {
    name.split('_').nth(1).unwrap_or_default().to_string()
}
/// Starts the new version and quits once its window is on screen, so one of
/// the two is always visible. The single-instance lock goes first, or the new
/// version would just hand its arguments to us and exit.
///
/// "On screen" means a real, painted window (`shown_window`): not the hidden
/// helper window Tauri makes at once, which used to end this wait before the
/// new version had anything to show. Should the new version exit without a
/// window, this one stays open and says so instead of leaving nothing.
async fn hand_over(app: &AppHandle, exe: &std::path::Path) -> Result<(), String> {
    let (done, released) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        tauri_plugin_single_instance::destroy(&handle);
        let _ = done.send(());
    })
    .map_err(err)?;
    let _ = released.await;
    let started = std::time::Instant::now();
    let child = std::process::Command::new(exe)
        .arg(JUST_UPDATED_ARG)
        .current_dir(exe.parent().unwrap_or(exe))
        .spawn()
        .map_err(|e| format!("the new version could not be started: {e}"))?;
    let pid = child.id();
    let waited = tokio::task::spawn_blocking(move || shown_window::wait_for_window(pid, HAND_OVER_WAIT))
        .await
        .unwrap_or(shown_window::Wait::TimedOut);
    log(&format!("hand-over: {waited:?} after {} ms", started.elapsed().as_millis()));
    if waited == shown_window::Wait::Exited {
        // This copy stays open: it takes the lock back, so a launch meanwhile does not start a second MYLE.
        crate::hold_instance_lock();
        return Err("the new version closed before its window opened. Close MYLE and open it again to use it.".into());
    }
    app.exit(0);
    Ok(())
}
/// How long the previous version waits for the new one's window. A cold
/// WebView2 start on a slow PC takes a few seconds; past this, it quits anyway.
const HAND_OVER_WAIT: Duration = Duration::from_secs(20);
/// A short record of each update in `update.log` (the app's local data
/// folder), so a gap or a fallback to the setup window can be explained
/// afterwards. No URLs with secrets or personal data go in: only versions,
/// outcomes and timings.
pub(crate) fn log(line: &str) {
    const MAX_BYTES: u64 = 64 * 1024;
    let Ok(path) = crate::storage::local_item("update.log") else {
        return;
    };
    // Keep it small: start over once it grows past the cap.
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_BYTES) {
        let _ = std::fs::remove_file(&path);
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let entry = format!("{seconds} v{} {line}\n", env!("CARGO_PKG_VERSION"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = file.write_all(entry.as_bytes());
    }
}
/// Clears the flag however `install_update` ends.
struct ResetUpdating;
impl Drop for ResetUpdating {
    fn drop(&mut self) {
        UPDATING.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}
fn allowed_download(url: &str) -> bool {
    DOWNLOAD_PREFIXES.iter().any(|prefix| url.starts_with(prefix))
}
/// The SHA-1 thumbprint (upper-case hex) of the certificate whose embedded
/// Authenticode signature covers `path` unaltered; `Err` with Windows' code
/// otherwise. Windows checks the signature and the file's hash first: an
/// altered file is `TRUST_E_BAD_DIGEST`, an unsigned one `TRUST_E_NOSIGNATURE`.
/// MYLE's certificate is its own (no public authority issued it), so a chain
/// that ends at a root Windows does not trust is accepted here, and the
/// signer is pinned instead (`RELEASE_SIGNERS`).
fn authenticode_signer(path: &Path, installer: &File) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::Cryptography::{CERT_SHA1_HASH_PROP_ID, CertGetCertificateContextProperty};
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
        WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    const CERT_E_UNTRUSTEDROOT: i32 = 0x800B_0109_u32 as i32;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: installer.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: the buffers and open installer outlive both calls. The first
    // call opens provider state, and the second closes it after reading.
    let status = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    let signer = if status != 0 && status != CERT_E_UNTRUSTEDROOT {
        Err(format!("0x{:08X}", status as u32))
    } else {
        // SAFETY: provider data of the verification just made, still open.
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let signer = if provider.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
            if signer.is_null() || (*signer).csCertChain == 0 || (*signer).pasCertChain.is_null() || (*(*signer).pasCertChain).pCert.is_null() {
                Err("no signer certificate".to_string())
            } else {
                let mut hash = [0u8; 20];
                let mut length = hash.len() as u32;
                let ok = CertGetCertificateContextProperty(
                    (*(*signer).pasCertChain).pCert,
                    CERT_SHA1_HASH_PROP_ID,
                    hash.as_mut_ptr().cast(),
                    &mut length,
                );
                if ok == 0 || length != 20 {
                    Err("no certificate thumbprint".to_string())
                } else {
                    Ok(hash.iter().map(|b| format!("{b:02X}")).collect())
                }
            }
        }
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: closes the state the first call opened.
    unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&raw mut data).cast()) };
    signer
}
/// Whether the signer `authenticode_signer` found is one of MYLE's release certificates.
fn release_signature(signer: Result<String, String>) -> Result<(), String> {
    let thumbprint = signer.map_err(|code| format!("the downloaded update is not properly signed ({code}); it was not installed"))?;
    if !RELEASE_SIGNERS.iter().any(|known| known.eq_ignore_ascii_case(&thumbprint)) {
        return Err("the downloaded update is not signed by MYLE; it was not installed".into());
    }
    Ok(())
}
fn evaluate_feed(current: &Version, feed: Feed) -> Result<UpdateCheck, String> {
    let latest = parse_tag(&feed.version)?;
    if latest <= *current {
        return Ok(UpdateCheck::UpToDate {
            current: current.to_string(),
            latest: latest.to_string(),
        });
    }
    let installer = feed.installer;
    if !allowed_download(&installer.url) {
        return Err(format!("the update feed points outside the download hosts: {}", installer.url));
    }
    let digest = format!("sha256:{}", installer.sha256.trim());
    if parse_sha256_digest(&digest).is_none() {
        return Err("the update feed has no valid SHA-256 for the installer".into());
    }
    Ok(UpdateCheck::Available {
        current: current.to_string(),
        latest: latest.to_string(),
        notes: feed.notes,
        asset: UpdateAsset {
            name: installer.name,
            version: Some(latest.to_string()),
            url: installer.url,
            size: installer.size,
            digest: Some(digest),
        },
    })
}
fn evaluate(current: &Version, release: GhRelease) -> Result<UpdateCheck, String> {
    let latest = parse_tag(&release.tag_name)?;
    if latest <= *current {
        return Ok(UpdateCheck::UpToDate {
            current: current.to_string(),
            latest: latest.to_string(),
        });
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(ASSET_NAME))
        .ok_or_else(|| format!("release {} has no {ASSET_NAME} asset", release.tag_name))?;
    Ok(UpdateCheck::Available {
        current: current.to_string(),
        latest: latest.to_string(),
        notes: release.body.unwrap_or_default(),
        asset: UpdateAsset {
            name: asset.name,
            version: Some(latest.to_string()),
            url: asset.browser_download_url,
            size: asset.size,
            digest: asset.digest,
        },
    })
}
fn parse_tag(tag: &str) -> Result<Version, String> {
    let raw = tag.trim().trim_start_matches(['v', 'V']);
    Version::parse(raw).map_err(|e| format!("release tag {tag:?} is not a version: {e}"))
}
/// Debug builds only: `MYLE_UPDATER_DEMO=1` fakes an available update and a
/// download so the splash can be tested without a real release;
/// `MYLE_UPDATER_DEMO=offline` fakes a failed check.
#[cfg(debug_assertions)]
mod demo {
    use super::*;
    pub fn mode() -> Option<String> {
        std::env::var("MYLE_UPDATER_DEMO")
            .ok()
            .filter(|v| !v.is_empty())
    }
    pub fn check(current: &Version, mode: &str) -> Result<UpdateCheck, String> {
        if mode == "offline" {
            return Err("error sending request for url (https://api.github.com/…) (demo)".into());
        }
        Ok(UpdateCheck::Available {
            current: current.to_string(),
            latest: "9.9.9".into(),
            notes: String::new(),
            asset: UpdateAsset {
                name: ASSET_NAME.into(),
                version: Some("9.9.9".into()),
                url: String::new(),
                size: 7_400_000,
                digest: None,
            },
        })
    }
    pub async fn install(on_event: &Channel<DownloadEvent>) -> Result<(), String> {
        const TOTAL: u64 = 7_400_000;
        let _ = on_event.send(DownloadEvent::Started { total: Some(TOTAL) });
        for step in 1..=40u64 {
            tokio::time::sleep(Duration::from_millis(60)).await;
            let _ = on_event.send(DownloadEvent::Progress {
                downloaded: TOTAL * step / 40,
                total: Some(TOTAL),
            });
        }
        let _ = on_event.send(DownloadEvent::Verifying);
        tokio::time::sleep(Duration::from_millis(500)).await;
        let _ = on_event.send(DownloadEvent::AuthorizingPublisher);
        tokio::time::sleep(Duration::from_millis(700)).await;
        let _ = on_event.send(DownloadEvent::Installing);
        tokio::time::sleep(Duration::from_millis(900)).await;
        let _ = on_event.send(DownloadEvent::Restarting {
            version: "9.9.9".into(),
        });
        tokio::time::sleep(Duration::from_millis(700)).await;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn startup_defers_a_slow_lookup_and_keeps_a_ready_answer() {
        let slow = std::future::pending::<Result<UpdateCheck, String>>();
        let timeout = within_startup_budget(slow, Duration::ZERO, std::future::pending()).await.unwrap();
        assert!(timeout.is_none());

        // A window that is ready waits for the lookup a moment, not the whole budget.
        let started = std::time::Instant::now();
        let slow = std::future::pending::<Result<UpdateCheck, String>>();
        assert!(within_startup_budget(slow, Duration::from_secs(30), std::future::ready(())).await.unwrap().is_none());
        assert!(started.elapsed() >= STARTUP_CHECK_GRACE && started.elapsed() < Duration::from_secs(5));

        let ready = std::future::ready(Ok(UpdateCheck::UpToDate { current: "12.0.4".into(), latest: "12.0.4".into() }));
        let result = within_startup_budget(ready, Duration::from_secs(1), std::future::ready(())).await.unwrap();
        assert!(matches!(result, Some(UpdateCheck::UpToDate { .. })));
    }
    #[test]
    fn updater_staging_reserves_distinct_slots_and_removes_abandoned_files() {
        let root = crate::test_dirs::temp_dir("update-staging").join("update");
        let (first, first_slot) = StagedUpdate::create(&root).unwrap();
        let (second, second_slot) = StagedUpdate::create(&root).unwrap();
        assert_ne!(first.path, second.path);
        assert_eq!(first_slot.metadata().unwrap().len(), 0);
        std::fs::write(&first.path, b"synthetic update fixture").unwrap();
        let first_path = first.path.clone();
        drop(first_slot);
        drop(first);
        assert!(!first_path.parent().unwrap().exists());
        assert!(second.path.is_file());
        drop(second_slot);
    }
    #[tokio::test]
    async fn updater_staging_checks_the_digest_and_signature_on_the_pinned_file() {
        let root = crate::test_dirs::temp_dir("update-verification").join("update");
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        for (contents, reason) in [(b"bad", "SHA-256"), (b"abc", "not properly signed")] {
            let (stage, slot) = StagedUpdate::create(&root).unwrap();
            std::fs::write(&stage.path, contents).unwrap();
            let path = stage.path.clone();
            let message = stage.verify(slot, expected.into()).await.err().unwrap();
            assert!(message.contains(reason), "{message}");
            assert!(!path.parent().unwrap().exists());
        }
    }
    #[test]
    fn updater_staging_holds_the_installer_for_reading_and_blocks_writers() {
        use std::io::Read;
        use windows_sys::Win32::Storage::FileSystem::DELETE;
        let root = crate::test_dirs::temp_dir("update-pin").join("update");
        let (stage, slot) = StagedUpdate::create(&root).unwrap();
        std::fs::write(&stage.path, b"abc").unwrap();
        drop(slot);

        let mut file = stage.pin_file().unwrap();
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "abc");
        assert!(File::open(&stage.path).is_ok());
        assert!(File::options().write(true).open(&stage.path).is_err());
        assert!(File::options()
            .access_mode(DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&root)
            .is_err());
    }
    fn hidden_command(program: &str) -> tokio::process::Command {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let mut command = tokio::process::Command::new(
            std::path::PathBuf::from(windows).join("System32").join(program),
        );
        command
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        command
    }
    #[tokio::test]
    async fn a_slow_live_setup_is_not_killed_mid_transaction() {
        let mut child = hidden_command("ping.exe").args(["-n", "10", "127.0.0.1"]).spawn().unwrap();
        let result = wait_for_setup(&mut child, Duration::from_millis(50)).await;
        let stopped = child.try_wait().unwrap().is_some();
        if !stopped {
            child.kill().await.unwrap();
        }
        assert!(result.is_err());
        assert!(!stopped, "a live setup must finish or roll back its file transaction itself");
    }
    #[tokio::test]
    async fn a_slow_live_setup_blocks_retries_until_its_exact_child_exits() {
        let jobs = Jobs::default();
        let owner = jobs.start_exclusive("application-update").unwrap();
        let mut child = hidden_command("ping.exe").args(["-n", "2", "127.0.0.1"]).spawn().unwrap();
        assert!(wait_for_setup(&mut child, Duration::from_millis(50)).await.is_err());
        let waiting = tokio::spawn(owned_setup_exit(child, owner));
        assert!(jobs.start_exclusive("another-update").is_err());
        assert!(jobs.start("another-install").is_err());
        let (status, owner) = waiting.await.unwrap();
        assert!(status.success());
        assert!(jobs.start_exclusive("handover-race").is_err(), "ownership survives until the caller finishes handover");
        drop(owner);
        assert!(jobs.is_idle(), "maintenance becomes available again after setup and handover finish");
    }
    #[tokio::test]
    async fn a_setup_that_exits_without_a_window_is_an_error() {
        let mut child = hidden_command("cmd.exe").args(["/c", "exit", "1"]).spawn().unwrap();
        let result = wait_for_setup_window(&mut child, Duration::from_secs(2)).await;
        assert!(result.is_err(), "do not quit MYLE after its setup failed to open");
    }
    #[tokio::test]
    async fn a_setup_that_never_shows_a_window_is_stopped_and_reported() {
        let mut child = hidden_command("ping.exe").args(["-n", "10", "127.0.0.1"]).spawn().unwrap();
        let result = wait_for_setup_window(&mut child, Duration::from_millis(50)).await;
        let stopped = child.try_wait().unwrap().is_some();
        if !stopped {
            child.kill().await.unwrap();
        }
        assert!(result.is_err(), "MYLE must stay open when its setup does not show");
        assert!(stopped, "do not leave an invisible setup waiting to close MYLE later");
    }
    #[test]
    fn the_version_is_read_from_the_installer_name() {
        assert_eq!(asset_version("MYLE_8.2.0_x64-setup.exe"), "8.2.0");
        assert_eq!(asset_version("setup.exe"), "");
    }
    fn release(tag: &str, assets: serde_json::Value) -> GhRelease {
        serde_json::from_value(
            serde_json::json!({ "tag_name": tag, "body": "notes", "assets": assets }),
        )
        .unwrap()
    }
    fn setup_asset() -> serde_json::Value {
        serde_json::json!([
            { "name": "latest.json", "browser_download_url": "https://github.com/o/r/latest.json", "size": 1, "digest": null },
            {
                "name": "MYLE.exe",
                "browser_download_url": "https://github.com/o/r/releases/download/v1.2.0/MYLE.exe",
                "size": 4200000,
                "digest": "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
            }
        ])
    }
    #[test]
    fn newer_tag_is_available_with_the_setup_asset() {
        let current = Version::new(1, 1, 0);
        let UpdateCheck::Available {
            latest,
            asset,
            notes,
            ..
        } = evaluate(&current, release("v1.2.0", setup_asset())).unwrap()
        else {
            panic!("expected an update");
        };
        assert_eq!(latest, "1.2.0");
        assert_eq!(notes, "notes");
        assert_eq!(asset.name, "MYLE.exe");
        assert_eq!(asset.version.as_deref(), Some("1.2.0"));
        assert_eq!(asset.size, 4_200_000);
    }
    #[test]
    fn the_phone_apps_releases_are_passed_over() {
        let list: Vec<GhRelease> = serde_json::from_value(serde_json::json!([
            { "tag_name": "mobile-v9.2.4", "assets": [] },
            { "tag_name": "v9.3.0-beta.1", "prerelease": true, "assets": [] },
            { "tag_name": "v9.2.2", "body": "notes", "assets": setup_asset() },
            { "tag_name": "v9.2.1", "assets": [] }
        ]))
        .unwrap();
        assert_eq!(windows_release(list).unwrap().tag_name, "v9.2.2");
        let only_phones: Vec<GhRelease> =
            serde_json::from_value(serde_json::json!([{ "tag_name": "mobile-v1.0.0" }])).unwrap();
        assert!(windows_release(only_phones).is_none());
    }
    #[test]
    fn same_or_older_tag_is_up_to_date() {
        let current = Version::new(1, 2, 0);
        assert!(matches!(
            evaluate(&current, release("v1.2.0", setup_asset())),
            Ok(UpdateCheck::UpToDate { .. })
        ));
        assert!(matches!(
            evaluate(&current, release("1.1.9", setup_asset())),
            Ok(UpdateCheck::UpToDate { .. })
        ));
    }
    #[test]
    fn prerelease_sorts_below_release() {
        let current = Version::parse("1.2.0-beta.1").unwrap();
        assert!(matches!(
            evaluate(&current, release("v1.2.0", setup_asset())),
            Ok(UpdateCheck::Available { .. })
        ));
    }
    #[test]
    fn the_old_electron_releases_never_look_like_an_update() {
        // The repository's latest release until v7 ships: v4.8.1, with electron-builder assets and no *_x64-setup.exe at all.
        let old = release(
            "v4.8.1",
            serde_json::json!([
                { "name": "latest.yml", "browser_download_url": "https://github.com/o/r/latest.yml", "size": 564 },
                { "name": "MakeYourLifeEasier-Setup.exe", "browser_download_url": "https://github.com/o/r/s.exe", "size": 87022576 }
            ]),
        );
        let current = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        assert!(current.major >= 7);
        assert!(matches!(
            evaluate(&current, old),
            Ok(UpdateCheck::UpToDate { .. })
        ));
    }
    fn feed(version: &str, url: &str, sha256: &str) -> Feed {
        serde_json::from_value(serde_json::json!({
            "version": version,
            "notes": "notes",
            "pubDate": "2026-09-27T00:00:00Z",
            "installer": {
                "name": "MYLE.exe",
                "url": url,
                "size": 13_606_875,
                "sha256": sha256
            }
        }))
        .unwrap()
    }
    const SHA: &str = "0d4767f0bb3520ee6060bbc444c3c9851ba58888c2cb6f23c711e67910b89824";
    #[test]
    fn a_newer_feed_offers_the_r2_installer_with_its_hash() {
        let url = "https://downloads.thomast.uk/MYLE.exe";
        let UpdateCheck::Available { latest, asset, .. } =
            evaluate_feed(&Version::new(7, 0, 0), feed("7.1.0", url, SHA)).unwrap()
        else {
            panic!("expected an update");
        };
        assert_eq!(latest, "7.1.0");
        assert_eq!(asset.url, url);
        assert_eq!(asset.name, "MYLE.exe");
        assert_eq!(asset.version.as_deref(), Some("7.1.0"));
        assert_eq!(asset.digest.as_deref(), Some(&*format!("sha256:{SHA}")));
    }
    #[test]
    fn the_feed_is_not_trusted_blindly() {
        let current = Version::new(7, 0, 0);
        let good = "https://downloads.thomast.uk/MYLE.exe";
        assert!(matches!(
            evaluate_feed(&current, feed("7.0.0", good, SHA)),
            Ok(UpdateCheck::UpToDate { .. })
        ));
        assert!(evaluate_feed(&current, feed("7.1.0", "https://evil.example/x.exe", SHA)).is_err());
        assert!(evaluate_feed(&current, feed("7.1.0", good, "not-a-hash")).is_err());
        assert!(evaluate_feed(&current, feed("latest", good, SHA)).is_err());
    }
    #[test]
    fn only_the_installer_the_last_check_offered_is_installed() {
        let asset = UpdateAsset {
            name: "MYLE.exe".into(),
            version: Some("9.10.0".into()),
            url: "https://downloads.thomast.uk/MYLE.exe".into(),
            size: 13_606_875,
            digest: Some(format!("sha256:{SHA}")),
        };
        assert!(!was_offered(&asset), "nothing was offered yet");
        remember_offer(&UpdateCheck::Available {
            current: "9.9.0".into(),
            latest: "9.10.0".into(),
            notes: String::new(),
            asset: asset.clone(),
        });
        assert!(was_offered(&asset));
        // Another file on an allowed host, even with the same hash, is refused.
        let mut elsewhere = asset.clone();
        elsewhere.url = "https://github.com/someone/else/releases/download/v1/MYLE.exe".into();
        assert!(!was_offered(&elsewhere));
        let mut other_hash = asset.clone();
        other_hash.digest = Some(format!("sha256:{}", "0".repeat(64)));
        assert!(!was_offered(&other_hash));
        // A later check that finds nothing withdraws the offer.
        remember_offer(&UpdateCheck::UpToDate {
            current: "9.10.0".into(),
            latest: "9.10.0".into(),
        });
        assert!(!was_offered(&asset));
    }
    #[test]
    fn only_this_repository_and_the_update_bucket_are_download_places() {
        assert_eq!(DOWNLOAD_PREFIXES[1], format!("https://github.com/{GITHUB_REPO}/releases/download/"));
        assert!(allowed_download("https://downloads.thomast.uk/MYLE-11.0.2.exe"));
        assert!(allowed_download("https://github.com/thomasthanos/MYLE/releases/download/v11.0.2/MYLE.exe"));
        assert!(!allowed_download("https://github.com/someone/else/releases/download/v1/MYLE.exe"));
        assert!(!allowed_download("https://github.com/thomasthanos/MYLE.evil/releases/download/v1/MYLE.exe"));
    }
    /// Releases signed with ThomasT, the certificate the setup offers to trust
    /// (`installer/ThomasT.cer`, scripts/new-release-certificate.ps1), are
    /// taken as updates.
    #[test]
    fn the_certificate_the_setup_offers_signs_accepted_updates() {
        use windows_sys::Win32::Security::Cryptography::{
            CERT_SHA1_HASH_PROP_ID, CertCreateCertificateContext, CertFreeCertificateContext,
            CertGetCertificateContextProperty, X509_ASN_ENCODING,
        };
        let der = include_bytes!("../installer/ThomasT.cer");
        let mut hash = [0u8; 20];
        let mut length = hash.len() as u32;
        // SAFETY: the context made from `der` is freed after the one read.
        let read = unsafe {
            let context = CertCreateCertificateContext(X509_ASN_ENCODING, der.as_ptr(), der.len() as u32);
            assert!(!context.is_null(), "ThomasT.cer is a certificate");
            let read = CertGetCertificateContextProperty(context, CERT_SHA1_HASH_PROP_ID, hash.as_mut_ptr().cast(), &mut length);
            CertFreeCertificateContext(context);
            read
        };
        assert!(read != 0 && length == 20);
        let thumbprint: String = hash.iter().map(|b| format!("{b:02X}")).collect();
        assert!(
            RELEASE_SIGNERS.contains(&thumbprint.as_str()),
            "add {thumbprint} to RELEASE_SIGNERS, in a release signed with the old certificate"
        );
        assert!(release_signature(Ok(thumbprint)).is_ok());
    }
    #[test]
    fn an_update_must_be_signed_by_a_release_certificate() {
        let mine = RELEASE_SIGNERS[0];
        assert!(release_signature(Ok(mine.to_string())).is_ok());
        assert!(release_signature(Ok(mine.to_lowercase())).is_ok());
        assert!(release_signature(Ok("0123456789ABCDEF0123456789ABCDEF01234567".into())).is_err());
        assert!(release_signature(Err("0x80096010".into())).is_err());
    }
    #[test]
    fn an_unsigned_or_altered_file_has_no_signer() {
        let signer_for = |path: &Path| authenticode_signer(path, &File::open(path).unwrap());
        let scratch = std::env::temp_dir().join(format!("myle-authenticode-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).unwrap();
        // This test program itself: unsigned.
        let unsigned = scratch.join("unsigned.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &unsigned).unwrap();
        assert!(signer_for(&unsigned).is_err());
        // An installed MYLE (on a developer's PC): signed with one of the
        // release certificates (whichever its version was), and an altered
        // copy of it refused. Not present on CI runners.
        let installed = std::env::var_os("LOCALAPPDATA")
            .map(|local| std::path::PathBuf::from(local).join(r"ThomasThanos\MakeYourLifeEasier\uninstall.exe"))
            .filter(|path| path.is_file());
        if let Some(installed) = installed {
            let signer = signer_for(&installed).expect("an installed MYLE is signed");
            assert!(RELEASE_SIGNERS.contains(&signer.as_str()), "{signer} is not a release certificate");
            let mut bytes = std::fs::read(&installed).unwrap();
            bytes[600] ^= 0xFF;
            let altered = scratch.join("altered.exe");
            std::fs::write(&altered, bytes).unwrap();
            assert!(signer_for(&altered).is_err());
        }
        let _ = std::fs::remove_dir_all(scratch);
    }
    #[test]
    fn missing_setup_asset_is_an_error() {
        let current = Version::new(1, 0, 0);
        assert!(evaluate(&current, release("v2.0.0", serde_json::json!([]))).is_err());
    }
    #[test]
    fn bad_tag_is_an_error() {
        assert!(parse_tag("nightly").is_err());
        assert_eq!(parse_tag(" V3.4.5 ").unwrap(), Version::new(3, 4, 5));
    }
    #[test]
    fn check_result_serializes_for_the_frontend() {
        let json = serde_json::to_value(UpdateCheck::NotConfigured {
            current: "0.1.0".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "status": "notConfigured", "current": "0.1.0" })
        );
        let json = serde_json::to_value(DownloadEvent::Progress {
            downloaded: 5,
            total: Some(10),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "event": "progress", "data": { "downloaded": 5, "total": 10 } })
        );
        let json = serde_json::to_value(DownloadEvent::Verifying).unwrap();
        assert_eq!(json, serde_json::json!({ "event": "verifying" }));
    }
}
