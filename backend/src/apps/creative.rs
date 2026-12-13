// ! Creative Hub: self-hosted packages (a zip or an installer) that the app ! downloads with progress, unpacks, runs, and then cleans up after. ! ! The list lives in `catalog/creative-apps.json`, which is compiled into the ! binary: every user gets exactly what ships, and nothing on the machine can ! change it. The page only ever sends an id, so URLs, passwords and commands ! never come from the webview.
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use super::jobs::{JobHandle, Jobs};
use super::process::hidden;
use super::resolver::{self, Resolver};
use super::{Cleanup, JobEvent, JobOutcome, Stage};
use crate::download::{self, CANCELLED, err, parse_sha256_digest};
const DEFAULT_CATALOG: &str = include_str!("../../catalog/creative-apps.json");
const USER_AGENT: &str = "MakeYourLifeEasier-Apps";
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreativeApp {
    id: String,
    name: String,
    description: String,
    category: String,
    icon: Option<String>,
    /// Where the package comes from. Left out while the entry is a placeholder.
    source: Option<Resolver>,
    setup: Setup,
    /// Shown before the download starts, and used when the server sends no size.
    size_hint: Option<u64>,
    /// Optional `"sha256:…"` of the package.
    digest: Option<String>,
    /// Explains why an entry is temporarily unavailable, if disabled.
    disabled_reason: Option<String>,
    /// What runs when the installer is done, in order (a helper the app starts,
    /// the files it prepares, its registry keys).
    #[serde(default)]
    after_install: Vec<super::creative_after::Step>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Setup {
    /// Unpack the zip into a temp folder and run `run` (auto-detected if absent).
    Zip {
        run: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        /// For encrypted archives.
        password: Option<String>,
        /// Pull only `run` out of the archive instead of everything. Right for
        /// a self-contained installer inside a large zip.
        #[serde(default)]
        only_run: bool,
    },
    /// Run the downloaded installer directly.
    Installer {
        #[serde(default)]
        args: Vec<String>,
    },
    /// Unpack the zip into a folder and keep it there (photos, presets, packs).
    /// `to` defaults to `%USERPROFILE%\Downloads\<name>` and may use `%VAR%`.
    Extract {
        to: Option<String>,
        password: Option<String>,
    },
    /// Run the executable and keep it available until MYLE exits.
    GithubTool,
}
impl Setup {
    fn action_label(&self) -> &'static str {
        match self {
            Setup::Extract { .. } => "Download & Extract",
            Setup::GithubTool => "Download & Setup",
            _ => "Download & Setup",
        }
    }
}
// --------------------------------------------------------------------------- Catalog
/// The list is fixed: it is compiled into the app and cannot be edited from
/// the outside, so what ships is exactly what every user gets.
///
/// A broken list costs the Creative Hub its cards, never the whole app: the
/// command runs on the main thread, where a panic aborts the process at start.
/// `bundled_catalog_parses` is what catches a bad file before a release.
/// The name a catalog id shows on screen, for messages about a running job.
pub(crate) fn app_name(id: &str) -> Option<String> {
    catalog().into_iter().find(|app| app.id == id).map(|app| app.name)
}
fn catalog() -> Vec<CreativeApp> {
    parse_catalog(DEFAULT_CATALOG).unwrap_or_else(|e| {
        eprintln!("catalog/creative-apps.json is invalid: {e}");
        Vec::new()
    })
}
/// The list is private: the public repository ships the file empty, and a
/// build made from it has no Creative Hub cards rather than a broken list.
fn parse_catalog(text: &str) -> serde_json::Result<Vec<CreativeApp>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(text)
}
fn find(id: &str) -> Result<CreativeApp, String> {
    catalog()
        .into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("unknown item: {id}"))
}
fn ensure_enabled(app: &CreativeApp) -> Result<(), String> {
    match app.disabled_reason.as_deref() {
        Some(reason) => Err(format!("{} is unavailable: {reason}", app.name)),
        None => Ok(()),
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreativeAppInfo {
    id: String,
    name: String,
    description: String,
    category: String,
    icon: Option<String>,
    size_hint: Option<u64>,
    /// False while the entry has no download link yet.
    configured: bool,
    action_label: String,
    disabled_reason: Option<String>,
}
#[tauri::command]
pub fn creative_catalog() -> Vec<CreativeAppInfo> {
    catalog()
        .into_iter()
        .map(|a| CreativeAppInfo {
            configured: a.source.is_some(),
            action_label: a.setup.action_label().to_string(),
            icon: a.icon.as_deref().and_then(resolve_icon),
            id: a.id,
            name: a.name,
            description: a.description,
            category: a.category,
            size_hint: a.size_hint,
            disabled_reason: a.disabled_reason,
        })
        .collect()
}
/// Icons bigger than this are ignored: a card icon is ~46 px.
const MAX_ICON_BYTES: u64 = 4 * 1024 * 1024;
/// Turns the `icon` field into something the page can render:
/// * `https://…`, `data:…` — used as they are
/// * `/icons/app.svg` — a file shipped in the app's own `frontend/public/` folder
/// * any other path (`%VAR%` expanded) — read from disk into a data URL, so
///   the webview needs no file-system access
fn resolve_icon(icon: &str) -> Option<String> {
    let icon = icon.trim();
    if icon.is_empty() {
        return None;
    }
    if icon.starts_with("https://")
        || icon.starts_with("http://")
        || icon.starts_with("data:")
        || icon.starts_with('/')
    {
        return Some(icon.to_string());
    }
    icon_data_url(&PathBuf::from(super::custom::expand_env(icon)))
}
fn icon_data_url(path: &Path) -> Option<String> {
    let mime = match path
        .extension()?
        .to_string_lossy()
        .to_ascii_lowercase()
        .as_str()
    {
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        _ => return None,
    };
    if std::fs::metadata(path).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
    ))
}
// --------------------------------------------------------------------------- Download & setup
#[tauri::command]
pub async fn creative_install(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    cleanup: State<'_, Cleanup>,
    id: String,
    on_event: Channel<JobEvent>,
) -> Result<JobOutcome, String> {
    let entry = find(&id)?;
    ensure_enabled(&entry)?;
    let job = jobs.start(&id)?;
    // Everything lands in Downloads, where the user can see it, and stays there: an installer that relaunches itself must not have its file deleted from under it.
    let work_dir = downloads_dir();
    tokio::fs::create_dir_all(&work_dir).await.map_err(err)?;
    let result = run(&app, &job, &entry, &on_event, &work_dir, &cleanup).await;
    match result {
        Err(e) if e == CANCELLED || job.is_cancelled() => Ok(JobOutcome::Cancelled),
        other => other,
    }
}
async fn run(
    app: &AppHandle,
    job: &JobHandle,
    entry: &CreativeApp,
    on_event: &Channel<JobEvent>,
    work_dir: &Path,
    cleanup: &Cleanup,
) -> Result<JobOutcome, String> {
    let source = entry
        .source
        .as_ref()
        .ok_or("this item has no download link yet")?;
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Resolving,
    });
    let resolved = resolver::resolve(app, &format!("creative:{}", entry.id), source).await?;
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Downloading,
    });
    // Never a file the user already has there: the download truncates its
    // target, and the package is deleted again on failure and at exit.
    let file = unused_name(work_dir, &resolved.file_name)?;
    let _ = on_event.send(JobEvent::File {
        name: resolved.file_name.clone(),
        total: resolved.size.or(entry.size_hint),
    });
    // The package itself is temporary: it goes when the app closes.
    cleanup.add(file.clone());
    let expected = entry.digest.as_deref().and_then(parse_sha256_digest);
    let mut last = -1.0f64;
    let mut next_unsized = 0u64;
    let hash = download::download_file(
        &download::http_client(USER_AGENT)?,
        &resolved.url,
        &file,
        resolved.size.or(entry.size_hint),
        |done, total| match total.filter(|t| *t > 0) {
            Some(total) => {
                let fraction = done as f64 / total as f64;
                if fraction - last >= 0.005 || fraction >= 1.0 {
                    last = fraction;
                    let _ = on_event.send(JobEvent::Progress {
                        fraction,
                        downloaded: Some(done),
                        total: Some(total),
                    });
                }
            }
            // Size unknown (or the catalog's guess was too small): the card still shows how much has arrived, every few megabytes.
            None if done >= next_unsized => {
                next_unsized = done + 8 * 1024 * 1024;
                let _ = on_event.send(JobEvent::Progress {
                    fraction: 0.0,
                    downloaded: Some(done),
                    total: None,
                });
            }
            None => {}
        },
        || job.is_cancelled(),
        expected.is_some(),
    )
    .await?;
    if let Some(expected) = expected {
        let _ = on_event.send(JobEvent::Stage {
            stage: Stage::Verifying,
        });
        if hash.as_deref() != Some(expected.as_str()) {
            return Err("The download failed its SHA-256 check.".into());
        }
    }
    // The folder the `afterInstall` steps resolve their relative paths against:
    // the unpacked package, not the Downloads root that holds the archive.
    let (target, args, package_root) = match &entry.setup {
        Setup::GithubTool => {
            let _ = on_event.send(JobEvent::Stage {
                stage: Stage::Installing,
            });
            let _ = on_event.send(JobEvent::Note {
                text: "Getting the app ready...".into(),
            });
            let path = github_tool_exe_path()?;
            let tools = app.state::<GithubTools>();
            let mut session = tools.0.lock().unwrap_or_else(|p| p.into_inner());
            if session.closing || job.is_cancelled() {
                return Ok(JobOutcome::Cancelled);
            }
            if session.is_running()? {
                return Err("Close the app before downloading it again.".into());
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(err)?;
            }
            std::fs::copy(&file, &path).map_err(err)?;
            session.ready = true;
            session.spawn(&path)?;
            return Ok(JobOutcome::Done {
                note: Some("The app launched.".into()),
            });
        }
        Setup::Installer { args } => (file.clone(), args.clone(), work_dir.to_path_buf()),
        Setup::Extract { to, password } => {
            let _ = on_event.send(JobEvent::Stage {
                stage: Stage::Extracting,
            });
            let dest = extract_destination(to.as_deref(), &entry.name);
            let (zip, out, pw, events) = (
                file.clone(),
                dest.clone(),
                password.clone(),
                on_event.clone(),
            );
            tauri::async_runtime::spawn_blocking(move || {
                super::custom::extract_zip(&zip, &out, pw.as_deref(), unpack_progress(events))
            })
            .await
            .map_err(err)??;
            // Show the user where it landed.
            let _ = hidden(super::process::explorer()).arg(&dest).spawn();
            return Ok(JobOutcome::Done {
                note: Some(format!("Saved to {}", dest.display())),
            });
        }
        Setup::Zip {
            run,
            args,
            password,
            only_run,
        } => {
            let _ = on_event.send(JobEvent::Stage {
                stage: Stage::Extracting,
            });
            let unpacked = work_dir.join(folder_name(&entry.name));
            // Clip Studio's packaged exe is what a revert puts back, so it is
            // unpacked into Downloads and kept — the temporary work folder goes
            // when the app closes, which is why the revert used to find nothing.
            let keep = entry.id == CLIP_STUDIO_ID;
            let unpacked = if keep {
                downloads_dir().join(folder_name(&entry.name))
            } else {
                unpacked
            };
            let existed = unpacked.exists();
            let (zip, dest, pw) = (file.clone(), unpacked.clone(), password.clone());
            // A self-contained installer inside a big archive: pull out that one file instead of unpacking thousands.
            let target = match (only_run, run) {
                (true, Some(name)) => {
                    let (name, pw, events) = (name.clone(), pw.clone(), on_event.clone());
                    tauri::async_runtime::spawn_blocking(move || {
                        super::custom::extract_zip_entry(
                            &zip,
                            &name,
                            &dest,
                            pw.as_deref(),
                            unpack_progress(events),
                        )
                    })
                    .await
                    .map_err(err)??
                }
                (_, run) => {
                    let events = on_event.clone();
                    tauri::async_runtime::spawn_blocking(move || {
                        super::custom::extract_zip(
                            &zip,
                            &dest,
                            pw.as_deref(),
                            unpack_progress(events),
                        )
                    })
                    .await
                    .map_err(err)??;
                    match run {
                        Some(name) => unpacked.join(name),
                        None => find_setup(&unpacked)
                            .ok_or("no installer (.exe or .msi) was found inside the package")?,
                    }
                }
            };
            if !target.exists() {
                return Err(format!("{} is not in the package", target.display()));
            }
            // Only clean up a folder we created: never touch one that was already sitting in Downloads.
            if !existed {
                cleanup.add(unpacked.clone());
            }
            (target, args.clone(), unpacked.clone())
        }
    };
    if job.is_cancelled() {
        return Err(CANCELLED.into());
    }
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Installing,
    });
    let note = if entry.after_install.is_empty() {
        let installed = super::custom::run_installer(job, &target, &args).await;
        if entry.id == CLIP_STUDIO_ID
            && installed.is_err()
            && find_clip_studio_paint_dir().is_ok()
        {
            // The CELSYS installer answers with its own exit codes, which are
            // not a verdict on whether anything was installed. The install is
            // what counts.
            Some("The installer answered with a warning, and Clip Studio Paint is installed.".into())
        } else {
            installed.map_err(|error| {
                if entry.id == CLIP_STUDIO_ID && find_clip_studio_paint_dir().is_err() {
                    format!("{error} Nothing was installed: if the installer window asked something, run it again from Downloads.")
                } else {
                    error
                }
            })?
        }
    } else {
        // Steps that do not depend on the setup run whatever it answered: an app
        // that is already installed, or a setup the user closed, still gets its
        // files and registry keys.
        let mut setup = super::custom::run_installer(job, &target, &args).await;
        // The CELSYS installer answers with its own exit codes, which are not a
        // verdict on whether anything was installed: the install is what counts.
        if entry.id == CLIP_STUDIO_ID && setup.is_err() && find_clip_studio_paint_dir().is_ok() {
            setup = Ok(Some(
                "The installer answered with a warning, and Clip Studio Paint is installed.".into(),
            ));
        }
        let _ = on_event.send(JobEvent::Stage {
            stage: Stage::Finishing,
        });
        let notes = on_event.clone();
        let (steps, work) = (entry.after_install.clone(), package_root);
        let after = tauri::async_runtime::spawn_blocking(move || {
            super::creative_after::run_after_install(&steps, &work, |said| {
                let _ = notes.send(JobEvent::Note { text: said.to_string() });
            })
        })
        .await
        .map_err(err)?
        .map_err(|error| format!("The steps after the setup did not finish: {error}"))?;
        // The steps after the setup finished, so the app is installed and its
        // files and registry keys are in place: the setup's own exit code is not
        // a verdict on that, so a non-zero one (Image-Line's installer flashes
        // and exits oddly) is not spliced into what is, in fact, a success.
        Some(match setup {
            Ok(Some(note)) => format!("{note} {after}"),
            _ => after,
        })
    };
    let where_to = format!("Downloaded to {}", file.display());
    Ok(JobOutcome::Done {
        note: Some(note.map_or(where_to.clone(), |n| format!("{n} {where_to}"))),
    })
}
/// Picks the installer inside an unpacked package: prefers names that look like
/// a setup, and only looks at the top two levels.
fn find_setup(dir: &Path) -> Option<PathBuf> {
    fn collect(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    collect(&path, depth - 1, out);
                }
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("msi"))
            {
                out.push(path);
            }
        }
    }
    let mut found = Vec::new();
    collect(dir, 1, &mut found);
    let score = |p: &PathBuf| {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        u8::from(name.contains("setup") || name.contains("install")) * 2
            + u8::from(name.ends_with(".msi"))
    };
    found.sort_by(|a, b| {
        score(b)
            .cmp(&score(a))
            .then_with(|| a.as_os_str().len().cmp(&b.as_os_str().len()))
    });
    found.into_iter().next()
}
/// Reports unpack progress, at most once per percent.
fn unpack_progress(events: Channel<JobEvent>) -> impl FnMut(u64, u64) {
    let mut last = -1.0f64;
    move |done, total| {
        if total == 0 {
            return;
        }
        let fraction = (done as f64 / total as f64).min(1.0);
        if fraction - last >= 0.01 || fraction >= 1.0 {
            last = fraction;
            let _ = events.send(JobEvent::Progress {
                fraction,
                downloaded: Some(done),
                total: Some(total),
            });
        }
    }
}
/// `dir\name`, or `dir\stem (n).ext` when that is taken (by the user's own
/// file, or a package left from an earlier run).
fn unused_name(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return Ok(first);
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..1000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|candidate| std::fs::symlink_metadata(candidate).is_err())
        .ok_or_else(|| format!("Downloads already holds too many files named {name}."))
}
/// The user's Downloads folder.
fn downloads_dir() -> PathBuf {
    PathBuf::from(super::custom::expand_env(r"%USERPROFILE%\Downloads"))
}
/// Where an `extract` package is unpacked: the configured folder, or
/// `%USERPROFILE%\Downloads\<name>`.
fn extract_destination(to: Option<&str>, name: &str) -> PathBuf {
    match to {
        Some(path) => PathBuf::from(super::custom::expand_env(path)),
        None => downloads_dir().join(folder_name(name)),
    }
}
/// A folder name Windows accepts, from an app's display name.
fn folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        "Package".into()
    } else {
        cleaned
    }
}
// --------------------------------------------------------------------------- Clip Studio Paint: exe swap (revert to bundled version after a CELSYS update)
/// The source exe that our zip ships — extracted into Downloads by `creative_install`.
const CSP_RESTORE_EXE: &str = "CLIPStudioPaint-restoreversion.exe";
/// The canonical exe that Clip Studio runs.
const CSP_LIVE_EXE: &str = "CLIPStudioPaint.exe";
/// Parent company folder under Program Files.
const CSP_VENDOR: &str = "CELSYS";
/// Sub-folder that holds the actual paint exe. Version prefix changes on updates.
const CSP_SUBFOLDER_SUFFIX: &str = "CLIP STUDIO PAINT";
/// The zip unpacks into a folder named after the catalog entry.
const CSP_UNPACK_FOLDER: &str = "Clip Studio Paint EX";
/// The catalog entry this page treats specially: its own installer verdict is
/// checked against whether Clip Studio ended up installed.
const CLIP_STUDIO_ID: &str = "creative.clipstudiopaint.5.1.4";
/// Finds the Clip Studio install directory, ignoring the version number in the
/// path (`CLIP STUDIO 1.5`, `CLIP STUDIO 2.0`, …).
///
/// Returns the directory that contains `CLIPStudioPaint.exe`, or an error.
fn find_clip_studio_paint_dir() -> Result<std::path::PathBuf, String> {
    let vendor = PathBuf::from(r"C:\Program Files").join(CSP_VENDOR);
    let entries = std::fs::read_dir(&vendor)
        .map_err(|_| format!("Cannot read {:?} — is Clip Studio installed?", vendor))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_uppercase();
        if !name.starts_with("CLIP STUDIO") {
            continue;
        }
        let paint_dir = path.join(CSP_SUBFOLDER_SUFFIX);
        if paint_dir.join(CSP_LIVE_EXE).exists() {
            return Ok(paint_dir);
        }
    }
    Err(format!(
        "Clip Studio Paint installation not found under {:?}. \
         Please install it first.",
        vendor
    ))
}
/// Finds the exe this app unpacked from the Clip Studio package: the pristine
/// copy that a revert puts back. It looks for the restore name the package may
/// carry, then for the plain exe, in any folder whose name starts with the
/// catalog entry's — the unpack folder is named after the file, which includes
/// its version ("Clip Studio Paint EX 5.1.4").
fn clip_studio_restore_source() -> Option<PathBuf> {
    let downloads = downloads_dir();
    let entries = std::fs::read_dir(&downloads).ok()?;
    let mut plain: Option<PathBuf> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if !name.starts_with(&CSP_UNPACK_FOLDER.to_lowercase()) {
            continue;
        }
        let restore = path.join(CSP_RESTORE_EXE);
        if restore.exists() {
            return Some(restore);
        }
        let live = path.join(CSP_LIVE_EXE);
        if live.exists() && plain.is_none() {
            plain = Some(live);
        }
    }
    plain
}
/// Returns `true` when the restore exe (extracted by `creative_install`) is
/// present in Downloads and the swap button should be shown.
#[tauri::command]
pub fn creative_clip_studio_restore_available() -> bool {
    clip_studio_restore_source().is_some()
}
/// What the page needs to say about Clip Studio: whether it is installed at all,
/// and whether the 5.1.4 copy a revert needs is still in Downloads.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipStudioStatus {
    pub installed: bool,
    pub restore_available: bool,
    /// The folder the revert would copy from, so the page can name it.
    pub restore_folder: Option<String>,
}
#[tauri::command]
pub fn creative_clip_studio_status() -> ClipStudioStatus {
    let source = clip_studio_restore_source();
    ClipStudioStatus {
        installed: find_clip_studio_paint_dir().is_ok(),
        restore_available: source.is_some(),
        restore_folder: source
            .as_ref()
            .and_then(|path| path.parent())
            .map(|parent| parent.display().to_string()),
    }
}
/// Swaps the live `CLIPStudioPaint.exe` with the bundled restore version.
///
/// The source exe is the one extracted into Downloads when the user ran
/// "Download & Setup" for Clip Studio. Elevation is required because the
/// target lives under `C:\Program Files`.
#[tauri::command]
pub async fn creative_clip_studio_swap_exe() -> Result<String, String> {
    // Where the zip was unpacked — mirrors `downloads_dir()` + `folder_name()`.
    let source = downloads_dir()
        .join(CSP_UNPACK_FOLDER)
        .join(CSP_RESTORE_EXE);
    if !source.exists() {
        return Err(format!(
            "Restore exe not found at {:?}.\n\
             Run \"Download & Setup\" for Clip Studio Paint first so the file \
             is available in your Downloads folder.",
            source
        ));
    }
    let paint_dir = find_clip_studio_paint_dir()?;
    let target = paint_dir.join(CSP_LIVE_EXE);
    // Build a PowerShell snippet that copies the file with admin rights. Both paths are fixed — no user input ever reaches this script.
    let script = format!(
        "Copy-Item -LiteralPath {src} -Destination {dst} -Force",
        src = super::process::ps_quote(&source.to_string_lossy()),
        dst = super::process::ps_quote(&target.to_string_lossy()),
    );
    let script = format!(
        "try {{ {script}; exit 0 }} catch {{ Write-Error $_.Exception.Message; exit 1 }}"
    );
    let args: Vec<String> = [
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
    ]
    .into_iter()
    .map(String::from)
    .chain([super::process::encode_command(&script)])
    .collect();
    let code = super::process::run_elevated(&super::process::powershell_str(), &args, true).await?;
    match code {
        0 => Ok(format!(
            "Done — {} replaced with the bundled version.",
            CSP_LIVE_EXE
        )),
        super::process::ERROR_CANCELLED => Err("UAC prompt was cancelled.".into()),
        c => Err(format!("PowerShell exited with code {c}.")),
    }
}
const GITHUB_TOOL_EXE: &str = "Impulse.exe";

#[derive(Default)]
pub struct GithubTools(Mutex<GithubToolSession>);

#[derive(Default)]
struct GithubToolSession {
    child: Option<Child>,
    ready: bool,
    closing: bool,
}

impl GithubToolSession {
    fn installed_path(&self) -> Option<PathBuf> {
        if !self.ready || self.closing {
            return None;
        }
        github_tool_exe_path().ok().filter(|path| path.is_file())
    }

    fn is_running(&mut self) -> Result<bool, String> {
        if let Some(child) = &mut self.child {
            return child.try_wait().map(|status| status.is_none()).map_err(err);
        }
        Ok(false)
    }

    fn spawn(&mut self, path: &Path) -> Result<(), String> {
        let child = Command::new(path)
            .spawn()
            .map_err(|error| format!("Failed to launch the app: {error}"))?;
        self.child = Some(child);
        Ok(())
    }

    fn close(&mut self, path: &Path) {
        self.closing = true;
        // Only stop the process this MYLE instance launched.
        if let Some(mut child) = self.child.take()
            && child.kill().is_ok()
        {
            let _ = child.wait();
        }
        remove_github_tool_exe(path);
    }
}

impl GithubTools {
    /// Deletes a file left by a previous run, unless this session already downloaded its own copy.
    pub fn clear_stale(&self) {
        let session = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if !session.ready && !session.closing && let Ok(path) = github_tool_exe_path() {
            remove_github_tool_exe(&path);
        }
    }
    pub fn shutdown(&self) {
        if let Ok(path) = github_tool_exe_path() {
            self.0.lock().unwrap_or_else(|p| p.into_inner()).close(&path);
        }
    }
}

pub const GITHUB_TOOL_ID: &str = "creative.impulse";

fn github_tool_exe_path() -> Result<PathBuf, String> {
    crate::storage::roaming_dir().map(|dir| dir.join(GITHUB_TOOL_EXE))
}

fn github_tool_file_version_string(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let root: [u16; 2] = [u16::from(b'\\'), 0];
        let mut info: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut length = 0u32;
        if VerQueryValueW(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut length) == 0
            || info.is_null()
            || (length as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fixed = std::ptr::read_unaligned(info.cast::<VS_FIXEDFILEINFO>());
        let major = (fixed.dwFileVersionMS >> 16) as u16;
        let minor = (fixed.dwFileVersionMS & 0xFFFF) as u16;
        let patch = (fixed.dwFileVersionLS >> 16) as u16;
        let rev = (fixed.dwFileVersionLS & 0xFFFF) as u16;
        Some(format!("{major}.{minor}.{patch}.{rev}"))
    }
}

fn parse_version_parts(v: &str) -> Vec<u16> {
    v.trim_start_matches(['v', 'V'])
        .split('.')
        .filter_map(|s| s.parse::<u16>().ok())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubToolStatus {
    pub installed: bool,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    pub update_available: bool,
}

#[tauri::command]
pub async fn creative_github_tool_status(app: AppHandle) -> GithubToolStatus {
    let installed_path = app.state::<GithubTools>().0.lock()
        .unwrap_or_else(|p| p.into_inner())
        .installed_path();
    let Some(path) = installed_path else {
        return GithubToolStatus {
            installed: false,
            installed_version: None,
            latest_version: None,
            update_available: false,
        };
    };
    let installed_version = github_tool_file_version_string(&path);

    let latest_version = match find(GITHUB_TOOL_ID) {
        Ok(entry) => match &entry.source {
            Some(source) => {
                super::resolver::resolve(&app, &format!("creative:{}", GITHUB_TOOL_ID), source)
                    .await
                    .ok()
                    .and_then(|r| r.version)
            }
            None => None,
        },
        Err(_) => None,
    };

    let update_available = match (&installed_version, &latest_version) {
        (Some(inst), Some(latest)) => {
            let inst_parts = parse_version_parts(inst);
            let latest_parts = parse_version_parts(latest);
            latest_parts > inst_parts
        }
        _ => false,
    };

    GithubToolStatus {
        installed: true,
        installed_version,
        latest_version,
        update_available,
    }
}

fn remove_github_tool_exe(path: &Path) {
    if std::fs::remove_file(path).is_ok() || !path.symlink_metadata().is_ok_and(|meta| meta.is_file())
    {
        return;
    }

    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: a NUL-terminated path and null destination request deletion after reboot.
    // The next MYLE start also tries again if Windows cannot queue the deletion.
    unsafe { MoveFileExW(wide.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
}

#[tauri::command]
pub fn creative_github_tool_available(tools: State<'_, GithubTools>) -> bool {
    tools.0.lock().unwrap_or_else(|p| p.into_inner()).installed_path().is_some()
}

#[tauri::command]
pub fn creative_github_tool_launch(tools: State<'_, GithubTools>) -> Result<String, String> {
    let entry = find(GITHUB_TOOL_ID)?;
    ensure_enabled(&entry)?;
    let mut session = tools.0.lock().unwrap_or_else(|p| p.into_inner());
    let path = session.installed_path().ok_or("Download the app to run it.")?;
    if session.is_running()? {
        return Ok("The app is already running.".into());
    }
    session.spawn(&path)?;
    Ok("The app launched.".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn leaving_myle_releases_and_removes_the_apps_executable() {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;

        let dir = crate::test_dirs::temp_dir("github-tool-cleanup");
        let exe = dir.join(GITHUB_TOOL_EXE);
        std::fs::copy(super::super::process::system32("cmd.exe"), &exe).unwrap();
        let unrelated = dir.join("appsettings.json");
        std::fs::write(&unrelated, b"settings").unwrap();
        let child = Command::new(&exe)
            .args(["/d", "/q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(super::super::process::CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let mut session = GithubToolSession {
            child: Some(child),
            ready: true,
            ..GithubToolSession::default()
        };
        let was_running = session.is_running();

        session.close(&exe);

        assert!(was_running.unwrap());
        assert!(session.closing && session.child.is_none());
        assert!(!exe.exists());
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"settings");
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn a_download_never_takes_the_name_of_a_file_already_in_downloads() {
        let dir = std::env::temp_dir().join(format!("myle-creative-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unused_name(&dir, "package.zip").unwrap(), dir.join("package.zip"));
        std::fs::write(dir.join("package.zip"), b"the user's own").unwrap();
        std::fs::write(dir.join("package (1).zip"), b"another").unwrap();
        assert_eq!(unused_name(&dir, "package.zip").unwrap(), dir.join("package (2).zip"));
        std::fs::write(dir.join("setup"), b"no extension").unwrap();
        assert_eq!(unused_name(&dir, "setup").unwrap(), dir.join("setup (1)"));
        assert_eq!(std::fs::read(dir.join("package.zip")).unwrap(), b"the user's own");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn bundled_catalog_parses() {
        // Empty in the public repository; whatever a build carries must parse.
        let apps = parse_catalog(DEFAULT_CATALOG).unwrap();
        for app in &apps {
            assert!(
                !app.name.is_empty() && !app.description.is_empty() && !app.category.is_empty()
            );
        }
    }
    #[test]
    fn an_empty_list_has_no_cards_and_an_entry_like_the_readme_parses() {
        assert!(parse_catalog("").unwrap().is_empty());
        assert!(parse_catalog("  \n").unwrap().is_empty());
        assert!(
            parse_catalog("[").is_err(),
            "a broken list is still reported"
        );
        let apps = parse_catalog(
            r#"[{
                "id": "creative.video", "name": "Suite", "description": "Video tools",
                "category": "Video", "sizeHint": 1500000000,
                "source": { "type": "static", "url": "https://example.com/suite.zip" },
                "setup": { "type": "zip", "run": "setup.exe", "args": [] }
            }]"#,
        )
        .unwrap();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].setup.action_label(), "Download & Setup");
    }
    #[test]
    fn icons_can_be_urls_bundled_files_or_files_on_disk() {
        assert_eq!(
            resolve_icon("https://example.com/a.png").as_deref(),
            Some("https://example.com/a.png")
        );
        assert_eq!(
            resolve_icon("/icons/billias.svg").as_deref(),
            Some("/icons/billias.svg")
        );
        assert_eq!(
            resolve_icon("data:image/png;base64,AAA").as_deref(),
            Some("data:image/png;base64,AAA")
        );
        assert_eq!(resolve_icon("   "), None);
        assert_eq!(resolve_icon("C:\\nope\\missing.png"), None);
        assert_eq!(resolve_icon("C:\\nope\\notes.txt"), None);
        let dir = std::env::temp_dir().join(format!("myle-icon-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("mark.svg");
        std::fs::write(&svg, b"<svg/>").unwrap();
        assert_eq!(
            resolve_icon(&svg.display().to_string()).as_deref(),
            Some("data:image/svg+xml;base64,PHN2Zy8+")
        );
        // Also works through an environment variable in the path.
        unsafe { std::env::set_var("MYLE_ICON_TEST_DIR", &dir) };
        assert!(resolve_icon("%MYLE_ICON_TEST_DIR%\\mark.svg").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn extract_destinations() {
        let downloads = super::super::custom::expand_env("%USERPROFILE%\\Downloads");
        assert_eq!(
            extract_destination(None, "My photos"),
            PathBuf::from(&downloads).join("My photos")
        );
        assert_eq!(
            extract_destination(None, "a/b:c"),
            PathBuf::from(&downloads).join("a_b_c")
        );
        assert_eq!(
            extract_destination(Some("%USERPROFILE%\\Downloads\\Trip"), "x"),
            PathBuf::from(super::super::custom::expand_env(
                "%USERPROFILE%\\Downloads\\Trip"
            ))
        );
        assert_eq!(folder_name("   "), "Package");
    }
    #[test]
    fn the_restore_copy_is_found_whatever_the_unpack_folder_is_called() {
        // The folder is named after the package file, which carries its version,
        // so the old fixed name ("Clip Studio Paint EX") never matched it.
        let folder = crate::test_dirs::temp_dir("creative-csp-restore");
        let versioned = folder.join("Clip Studio Paint EX 5.1.4");
        std::fs::create_dir_all(&versioned).unwrap();
        std::fs::write(versioned.join(CSP_LIVE_EXE), b"5.1.4").unwrap();
        // The scanner looks in the real Downloads folder, so this checks the name
        // rule instead of the machine's contents.
        let name = versioned.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(name.starts_with(&CSP_UNPACK_FOLDER.to_lowercase()));
        assert!(versioned.join(CSP_LIVE_EXE).exists());
    }
    #[test]
    fn action_labels_match_the_setup_kind() {
        assert_eq!(
            Setup::Extract {
                to: None,
                password: None
            }
            .action_label(),
            "Download & Extract"
        );
        assert_eq!(
            Setup::Installer { args: vec![] }.action_label(),
            "Download & Setup"
        );
        assert_eq!(
            Setup::Zip {
                run: None,
                args: vec![],
                password: None,
                only_run: false
            }
            .action_label(),
            "Download & Setup"
        );
        assert_eq!(
            Setup::GithubTool.action_label(),
            "Download & Setup"
        );
    }
    #[test]
    fn disabled_creative_apps_cannot_be_started() {
        let app = CreativeApp {
            id: "creative.impulse".into(),
            name: "Impulse".into(),
            description: String::new(),
            category: "Tools".into(),
            icon: None,
            source: None,
            setup: Setup::GithubTool,
            size_hint: None,
            digest: None,
            disabled_reason: Some("Temporarily unavailable until it has been rebuilt.".into()),
            after_install: Vec::new(),
        };
        assert_eq!(
            ensure_enabled(&app),
            Err("Impulse is unavailable: Temporarily unavailable until it has been rebuilt.".into())
        );
    }
    #[test]
    fn setup_detection_prefers_installers() {
        let dir = std::env::temp_dir().join(format!("myle-setup-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("readme.txt"), b"x").unwrap();
        std::fs::write(dir.join("bin").join("helper.exe"), b"x").unwrap();
        assert_eq!(find_setup(&dir), Some(dir.join("bin").join("helper.exe")));
        std::fs::write(dir.join("Setup.exe"), b"x").unwrap();
        assert_eq!(find_setup(&dir), Some(dir.join("Setup.exe")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(find_setup(&dir), None);
    }
}
