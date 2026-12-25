// ! Apps that are not in winget. They download straight from the vendor, and a ! resolver finds the newest download URL (cached for 6 hours). ! ! The catalog is compiled into the binary (`catalog/custom-apps.json`) and the ! page only ever sends an app id, so the webview cannot make the app download ! or run anything that is not listed there.
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::Stdio;
use std::sync::LazyLock;
use regex_lite::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::AppHandle;
use tauri::State;
use tauri::ipc::Channel;
use super::jobs::{JobHandle, Jobs};
use super::process::{
    ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, encode_command, hidden, run_elevated,
};
use super::resolver::{self, Resolved, Resolver};
use super::{JobEvent, JobOutcome, Stage};
use crate::download::{self, CANCELLED, err, parse_sha256_digest};
const CATALOG_JSON: &str = include_str!("../../catalog/custom-apps.json");
const USER_AGENT: &str = "MakeYourLifeEasier-Apps";
const BETTERDISCORD_ID: &str = "Custom.BetterDiscord";
/// Written next to portable/zip installs to remember the installed version.
const VERSION_MARKER: &str = ".myle-version";
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CustomApp {
    id: String,
    name: String,
    site: Option<String>,
    icon: Option<String>,
    category: Option<String>,
    /// Updates itself, so version differences never count as an update.
    #[serde(default)]
    self_updating: bool,
    /// Apps that cannot be active at the same time as this one.
    #[serde(default)]
    conflicts: Vec<String>,
    resolver: Resolver,
    install: InstallKind,
    #[serde(default)]
    detect: Detect,
    activate: Option<Activate>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum InstallKind {
    /// Runs the downloaded installer (`.exe` or `.msi`) with `args`.
    Installer {
        #[serde(default)]
        args: Vec<String>,
        /// Authenticode signer used when the vendor does not publish SHA-256.
        publisher: Option<String>,
    },
    /// Copies the downloaded exe to `%LOCALAPPDATA%\Programs\<dir>\<exe>`.
    Portable { dir: String, exe: String },
    /// Extracts to `%LOCALAPPDATA%\Programs\<dir>`, then optionally runs `run`.
    Zip { dir: String, run: Option<String> },
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Detect {
    /// Regex on DisplayName under the Uninstall registry keys.
    display_name: Option<String>,
    /// File whose existence means "installed" (`%VAR%` expanded).
    path: Option<String>,
    /// More files that also mean "installed": a mod leaves its own data folder
    /// behind even when its installer has been removed.
    #[serde(default)]
    extra_paths: Vec<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Activate {
    label: String,
    action: ActivateAction,
    /// Files that exist once activation is in effect (`%VAR%` expanded, `*`
    /// picks the newest match, e.g. Discord's latest `app-*` folder).
    #[serde(default)]
    done: Vec<String>,
    /// Run the activation right after a successful install.
    #[serde(default)]
    after_install: bool,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ActivateAction {
    /// Start Menu shortcut to the installed exe.
    Shortcut,
    Run {
        exe: String,
        #[serde(default)]
        args: Vec<String>,
    },
}
static CATALOG: LazyLock<Vec<CustomApp>> = LazyLock::new(|| {
    serde_json::from_str(CATALOG_JSON).expect("catalog/custom-apps.json is invalid")
});
pub(super) fn app_name(id: &str) -> Option<String> {
    find(id).ok().map(|app| app.name.to_string())
}
fn find(id: &str) -> Result<&'static CustomApp, String> {
    CATALOG
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("unknown custom app: {id}"))
}
// --------------------------------------------------------------------------- Catalog and status for the page
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomAppInfo {
    id: String,
    name: String,
    site: Option<String>,
    icon: Option<String>,
    category: Option<String>,
    self_updating: bool,
    conflicts: Vec<String>,
    activate_label: Option<String>,
    activate_after_install: bool,
}
#[tauri::command]
pub fn apps_custom_catalog() -> Vec<CustomAppInfo> {
    CATALOG
        .iter()
        .map(|a| CustomAppInfo {
            id: a.id.clone(),
            name: a.name.clone(),
            site: a.site.clone(),
            icon: a.icon.clone(),
            category: a.category.clone(),
            self_updating: a.self_updating,
            conflicts: a.conflicts.clone(),
            activate_label: a.activate.as_ref().map(|x| x.label.clone()),
            activate_after_install: a.activate.as_ref().is_some_and(|x| x.after_install),
        })
        .collect()
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomStatus {
    id: String,
    installed: bool,
    version: Option<String>,
    available: Option<String>,
    activated: bool,
    stable_available: bool,
    ptb_available: bool,
    ptb_patched: bool,
}
pub async fn statuses(app: &AppHandle) -> Vec<CustomStatus> {
    // Registry and file checks run once for the whole catalog, off the async workers: reading every Uninstall key again for each app added up.
    let mut local = tauri::async_runtime::spawn_blocking(|| {
        let registered = uninstall_entries();
        let local_app_data = expand_env("%LOCALAPPDATA%");
        CATALOG
            .iter()
            .map(|entry| {
                let (installed, version) = detect(entry, &registered);
                let stable = discord_channel_resources(&entry.id, &local_app_data, "Discord");
                let ptb = discord_channel_resources(&entry.id, &local_app_data, "DiscordPTB");
                let activated = is_activated(entry, installed, stable.as_deref());
                let ptb_patched = ptb
                    .as_deref()
                    .is_some_and(|resources| discord_mod_patched(&entry.id, resources));
                CustomStatus {
                    id: entry.id.clone(),
                    // A mod installed by hand may have a patch and no MYLE installer.
                    installed: installed || activated || ptb_patched,
                    version,
                    available: None,
                    activated,
                    stable_available: stable.is_some(),
                    ptb_available: ptb.is_some(),
                    ptb_patched,
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    // Only look for updates when we know what is installed. The lookups go out together rather than one after another.
    let lookups = CATALOG
        .iter()
        .zip(&local)
        .map(|(entry, status)| async move {
            match (status.version.as_deref(), status.installed) {
                (Some(current), true) if !entry.self_updating => {
                    resolver::resolve(app, &entry.id, &entry.resolver)
                        .await
                        .ok()
                        .and_then(|r| r.version)
                        .filter(|latest| is_newer(latest, current))
                }
                _ => None,
            }
        });
    let available = futures_util::future::join_all(lookups).await;
    for (status, available) in local.iter_mut().zip(available) {
        status.available = available;
    }
    local
}
fn detect(entry: &CustomApp, registered: &[Registered]) -> (bool, Option<String>) {
    let pattern = entry
        .detect
        .display_name
        .as_deref()
        .and_then(|p| Regex::new(p).ok());
    if let Some(found) = pattern.and_then(|p| registered.iter().find(|r| p.is_match(&r.name))) {
        return (true, found.version.clone());
    }
    if let Some(path) = &entry.detect.path {
        let path = PathBuf::from(expand_env(path));
        if path.exists() {
            let marker = path.parent().map(|d| d.join(VERSION_MARKER));
            let version = marker
                .and_then(|m| std::fs::read_to_string(m).ok())
                .map(|v| v.trim().to_string());
            return (true, version);
        }
        // Its installer is gone, but its own folder says it is in use here.
        if entry
            .detect
            .extra_paths
            .iter()
            .any(|extra| Path::new(&expand_env(extra)).exists())
        {
            return (true, None);
        }
    }
    (false, None)
}
fn activation_in_effect(entry: &CustomApp) -> bool {
    let Some(activate) = &entry.activate else {
        return false;
    };
    if activate.done.is_empty() {
        return false;
    }
    let mut resolved_paths = Vec::new();
    for p in &activate.done {
        if let Some(resolved) = resolve_path(p) {
            resolved_paths.push(resolved);
        } else {
            return false;
        }
    }
    resolved_paths.iter().all(|p| patch_is_current(p))
}

fn discord_channel_resources(id: &str, local_app_data: &str, channel: &str) -> Option<PathBuf> {
    match id {
        BETTERDISCORD_ID => {
            let shared = expand_env(r"%PROGRAMDATA%\%USERNAME%");
            betterdiscord_channel_resources([Path::new(local_app_data), Path::new(&shared)], channel)
        }
        "Custom.Vencord" => resolve_path(&format!(r"{local_app_data}\{channel}\app-*\resources"))
            .filter(|resources| {
                let archive = resources.join("app.asar");
                archive.is_file()
                    || archive.join("index.js").is_file()
                    || resources.join("app").is_dir()
            }),
        _ => None,
    }
}

fn betterdiscord_channel_resources<'a>(
    roots: impl IntoIterator<Item = &'a Path>,
    channel: &str,
) -> Option<PathBuf> {
    // Match the CLI's Windows search roots and prefer the newest build with a Discord archive.
    let mut newest: Option<(String, PathBuf)> = None;
    for root in roots.into_iter().filter(|root| root.is_absolute()) {
        let Ok(apps) = std::fs::read_dir(root.join(channel)) else {
            continue;
        };
        for app in apps.flatten() {
            let name = app.file_name();
            let Some(version) = name.to_str().and_then(|name| name.strip_prefix("app-")) else {
                continue;
            };
            if !version.split('.').all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
            }) || newest
                .as_ref()
                .is_some_and(|(best, _)| !is_newer(version, best))
            {
                continue;
            }
            let resources = app.path().join("resources");
            if resources.join("app.asar").is_file()
                || resources.join("betterdiscord.app.asar").is_file()
                || resources.join("_app.asar").is_file()
            {
                newest = Some((version.to_owned(), resources));
            }
        }
    }
    newest.map(|(_, resources)| resources)
}

fn betterdiscord_patch_present(resources: &Path) -> bool {
    // Discord loads a restored app.asar before the BetterDiscord loader.
    !resources.join("app.asar").exists()
        && resources.join("betterdiscord.app.asar").is_file()
        && resources.join("app").join("index.js").is_file()
}

fn discord_mod_patched(id: &str, resources: &Path) -> bool {
    match id {
        BETTERDISCORD_ID => betterdiscord_patch_present(resources),
        "Custom.Vencord" => vencord_patch_present(resources),
        _ => false,
    }
}

fn discord_mod_ptb_patched(id: &str, local_app_data: &str) -> bool {
    discord_channel_resources(id, local_app_data, "DiscordPTB")
        .is_some_and(|resources| discord_mod_patched(id, &resources))
}

fn vencord_patch_present(resources: &Path) -> bool {
    // The installer renames the original Discord archive, preserving its timestamp.
    if !resources.join("_app.asar").is_file() {
        return false;
    }
    let loader = resources.join("app.asar");
    let (path, packaged) = if loader.is_dir() {
        (loader.join("index.js"), false)
    } else {
        (loader, true)
    };
    let Some(patcher) = read_vencord_loader(&path, packaged) else {
        return false;
    };
    let patcher = Path::new(&patcher);
    // Only check a local file. The loader text is never executed.
    patcher.is_absolute()
        && matches!(patcher.components().next(), Some(Component::Prefix(p))
            if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && patcher.ends_with(r"dist\patcher.js")
        && patcher.is_file()
}

fn read_vencord_loader(path: &Path, packaged: bool) -> Option<String> {
    // The official bootstrap is small, even when stored as an ASAR archive.
    let mut data = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(16 * 1024)
        .read_to_end(&mut data)
        .ok()?;
    let script = if packaged {
        asar_index_script(&data)?
    } else {
        &data
    };
    let argument = std::str::from_utf8(script)
        .ok()?
        .trim()
        .trim_end_matches(';')
        .strip_prefix("require(")?
        .strip_suffix(')')?;
    serde_json::from_str(argument).ok()
}

fn asar_index_script(data: &[u8]) -> Option<&[u8]> {
    let read_size =
        |offset| Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize);
    if read_size(0)? != 4 {
        return None;
    }
    let data_start = 8usize.checked_add(read_size(4)?)?;
    let header_end = 16usize.checked_add(read_size(12)?)?;
    if header_end > data_start {
        return None;
    }
    let header: serde_json::Value = serde_json::from_slice(data.get(16..header_end)?).ok()?;
    let index = header.pointer("/files/index.js")?;
    let offset = index.get("offset")?.as_str()?.parse::<usize>().ok()?;
    let size = usize::try_from(index.get("size")?.as_u64()?).ok()?;
    data.get(data_start..)?.get(offset..offset.checked_add(size)?)
}

/// A patch file (e.g. Discord's app/index.js or _app.asar) is current only if
/// the target application hasn't updated its executables, updater database, or
/// modules after the patch was created.
fn modified_time(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

/// A patch file (e.g. Discord's app/index.js or _app.asar) is current only if
/// the target application hasn't updated its executables, updater database, or
/// modules after the patch was created.
fn patch_is_current(done_path: &Path) -> bool {
    let Ok(patch_meta) = std::fs::metadata(done_path) else {
        return false;
    };
    let Ok(patch_time) = patch_meta.modified() else {
        return false;
    };

    // If done_path is a packaged archive (e.g. betterdiscord.app.asar), its mtime
    // may be preserved from upstream. Freshness checks target injected entry scripts
    // (index.js or _app.asar).
    let file_name = done_path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if file_name.ends_with(".asar") && !file_name.starts_with('_') {
        return true;
    }

    for ancestor in done_path.ancestors() {
        let name = ancestor.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.eq_ignore_ascii_case("Discord")
            || name.eq_ignore_ascii_case("DiscordPTB")
            || name.eq_ignore_ascii_case("DiscordCanary")
            || name.eq_ignore_ascii_case("DiscordDevelopment")
        {
            // packages/RELEASES is updated when full version packages download/install
            let releases = ancestor.join("packages").join("RELEASES");
            if modified_time(&releases).is_some_and(|t| t > patch_time) {
                return false;
            }

            // The app-* directory holds the Discord binary and resources
            for app_ancestor in done_path.ancestors() {
                let app_name = app_ancestor.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if app_name.starts_with("app-") {
                    for exe in ["Discord.exe", "DiscordPTB.exe", "DiscordCanary.exe", "DiscordDevelopment.exe"] {
                        if modified_time(&app_ancestor.join(exe)).is_some_and(|t| t > patch_time) {
                            return false;
                        }
                    }
                    let build_info = app_ancestor.join("resources").join("build_info.json");
                    if modified_time(&build_info).is_some_and(|t| t > patch_time) {
                        return false;
                    }
                    break;
                }
            }
            break;
        }
    }
    true
}
/// Expands `%VAR%`s and resolves `*` segments to their newest existing match
/// ("app-1.0.9259" beats "app-1.0.9258"). None if the path does not exist.
fn resolve_path(pattern: &str) -> Option<PathBuf> {
    let expanded = expand_env(pattern);
    let mut current = PathBuf::new();
    for (i, segment) in expanded.split(['\\', '/']).enumerate() {
        if i == 0 {
            current.push(format!("{segment}\\"));
            continue;
        }
        if segment.contains('*') {
            let (prefix, suffix) = segment.split_once('*').unwrap_or((segment, ""));
            let newest = std::fs::read_dir(&current)
                .ok()?
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    n.len() >= prefix.len() + suffix.len()
                        && n.starts_with(prefix)
                        && n.ends_with(suffix)
                })
                .reduce(|best, n| if is_newer(&n, &best) { n } else { best })?;
            current.push(newest);
        } else if !segment.is_empty() {
            current.push(segment);
        }
    }
    current.exists().then_some(current)
}
/// An installed program as the Uninstall keys list it.
struct Registered {
    name: String,
    version: Option<String>,
}
/// Every DisplayName (and DisplayVersion) under the Uninstall keys: machine
/// 64-bit, machine 32-bit, then the user, which is the order matches win in.
fn uninstall_entries() -> Vec<Registered> {
    use winreg::RegKey;
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let views = [
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, KEY_READ),
    ];
    let mut out = Vec::new();
    for (hive, flags) in views {
        let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(UNINSTALL, flags) else {
            continue;
        };
        for name in crate::registry_read::readable_keys(&root) {
            let Ok(key) = root.open_subkey_with_flags(&name, flags) else {
                continue;
            };
            let Ok(display_name) = key.get_value::<String, _>("DisplayName") else {
                continue;
            };
            out.push(Registered {
                name: display_name,
                version: key.get_value::<String, _>("DisplayVersion").ok(),
            });
        }
    }
    out
}
fn is_activated(entry: &CustomApp, installed: bool, stable_resources: Option<&Path>) -> bool {
    match entry.activate.as_ref().map(|a| &a.action) {
        Some(ActivateAction::Shortcut) => installed && shortcut_path(entry).exists(),
        Some(ActivateAction::Run { .. }) if matches!(entry.id.as_str(), BETTERDISCORD_ID | "Custom.Vencord") => {
            stable_resources.is_some_and(|resources| discord_mod_patched(&entry.id, resources))
        }
        Some(ActivateAction::Run { .. }) => activation_in_effect(entry),
        None => false,
    }
}
/// Dotted numeric comparison ("11.0.10" > "11.0.9"); non-numeric parts count as 0.
fn is_newer(latest: &str, current: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.split(['.', '-', '+'])
            .map(|p| {
                p.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let (a, b) = (parts(latest), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (
            a.get(i).copied().unwrap_or(0),
            b.get(i).copied().unwrap_or(0),
        );
        if x != y {
            return x > y;
        }
    }
    false
}
// --------------------------------------------------------------------------- Installing
#[tauri::command]
pub async fn apps_install_custom(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    on_event: Channel<JobEvent>,
) -> Result<JobOutcome, String> {
    let entry = find(&id)?;
    let job = jobs.start(&id)?;
    match install(&app, &job, entry, &on_event).await {
        Err(e) if e == CANCELLED || job.is_cancelled() => Ok(JobOutcome::Cancelled),
        other => other,
    }
}
async fn install(
    app: &AppHandle,
    job: &JobHandle,
    entry: &CustomApp,
    on_event: &Channel<JobEvent>,
) -> Result<JobOutcome, String> {
    let note = install_package(app, job, entry, on_event).await?;
    if job.is_cancelled() {
        return Ok(JobOutcome::Cancelled);
    }
    if let Some(activate) = entry.activate.as_ref().filter(|a| a.after_install) {
        if entry.id == BETTERDISCORD_ID && BetterDiscordChannel::Stable.resources().is_none() {
            return Ok(JobOutcome::Done {
                note: Some("BetterDiscord CLI is ready. Choose an available Discord channel on the card to apply the patch.".into()),
            });
        }
        let _ = on_event.send(JobEvent::Note {
            text: format!("{}…", activate.label),
        });
        run_activation(entry, activate)
            .await
            .map_err(|e| format!("Downloaded, but \"{}\" failed: {e}", activate.label))?;
    }
    Ok(JobOutcome::Done { note })
}

async fn install_package(
    app: &AppHandle,
    job: &JobHandle,
    entry: &CustomApp,
    on_event: &Channel<JobEvent>,
) -> Result<Option<String>, String> {
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Resolving,
    });
    let resolved = resolver::resolve(app, &entry.id, &entry.resolver).await?;
    let integrity = integrity_requirement(entry, &resolved)?;
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Downloading,
    });
    let file = std::env::temp_dir()
        .join("MakeYourLifeEasier")
        .join("apps")
        .join(&resolved.file_name);
    let mut last = -1.0f64;
    let downloaded_hash = download::download_to(
        &download::http_client(USER_AGENT)?,
        &resolved.url,
        &file,
        resolved.size,
        |done, total| {
            if let Some(total) = total.filter(|t| *t > 0) {
                let fraction = done as f64 / total as f64;
                if fraction - last >= 0.01 || fraction >= 1.0 {
                    last = fraction;
                    let _ = on_event.send(JobEvent::Progress {
                        fraction,
                        downloaded: Some(done),
                        total: Some(total),
                    });
                }
            }
        },
        || job.is_cancelled(),
    )
    .await?;
    // Pin every directory in the temporary namespace plus the executable itself until the installer exits. Neither the checked file nor a parent can be renamed and replaced between verification and CreateProcess.
    let installer_guard = if matches!(&entry.install, InstallKind::Installer { .. }) {
        Some(lock_installer(&file)?)
    } else {
        None
    };
    if !matches!(integrity, IntegrityRequirement::None) {
        let _ = on_event.send(JobEvent::Stage {
            stage: Stage::Verifying,
        });
        let verification = match &integrity {
            IntegrityRequirement::Sha256(expected) => {
                let actual = match installer_guard.as_ref() {
                    Some(guard) => hash_open_file(&guard.file).await?,
                    None => downloaded_hash.clone(),
                };
                if &actual == expected {
                    Ok(())
                } else {
                    Err("The download failed its SHA-256 check.".into())
                }
            }
            IntegrityRequirement::Authenticode(publisher) => {
                verify_authenticode(&file, publisher).await
            }
            IntegrityRequirement::Sha256AndAuthenticode(expected, publisher) => {
                let guard = installer_guard
                    .as_ref()
                    .ok_or_else(|| "The installer namespace was not locked.".to_string())?;
                let actual = hash_open_file(&guard.file).await?;
                if &actual != expected {
                    Err("The download failed its SHA-256 check.".into())
                } else {
                    verify_authenticode(&file, publisher).await
                }
            }
            IntegrityRequirement::None => Ok(()),
        };
        if let Err(error) = verification {
            drop(installer_guard);
            let _ = tokio::fs::remove_file(&file).await;
            return Err(error);
        }
    }
    let _ = on_event.send(JobEvent::Stage {
        stage: Stage::Installing,
    });
    let installed: Result<Option<String>, String> = async {
        Ok(match &entry.install {
            InstallKind::Installer { args, .. } => run_installer(job, &file, args).await?,
            InstallKind::Portable { dir, exe } => {
                let target = programs_dir(dir);
                tokio::fs::create_dir_all(&target).await.map_err(err)?;
                tokio::fs::copy(&file, target.join(exe))
                    .await
                    .map_err(err)?;
                write_version_marker(&target, resolved.version.as_deref());
                None
            }
            InstallKind::Zip { dir, run } => {
                let target = programs_dir(dir);
                let _ = on_event.send(JobEvent::Stage {
                    stage: Stage::Extracting,
                });
                let (zip, dest) = (file.clone(), target.clone());
                let (progress, cancelled) = (unpack_progress(on_event.clone()), job.cancel_switch());
                tauri::async_runtime::spawn_blocking(move || {
                    // Beside the installed one first: an update that is stopped, or whose package is damaged, leaves that as it was.
                    let mut fresh = dest.clone().into_os_string();
                    fresh.push(".myle-new");
                    let fresh = PathBuf::from(fresh);
                    let _ = std::fs::remove_dir_all(&fresh);
                    let done = extract_zip(&zip, &fresh, None, progress, cancelled).and_then(|()| move_over(&fresh, &dest));
                    let _ = std::fs::remove_dir_all(&fresh);
                    done
                })
                .await
                .map_err(err)??;
                write_version_marker(&target, resolved.version.as_deref());
                if let Some(exe) = run {
                    run_installer(job, &target.join(exe), &[]).await?
                } else {
                    None
                }
            }
        })
    }
    .await;
    drop(installer_guard);
    // The download is only needed until it has been installed, whether that worked or not; a failed install used to leave it in %TEMP%.
    let _ = tokio::fs::remove_file(&file).await;
    installed
}
#[derive(Debug, Clone, PartialEq, Eq)]
enum IntegrityRequirement {
    Sha256(String),
    Authenticode(String),
    Sha256AndAuthenticode(String, String),
    None,
}
/// Selects a fail-closed authenticity check before any downloaded installer
/// can run. Portable/zip tools retain their existing optional SHA-256 policy.
fn integrity_requirement(
    entry: &CustomApp,
    resolved: &Resolved,
) -> Result<IntegrityRequirement, String> {
    let digest = resolved
        .digest
        .as_deref()
        .map(|digest| {
            parse_sha256_digest(digest)
                .ok_or_else(|| "The download source supplied an invalid SHA-256 digest.".to_string())
        })
        .transpose()?;
    let publisher = match &entry.install {
        InstallKind::Installer {
            publisher: Some(publisher),
            ..
        } if !publisher.trim().is_empty() => Some(publisher.trim().to_string()),
        _ => None,
    };
    match (&entry.install, digest, publisher) {
        (InstallKind::Installer { .. }, Some(digest), Some(publisher)) => Ok(
            IntegrityRequirement::Sha256AndAuthenticode(digest, publisher),
        ),
        (InstallKind::Installer { .. }, None, Some(publisher)) => {
            Ok(IntegrityRequirement::Authenticode(publisher))
        }
        (InstallKind::Installer { .. }, Some(digest), None) => {
            Ok(IntegrityRequirement::Sha256(digest))
        }
        (InstallKind::Installer { .. }, None, None) => Err(format!(
            "{} has neither SHA-256 nor a trusted Authenticode publisher; installation was blocked.",
            entry.name
        )),
        (_, Some(digest), _) => Ok(IntegrityRequirement::Sha256(digest)),
        _ => Ok(IntegrityRequirement::None),
    }
}
pub(crate) struct InstallerGuard {
    file: std::fs::File,
    _directories: Vec<std::fs::File>,
}
/// Opens the temporary root and every descendant directory without delete
/// sharing, then opens the installer without write/delete sharing. Holding
/// only the leaf is insufficient: an attacker could rename a parent and put a
/// different file at the same pathname before CreateProcess resolves it.
fn lock_installer(path: &Path) -> Result<InstallerGuard, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let temp = std::env::temp_dir();
    let parent = path
        .parent()
        .ok_or_else(|| "The downloaded installer has no parent folder.".to_string())?;
    let relative = parent
        .strip_prefix(&temp)
        .map_err(|_| "The downloaded installer is outside the temporary folder.".to_string())?;
    let mut directories = vec![lock_directory(&temp)?];
    let mut current = temp;
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err("The downloaded installer path is not safe.".into());
        }
        current.push(component);
        directories.push(lock_directory(&current)?);
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|error| format!("The downloaded installer could not be locked: {error}"))?;
    Ok(InstallerGuard {
        file,
        _directories: directories,
    })
}
/// Opens a folder itself (never through a link) to list it, sharing all but
/// deletion: while the handle is open nobody can rename, delete or replace the
/// folder, and what is inside can still be created, renamed and removed.
/// Listing access is what makes it hold: Windows leaves a handle that may only
/// read attributes out of its sharing checks, so such a handle pins nothing.
pub(crate) fn lock_directory(path: &Path) -> Result<std::fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
    };
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| {
            format!(
                "The installer folder {} could not be locked: {error}",
                path.display()
            )
        })?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open for this call; `info` receives the answer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
            != FILE_ATTRIBUTE_DIRECTORY
    {
        return Err(format!(
            "The installer folder {} is not a normal directory.",
            path.display()
        ));
    }
    Ok(file)
}
/// `lock_installer` for a program whose SHA-256 is fixed in MYLE: it is checked
/// through the locked handle, so what was checked is what runs.
pub(crate) async fn lock_checked(path: &Path, sha256: &str) -> Result<InstallerGuard, String> {
    let guard = lock_installer(path)?;
    if hash_open_file(&guard.file).await? != sha256 {
        return Err("The download failed its SHA-256 check.".into());
    }
    Ok(guard)
}
async fn hash_open_file(file: &std::fs::File) -> Result<String, String> {
    use std::io::{Read, Seek};
    let mut file = file.try_clone().map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        file.rewind().map_err(err)?;
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 128 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(err)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        Ok(download::to_hex(&hasher.finalize()))
    })
    .await
    .map_err(err)?
}
/// Uses Windows' Authenticode trust evaluation and pins the leaf certificate's
/// simple name. `Valid` includes chain and revocation-policy evaluation by the
/// local Windows trust provider.
async fn verify_authenticode(path: &Path, publisher: &str) -> Result<(), String> {
    let quote = |value: &str| super::process::ps_quote(value);
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $signature = Get-AuthenticodeSignature -LiteralPath {}\n\
         if ($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate) {{ exit 11 }}\n\
         $name = $signature.SignerCertificate.GetNameInfo([Security.Cryptography.X509Certificates.X509NameType]::SimpleName, $false)\n\
         if ($name -ine {}) {{ exit 12 }}\n\
         exit 0\n",
        quote(&path.to_string_lossy()),
        quote(publisher),
    );
    let output = hidden(super::process::powershell())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-EncodedCommand",
        ])
        .arg(encode_command(&script))
        .output()
        .await
        .map_err(err)?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(12) => Err(format!(
            "The installer is signed by an unexpected publisher; expected {publisher}."
        )),
        _ => Err(format!(
            "Windows could not validate the installer signature from {publisher}."
        )),
    }
}
/// Runs an installer and waits. Falls back to a UAC prompt when the installer
/// demands elevation. Exit codes 3010/1641 mean "done, restart needed".
pub(super) async fn run_installer(
    job: &JobHandle,
    file: &Path,
    args: &[String],
) -> Result<Option<String>, String> {
    run_installer_then::<Option<String>>(job, file, args, |setup| async move { setup }).await
}

/// As `run_installer`, but the setup's own result is handed to `then` instead
/// of ending the job: a package's steps after the setup do not depend on it
/// (an app that is already installed), so they run whatever it answered.
pub(super) async fn run_installer_then<T>(
    job: &JobHandle,
    file: &Path,
    args: &[String],
    then: impl AsyncFnOnce(Result<Option<String>, String>) -> Result<T, String>,
) -> Result<T, String> {
    let setup = installer_exit(job, file, args).await;
    then(setup).await
}

async fn installer_exit(job: &JobHandle, file: &Path, args: &[String]) -> Result<Option<String>, String> {
    let is_msi = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("msi"));
    let (program, args): (String, Vec<String>) = if is_msi {
        let mut all = vec![
            "/i".to_string(),
            file.display().to_string(),
            "/qn".into(),
            "/norestart".into(),
        ];
        all.extend(args.iter().cloned());
        (super::process::system32_str("msiexec.exe"), all)
    } else {
        (file.display().to_string(), args.to_vec())
    };
    let code = match hidden(&program).args(&args).stdin(Stdio::null()).spawn() {
        Ok(mut child) => {
            job.set_pid(child.id());
            let status = child.wait().await.map_err(err)?;
            job.set_pid(None);
            status.code().unwrap_or(-1)
        }
        Err(e) if e.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED) => {
            let code = run_elevated(&program, &args, false).await?;
            if code == ERROR_CANCELLED {
                return Err("Administrator approval was declined.".into());
            }
            code
        }
        Err(e) => return Err(e.to_string()),
    };
    // A requireAdministrator program started successfully here hands over to an
    // elevated copy and ends with 740 itself — a setup such as Image-Line's
    // flashing its prompt and closing does the same. Run it again through the
    // UAC prompt instead of calling this a failure.
    if code == ERROR_ELEVATION_REQUIRED {
        let elevated = run_elevated(&program, &args, false).await?;
        if elevated == ERROR_CANCELLED {
            return Err("Administrator approval was declined.".into());
        }
        if job.is_cancelled() {
            return Err(CANCELLED.into());
        }
        return installer_result(elevated);
    }
    if job.is_cancelled() {
        return Err(CANCELLED.into());
    }
    installer_result(code)
}

/// What an installer's exit code says: done, done but a restart is needed, or
/// the words for it.
fn installer_result(code: i32) -> Result<Option<String>, String> {
    match code {
        0 => Ok(None),
        3010 | 1641 => Ok(Some("Restart your PC to finish.".into())),
        // A prompt the user turned down, or a setup that gave up on one.
        ERROR_CANCELLED => Err("The setup's administrator prompt was closed, so the setup did not run.".into()),
        other => Err(format!("The installer exited with code {other}.")),
    }
}
fn programs_dir(dir: &str) -> PathBuf {
    PathBuf::from(expand_env("%LOCALAPPDATA%\\Programs")).join(dir)
}
fn write_version_marker(dir: &Path, version: Option<&str>) {
    if let Some(version) = version {
        let _ = std::fs::write(dir.join(VERSION_MARKER), version);
    }
}
/// Extracts a single entry by its path inside the archive, and returns where it
/// landed. Much faster than unpacking a big archive for one installer.
/// `on_progress(done, total)` is called while the file is copied.
pub(super) fn extract_zip_entry(
    zip_path: &Path,
    entry_name: &str,
    dest: &Path,
    password: Option<&str>,
    mut on_progress: impl FnMut(u64, u64),
    cancelled: impl Fn() -> bool,
) -> Result<PathBuf, String> {
    let file = std::fs::File::open(zip_path).map_err(err)?;
    let mut archive = zip::ZipArchive::new(file).map_err(err)?;
    let wanted = entry_name.replace('\\', "/");
    let index = (0..archive.len())
        .find(|i| {
            archive
                .name_for_index(*i)
                // A name that cannot be read is not the one wanted.
                .is_some_and(|n| n.is_ok_and(|n| n.replace('\\', "/").eq_ignore_ascii_case(&wanted)))
        })
        .ok_or_else(|| not_in_package(&mut archive, entry_name))?;
    let mut entry = match password {
        Some(pw) => archive
            .by_index_decrypt(index, pw.as_bytes())
            .map_err(err)?,
        None => archive.by_index(index).map_err(err)?,
    };
    let total = entry.size();
    let relative = entry
        .enclosed_name()
        .ok_or("the package contains an unsafe path")?;
    let out = dest.join(relative);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(err)?;
    }
    let mut target = std::fs::File::create(&out).map_err(err)?;
    copy_with_progress(&mut entry, &mut target, total, &mut on_progress, &cancelled)?;
    Ok(out)
}
/// A "no such file" message that also shows what the package does contain, so a
/// typo in the configured name is easy to spot.
fn not_in_package<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    wanted: &str,
) -> String {
    let mut runnable: Vec<String> = (0..archive.len())
        .filter_map(|i| archive.name_for_index(i).and_then(Result::ok).map(|name| name.into_owned()))
        .filter(|n| {
            n.to_ascii_lowercase().ends_with(".exe") || n.to_ascii_lowercase().ends_with(".msi")
        })
        .collect();
    runnable.sort_by_key(|n| n.matches('/').count());
    if runnable.is_empty() {
        return format!(
            "\"{wanted}\" is not in the package, and the package has no .exe or .msi at all."
        );
    }
    let shown: Vec<String> = runnable.iter().take(8).cloned().collect();
    let more = runnable.len().saturating_sub(shown.len());
    let tail = if more > 0 {
        format!(" (and {more} more)")
    } else {
        String::new()
    };
    format!(
        "\"{wanted}\" is not in the package. It contains: {}{tail}",
        shown.join(", ")
    )
}
fn copy_with_progress(
    reader: &mut impl std::io::Read,
    writer: &mut impl std::io::Write,
    total: u64,
    on_progress: &mut impl FnMut(u64, u64),
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let mut buffer = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        if cancelled() {
            return Err(CANCELLED.into());
        }
        let read = reader.read(&mut buffer).map_err(err)?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read]).map_err(err)?;
        done += read as u64;
        on_progress(done, total.max(done));
    }
    Ok(())
}
/// Extracts every entry, refusing paths that would escape `dest` (zip-slip).
/// `password` is needed for encrypted archives, and `on_progress(done, total)`
/// counts uncompressed bytes.
pub(super) fn extract_zip(
    zip_path: &Path,
    dest: &Path,
    password: Option<&str>,
    mut on_progress: impl FnMut(u64, u64),
    cancelled: impl Fn() -> bool,
) -> Result<(), String> {
    let file = std::fs::File::open(zip_path).map_err(err)?;
    let mut archive = zip::ZipArchive::new(file).map_err(err)?;
    let total: u64 = (0..archive.len())
        .filter_map(|i| archive.by_index_raw(i).ok().map(|e| e.size()))
        .sum();
    let mut done = 0u64;
    for i in 0..archive.len() {
        let mut entry = match password {
            Some(pw) => archive.by_index_decrypt(i, pw.as_bytes()).map_err(err)?,
            None => archive.by_index(i).map_err(err)?,
        };
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(err)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(err)?;
        }
        let mut target = std::fs::File::create(&out).map_err(err)?;
        let (before, size) = (done, entry.size());
        copy_with_progress(&mut entry, &mut target, size, &mut |written, _| {
            done = before + written;
            on_progress(done, total.max(done));
        }, &cancelled)?;
    }
    Ok(())
}
/// Reports unpack progress, at most once per percent.
pub(super) fn unpack_progress(events: Channel<JobEvent>) -> impl FnMut(u64, u64) {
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
/// Moves every file under `from` to the same place under `to`, over the ones
/// there; what `to` has besides (an app's own settings) stays. Nothing moves
/// while a program of `to` is running.
fn move_over(from: &Path, to: &Path) -> Result<(), String> {
    fn files(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() { files(&entry.path(), found)? } else { found.push(entry.path()) }
        }
        Ok(())
    }
    let mut found = Vec::new();
    files(from, &mut found).map_err(err)?;
    let places: Vec<(PathBuf, PathBuf)> =
        found.into_iter().filter_map(|file| Some((to.join(file.strip_prefix(from).ok()?), file))).collect();
    for (place, _) in &places {
        let running = std::fs::File::options().write(true).open(place).err().filter(|error| error.kind() != std::io::ErrorKind::NotFound);
        if running.is_some() {
            return Err(format!("{} is in use. Close the app and try again.", place.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    for (place, file) in places {
        if let Some(folder) = place.parent() {
            std::fs::create_dir_all(folder).map_err(err)?;
        }
        std::fs::rename(&file, &place).map_err(err)?;
    }
    Ok(())
}
// --------------------------------------------------------------------------- Activate
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BetterDiscordChannel {
    Stable,
    Ptb,
}
impl BetterDiscordChannel {
    fn label(self) -> &'static str {
        match self {
            Self::Stable => "Discord Stable",
            Self::Ptb => "Discord PTB",
        }
    }

    fn resources(self) -> Option<PathBuf> {
        let folder = match self {
            Self::Stable => "Discord",
            Self::Ptb => "DiscordPTB",
        };
        discord_channel_resources(BETTERDISCORD_ID, &expand_env("%LOCALAPPDATA%"), folder)
    }

    fn target(self) -> Result<PathBuf, String> {
        let resources = self.resources()
            .ok_or_else(|| format!("A classic {} installation could not be found.", self.label()))?;
        if resources.join("_app.asar").is_file() {
            return Err(format!("{} has another client mod. Remove its patch before applying BetterDiscord.", self.label()));
        }
        Ok(resources)
    }
}

#[tauri::command]
pub(crate) async fn apps_patch_betterdiscord(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    channel: BetterDiscordChannel,
    on_event: Channel<JobEvent>,
) -> Result<(), String> {
    let entry = find(BETTERDISCORD_ID)?;
    let job = jobs.start_exclusive(BETTERDISCORD_ID)?;
    channel.target()?;
    if installed_exe(entry).is_none() {
        install_package(&app, &job, entry, &on_event).await?;
    }
    if job.is_cancelled() {
        return Err(CANCELLED.into());
    }
    let _ = on_event.send(JobEvent::Stage { stage: Stage::Installing });
    let _ = on_event.send(JobEvent::Note { text: format!("Patching {}…", channel.label()) });
    patch_betterdiscord(entry, channel).await
}

async fn patch_betterdiscord(entry: &CustomApp, channel: BetterDiscordChannel) -> Result<(), String> {
    let resources = channel.target()?;
    let cli = installed_exe(entry).ok_or("The BetterDiscord CLI is missing. Install BetterDiscord and try again.")?;
    run_activation_tool(&cli, &betterdiscord_patch_args(&resources))
        .await
        .map_err(|error| format!("{}: {error}", channel.label()))?;
    verify_betterdiscord_patch(channel, &resources, channel.resources().as_deref())
}

fn betterdiscord_patch_args(resources: &Path) -> [&OsStr; 3] {
    [OsStr::new("install"), OsStr::new("--path"), resources.as_os_str()]
}

fn verify_betterdiscord_patch(
    channel: BetterDiscordChannel,
    patched: &Path,
    current: Option<&Path>,
) -> Result<(), String> {
    let label = channel.label();
    if current != Some(patched) {
        return Err(format!("The {label} installation changed during the patch. Refresh the card and try again."));
    }
    if !betterdiscord_patch_present(patched) {
        return Err(format!("The BetterDiscord CLI finished, but the patch could not be verified in {label}."));
    }
    Ok(())
}

#[tauri::command]
pub async fn apps_activate(id: String, jobs: State<'_, Jobs>) -> Result<(), String> {
    let entry = find(&id)?;
    let activate = entry
        .activate
        .as_ref()
        .ok_or("this app has no activation step")?;
    let _job = matches!(id.as_str(), BETTERDISCORD_ID | "Custom.Vencord")
        .then(|| jobs.start_exclusive(&id))
        .transpose()?;
    run_activation(entry, activate).await
}

#[tauri::command]
pub async fn apps_patch_discord_ptb(id: String, jobs: State<'_, Jobs>) -> Result<(), String> {
    let entry = find(&id)?;
    let _job = jobs.start_exclusive(&id)?;
    if id == BETTERDISCORD_ID {
        if BetterDiscordChannel::Ptb.resources().as_deref().is_some_and(betterdiscord_patch_present) {
            return Ok(());
        }
        return patch_betterdiscord(entry, BetterDiscordChannel::Ptb).await;
    }
    let args = discord_ptb_patch_args(&id)?;
    let local_app_data = expand_env("%LOCALAPPDATA%");
    let resources = discord_channel_resources(&id, &local_app_data, "DiscordPTB")
        .ok_or("Discord PTB is not installed.")?;
    if discord_mod_patched(&id, &resources) {
        return Ok(());
    }
    let cli = installed_exe(entry).ok_or_else(|| {
        format!(
            "{}'s installer is not in the MYLE install location any more — press Install once to fetch it again, then patch.",
            entry.name
        )
    })?;
    run_activation_tool(&cli, args).await?;
    if !discord_mod_ptb_patched(&id, &local_app_data) {
        return Err(format!("{} did not patch Discord PTB.", entry.name));
    }
    Ok(())
}

fn discord_ptb_patch_args(id: &str) -> Result<&'static [&'static str], String> {
    match id {
        "Custom.Vencord" => Ok(&["-install", "-branch", "ptb"]),
        _ => Err(format!("{id} does not support Discord PTB patching.")),
    }
}

async fn run_activation(entry: &CustomApp, activate: &Activate) -> Result<(), String> {
    match &activate.action {
        ActivateAction::Shortcut => {
            let target = installed_exe(entry).ok_or("the app is not installed")?;
            let link = shortcut_path(entry);
            if let Some(dir) = link.parent() {
                std::fs::create_dir_all(dir).map_err(err)?;
            }
            mslnk::ShellLink::new(&target)
                .map_err(err)?
                .create_lnk(&link)
                .map_err(err)
        }
        ActivateAction::Run { .. } if entry.id == BETTERDISCORD_ID => {
            patch_betterdiscord(entry, BetterDiscordChannel::Stable).await
        }
        ActivateAction::Run { exe, args } => {
            run_activation_tool(Path::new(&expand_env(exe)), args).await
        }
    }
}

async fn run_activation_tool(exe: &Path, args: &[impl AsRef<std::ffi::OsStr>]) -> Result<(), String> {
    let mut command = hidden(exe);
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    // A tool waiting on something that never comes must not hold the card.
    let output = tokio::time::timeout(std::time::Duration::from_secs(300), command.output())
        .await
        .map_err(|_| format!("{} did not finish in 5 minutes and was stopped.", exe.display()))?
        .map_err(err)?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    let last = text.lines().map(str::trim).rfind(|line| !line.is_empty());
    Err(last
        .map(String::from)
        .unwrap_or_else(|| format!("exited with code {:?}", output.status.code())))
}
fn installed_exe(entry: &CustomApp) -> Option<PathBuf> {
    let path = match &entry.install {
        InstallKind::Portable { dir, exe } => programs_dir(dir).join(exe),
        InstallKind::Zip {
            dir,
            run: Some(exe),
        } => programs_dir(dir).join(exe),
        _ => PathBuf::from(expand_env(entry.detect.path.as_deref()?)),
    };
    path.is_file().then_some(path)
}
fn shortcut_path(entry: &CustomApp) -> PathBuf {
    PathBuf::from(expand_env(
        "%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs",
    ))
    .join(format!(
        "{}.lnk",
        download::file_name_from(&entry.name, "App")
    ))
}
/// Expands `%VAR%` references using the current environment.
pub(crate) fn expand_env(input: &str) -> String {
    static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"%([A-Za-z0-9_]+)%").unwrap());
    VAR.replace_all(input, |c: &regex_lite::Captures| {
        std::env::var(&c[1]).unwrap_or_else(|_| c[0].to_string())
    })
    .into_owned()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn betterdiscord_detects_stable_in_program_data_and_keeps_ptb_separate() {
        let root = crate::test_dirs::temp_dir("discord-channels");
        let local = root.join("LocalAppData");
        let shared = root.join(r"ProgramData\User");
        let stable = shared.join(r"Discord\app-1.0.10\resources");
        let older = local.join(r"Discord\app-1.0.9\resources");
        let incomplete = local.join(r"Discord\app-1.0.11\resources");
        let ptb = local.join(r"DiscordPTB\app-1.0.20\resources");
        std::fs::create_dir_all(stable.join("app")).unwrap();
        for resources in [&older, &incomplete, &ptb] {
            std::fs::create_dir_all(resources).unwrap();
        }
        std::fs::write(ptb.join("app.asar"), "discord archive").unwrap();

        let roots = [local.as_path(), shared.as_path()];
        assert_eq!(betterdiscord_channel_resources(roots, "DiscordPTB"), Some(ptb));
        assert_eq!(betterdiscord_channel_resources(roots, "Discord"), None);

        std::fs::write(older.join("app.asar"), "older discord archive").unwrap();
        std::fs::write(stable.join("betterdiscord.app.asar"), "preserved archive").unwrap();
        std::fs::write(stable.join(r"app\index.js"), "loader").unwrap();
        assert_eq!(betterdiscord_channel_resources(roots, "Discord"), Some(stable.clone()));
        let entry = find("Custom.BetterDiscord").unwrap();
        assert!(is_activated(entry, false, Some(&stable)));
    }

    #[test]
    fn betterdiscord_ptb_patch_requires_both_markers_in_the_latest_ptb_build() {
        let local = crate::test_dirs::temp_dir("betterdiscord-ptb");
        let stable = local.join(r"Discord\app-1.0.9268\resources");
        let old = local.join(r"DiscordPTB\app-1.0.9\resources");
        let latest = local.join(r"DiscordPTB\app-1.0.10\resources");
        for resources in [&stable, &old, &latest] {
            std::fs::create_dir_all(resources.join("app")).unwrap();
            std::fs::write(resources.join(r"app\index.js"), "loader").unwrap();
        }
        for resources in [&stable, &old] {
            std::fs::write(resources.join("betterdiscord.app.asar"), "archive").unwrap();
        }
        let patched = || {
            betterdiscord_channel_resources([local.as_path()], "DiscordPTB")
                .is_some_and(|resources| discord_mod_patched("Custom.BetterDiscord", &resources))
        };
        std::fs::write(latest.join("app.asar"), "discord archive").unwrap();
        assert!(!patched());
        std::fs::write(latest.join("betterdiscord.app.asar"), "archive").unwrap();
        assert!(!patched(), "a restored app.asar takes precedence over the loader");
        std::fs::remove_file(latest.join("app.asar")).unwrap();
        assert!(patched());
        std::fs::remove_file(latest.join(r"app\index.js")).unwrap();
        assert!(!patched());
    }

    #[test]
    fn betterdiscord_targets_and_verifies_the_same_build() {
        let local = crate::test_dirs::temp_dir("betterdiscord-target");
        let target = local.join(r"Local AppData\DiscordPTB\app-1.0.10\resources");
        let updated = local.join(r"Local AppData\DiscordPTB\app-1.0.11\resources");
        assert_eq!(betterdiscord_patch_args(&target), [OsStr::new("install"), OsStr::new("--path"), target.as_os_str()]);

        let channel = BetterDiscordChannel::Ptb;
        std::fs::create_dir_all(target.join("app")).unwrap();
        std::fs::write(target.join("betterdiscord.app.asar"), "archive").unwrap();
        assert!(verify_betterdiscord_patch(channel, &target, Some(&target)).is_err());
        std::fs::write(target.join(r"app\index.js"), "loader").unwrap();
        assert!(verify_betterdiscord_patch(channel, &target, Some(&target)).is_ok());
        assert!(verify_betterdiscord_patch(channel, &target, Some(&updated)).is_err());
    }

    #[test]
    fn betterdiscord_detection_does_not_fall_back_behind_a_newer_modded_build() {
        let local = crate::test_dirs::temp_dir("betterdiscord-newer-mod");
        let old = local.join(r"Discord\app-1.0.9\resources");
        let latest = local.join(r"Discord\app-1.0.10\resources");
        for resources in [&old, &latest] {
            std::fs::create_dir_all(resources).unwrap();
        }
        std::fs::write(old.join("app.asar"), "archive").unwrap();
        std::fs::write(latest.join("_app.asar"), "archive").unwrap();
        assert_eq!(betterdiscord_channel_resources([local.as_path()], "Discord"), Some(latest));
    }

    #[test]
    fn vencord_ptb_patch_detects_the_latest_discord_build() {
        let local = crate::test_dirs::temp_dir("vencord-ptb");
        let old = local.join(r"DiscordPTB\app-1.0.9\resources");
        let latest = local.join(r"DiscordPTB\app-1.0.10\resources");
        let patcher = local.join(r"Vencord\dist\patcher.js");
        std::fs::create_dir_all(patcher.parent().unwrap()).unwrap();
        std::fs::write(&patcher, "").unwrap();
        for resources in [&old, &latest] {
            std::fs::create_dir_all(resources).unwrap();
            std::fs::write(resources.join("app.asar"), "discord archive").unwrap();
        }

        let root = local.to_str().unwrap();
        assert!(discord_channel_resources("Custom.Vencord", root, "DiscordPTB").is_some());
        assert!(!discord_mod_ptb_patched("Custom.Vencord", root));
        std::fs::write(old.join("_app.asar"), "old patch").unwrap();
        std::fs::write(old.join("app.asar"), vencord_archive(&patcher)).unwrap();
        assert!(!discord_mod_ptb_patched("Custom.Vencord", root));
        std::fs::write(latest.join("_app.asar"), "current patch").unwrap();
        assert!(!discord_mod_ptb_patched("Custom.Vencord", root));
        std::fs::write(latest.join("app.asar"), vencord_archive(&patcher)).unwrap();
        assert!(discord_mod_ptb_patched("Custom.Vencord", root));
        std::fs::remove_file(latest.join("_app.asar")).unwrap();
        assert!(!discord_mod_ptb_patched("Custom.Vencord", root));
    }

    #[test]
    fn vencord_recognises_the_legacy_loader_and_requires_its_runtime() {
        let local = crate::test_dirs::temp_dir("vencord-legacy");
        let resources = local.join(r"Discord\app-1.0.10\resources");
        let loader = resources.join("app.asar");
        let patcher = local.join(r"Custom Vencord build\dist\patcher.js");
        std::fs::create_dir_all(&loader).unwrap();
        std::fs::create_dir_all(patcher.parent().unwrap()).unwrap();
        std::fs::write(resources.join("_app.asar"), "original").unwrap();
        std::fs::write(loader.join("index.js"), vencord_loader(&patcher)).unwrap();
        assert!(!vencord_patch_present(&resources));
        std::fs::write(&patcher, "").unwrap();
        assert!(vencord_patch_present(&resources));
    }

    fn vencord_loader(patcher: &Path) -> String {
        format!(
            "require({})",
            serde_json::to_string(patcher.to_str().unwrap()).unwrap()
        )
    }

    fn vencord_archive(patcher: &Path) -> Vec<u8> {
        let script = vencord_loader(patcher);
        let header = serde_json::json!({
            "files": { "index.js": { "size": script.len(), "offset": "0" } }
        }).to_string();
        let len = header.len() as u32;
        let aligned = len.next_multiple_of(4);
        let mut archive = Vec::new();
        for field in [4, aligned + 8, aligned + 4, len] {
            archive.extend(field.to_le_bytes());
        }
        archive.extend(header.bytes());
        archive.resize(16 + aligned as usize, b'0');
        archive.extend(script.bytes());
        archive
    }

    #[test]
    fn vencord_ptb_patch_uses_its_known_installer() {
        assert_eq!(
            discord_ptb_patch_args("Custom.Vencord").unwrap(),
            &["-install", "-branch", "ptb"]
        );
        assert!(discord_ptb_patch_args("Unknown.App").is_err());
    }
    fn resolved_with_digest(digest: Option<&str>) -> Resolved {
        Resolved {
            url: "https://example.invalid/setup.exe".into(),
            file_name: "setup.exe".into(),
            version: None,
            digest: digest.map(str::to_string),
            size: None,
            fetched_at: 0,
        }
    }
    #[test]
    fn bundled_catalog_parses_and_patterns_compile() {
        assert!(!CATALOG.is_empty());
        for app in CATALOG.iter() {
            assert!(
                app.id.starts_with("Custom."),
                "{} must be namespaced",
                app.id
            );
            if let Some(p) = &app.detect.display_name {
                Regex::new(p).unwrap();
            }
            match &app.resolver {
                Resolver::Github { asset, .. } => drop(Regex::new(asset).unwrap()),
                Resolver::Page { pattern, .. } => drop(Regex::new(pattern).unwrap()),
                _ => {}
            }
            if let InstallKind::Installer { publisher, .. } = &app.install {
                assert!(
                    publisher.as_deref().is_some_and(|name| !name.trim().is_empty()),
                    "{} must pin an Authenticode publisher for digest-less downloads",
                    app.id
                );
            }
        }
    }
    #[test]
    fn nvidia_requires_its_pinned_authenticode_publisher_without_a_digest() {
        let nvidia = CATALOG
            .iter()
            .find(|app| app.id == "Custom.NvidiaApp")
            .expect("NVIDIA App must be in the bundled catalog");
        assert_eq!(
            integrity_requirement(nvidia, &resolved_with_digest(None)).unwrap(),
            IntegrityRequirement::Authenticode("NVIDIA Corporation".into())
        );
    }
    #[test]
    fn a_malformed_vendor_digest_blocks_the_install_instead_of_falling_back() {
        let nvidia = CATALOG
            .iter()
            .find(|app| app.id == "Custom.NvidiaApp")
            .unwrap();
        let error = integrity_requirement(nvidia, &resolved_with_digest(Some("sha256:nope")))
            .unwrap_err();
        assert!(error.contains("invalid SHA-256"), "{error}");
    }
    #[test]
    fn nvidia_keeps_its_publisher_pin_even_when_a_digest_exists() {
        let nvidia = CATALOG
            .iter()
            .find(|app| app.id == "Custom.NvidiaApp")
            .unwrap();
        let hash = "a".repeat(64);
        assert_eq!(
            integrity_requirement(
                nvidia,
                &resolved_with_digest(Some(&format!("sha256:{hash}")))
            )
            .unwrap(),
            IntegrityRequirement::Sha256AndAuthenticode(
                hash,
                "NVIDIA Corporation".into()
            )
        );
    }
    #[test]
    fn installer_guard_pins_the_file_and_its_namespace() {
        let root = std::env::temp_dir().join(format!(
            "myle-installer-guard-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let apps = root.join("apps");
        std::fs::create_dir_all(&apps).unwrap();
        let installer = apps.join("setup.exe");
        std::fs::write(&installer, b"signed bytes would be here").unwrap();
        let guard = lock_installer(&installer).unwrap();
        assert!(
            std::fs::rename(&root, root.with_extension("swapped")).is_err(),
            "a parent directory must not be replaceable while verification and execution run"
        );
        assert!(
            std::fs::write(&installer, b"replacement").is_err(),
            "the verified leaf must not be writable through another handle"
        );
        drop(guard);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn a_held_folder_cannot_be_renamed_until_the_hold_is_dropped() {
        // Nothing inside the folder is open: an open child alone makes Windows
        // refuse the rename, which would hide a hold that holds nothing.
        let root = crate::test_dirs::temp_dir("held-folder");
        let folder = root.join("held");
        let moved = root.join("moved");
        std::fs::create_dir(&folder).unwrap();
        let held = lock_directory(&folder).unwrap();
        let again = lock_directory(&folder).expect("a second hold on the same folder");
        assert!(
            std::fs::rename(&folder, &moved).is_err(),
            "a held folder must not be renamed out from under its path"
        );
        assert!(
            std::fs::remove_dir(&folder).is_err(),
            "a held folder must not be deleted"
        );
        // What the callers do inside a held folder still works.
        std::fs::write(folder.join("item"), b"x").unwrap();
        std::fs::rename(folder.join("item"), folder.join("renamed")).unwrap();
        std::fs::create_dir(folder.join("child")).unwrap();
        std::fs::rename(folder.join("child"), root.join("child")).unwrap();
        drop(held);
        assert!(
            std::fs::rename(&folder, &moved).is_err(),
            "every hold must be dropped before the folder can move"
        );
        drop(again);
        std::fs::rename(&folder, &moved).unwrap();
        assert!(moved.join("renamed").is_file());
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn a_link_is_never_held_as_a_folder() {
        let root = crate::test_dirs::temp_dir("held-link");
        let target = root.join("target");
        let link = root.join("link");
        std::fs::create_dir(&target).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success(), "a junction for the test");
        assert!(lock_directory(&link).is_err());
        assert!(lock_directory(&target).is_ok());
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn a_mod_is_recognised_by_its_own_data_folder_when_its_installer_is_gone() {
        let folder = crate::test_dirs::temp_dir("custom-extra-paths");
        let data = folder.join("VencordData");
        std::fs::create_dir_all(&data).unwrap();
        let entry: CustomApp = serde_json::from_value(serde_json::json!({
            "id": "Custom.Vencord",
            "name": "Vencord",
            "site": "vencord.dev",
            "category": "Communication",
            "resolver": { "type": "github", "repo": "Vencord/Installer", "asset": "x" },
            "install": { "type": "portable", "dir": "Vencord", "exe": "VencordInstallerCli.exe" },
            "detect": { "path": "C:\\definitely-not-here\\VencordInstallerCli.exe", "extraPaths": [] },
            "icon": "/icons/x.svg"
        }))
        .unwrap();
        // Only the installer path: not installed.
        let (installed, _) = detect(&entry, &[]);
        assert!(!installed);
        // With its data folder, it is here even without the installer.
        let mut entry = entry;
        entry.detect.extra_paths = vec![data.display().to_string()];
        let (installed, version) = detect(&entry, &[]);
        assert!(installed, "the data folder says the mod is in use");
        assert_eq!(version, None);
    }
    #[test]
    fn version_comparison() {
        assert!(is_newer("11.0.9.251", "11.0.8.299"));
        assert!(is_newer("11.0.10", "11.0.9"));
        assert!(!is_newer("16.7", "16.7"));
        assert!(!is_newer("16.6", "16.7"));
        assert!(is_newer("2.0", "1.9.9.9"));
        assert!(!is_newer("1.0", "1.0.0"));
    }
    #[test]
    fn wildcard_paths_resolve_to_the_newest_match() {
        let root = std::env::temp_dir().join(format!("myle-glob-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in ["app-1.0.9258", "app-1.0.9259", "app-1.0.10000-old"] {
            std::fs::create_dir_all(root.join(dir).join("resources")).unwrap();
        }
        std::fs::write(
            root.join("app-1.0.9259")
                .join("resources")
                .join("_app.asar"),
            b"x",
        )
        .unwrap();
        let pattern = format!("{}\\app-*\\resources", root.display());
        assert_eq!(
            resolve_path(&pattern),
            Some(root.join("app-1.0.10000-old").join("resources"))
        );
        // Only the newest folder counts: the marker there is missing.
        assert_eq!(
            resolve_path(&format!("{}\\app-*\\resources\\_app.asar", root.display())),
            None
        );
        std::fs::remove_dir_all(root.join("app-1.0.10000-old")).unwrap();
        assert!(
            resolve_path(&format!("{}\\app-*\\resources\\_app.asar", root.display())).is_some()
        );
        assert_eq!(resolve_path(&format!("{}\\nope-*", root.display())), None);
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn conflicting_apps_reference_each_other() {
        for app in CATALOG.iter() {
            for other in &app.conflicts {
                let other = CATALOG
                    .iter()
                    .find(|a| &a.id == other)
                    .expect("conflict must be a known custom app");
                assert!(
                    other.conflicts.contains(&app.id),
                    "{} and {} must list each other",
                    app.id,
                    other.id
                );
            }
        }
    }
    #[test]
    fn patch_status_detects_when_host_app_updated() {
        let dir = std::env::temp_dir().join(format!("myle-patch-test-{}", uuid::Uuid::new_v4().simple()));
        let discord_root = dir.join("Discord");
        let app_dir = discord_root.join("app-1.0.9000");
        let index_js = app_dir.join("resources").join("app").join("index.js");
        let discord_exe = app_dir.join("Discord.exe");
        std::fs::create_dir_all(index_js.parent().unwrap()).unwrap();
        std::fs::write(&discord_exe, b"exe").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&index_js, b"console.log('patched');").unwrap();

        // When Discord hasn't updated, patch is current
        assert!(patch_is_current(&index_js));

        // When Discord's executable updates after the patch, patch is no longer current
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&discord_exe, b"new exe").unwrap();
        assert!(!patch_is_current(&index_js), "Discord.exe newer than patch must invalidate activation");

        // When re-patched, patch is current again
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&index_js, b"console.log('re-patched');").unwrap();
        assert!(patch_is_current(&index_js), "re-patched file newer than Discord.exe must be current");

        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn env_expansion() {
        let windir = std::env::var("WINDIR").unwrap();
        assert_eq!(expand_env("%WINDIR%\\x"), format!("{windir}\\x"));
        assert_eq!(expand_env("%NOPE_NOT_SET%"), "%NOPE_NOT_SET%");
    }
    #[test]
    fn single_entries_come_out_of_encrypted_archives() {
        use std::io::Write;
        use zip::AesMode;
        use zip::write::SimpleFileOptions;
        let dir = std::env::temp_dir().join(format!("myle-aes-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("locked.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            let opts = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .with_aes_encryption(AesMode::Aes256, "123");
            w.start_file("release/App 2.0.0.exe", opts).unwrap();
            w.write_all(b"MZ-installer").unwrap();
            w.start_file("node_modules/big.js", opts).unwrap();
            w.write_all(&vec![b'x'; 4096]).unwrap();
            w.finish().unwrap();
        }
        let dest = dir.join("out");
        // Only the requested entry is unpacked, and a Windows-style path works.
        let mut seen = (0u64, 0u64);
        let picked = extract_zip_entry(
            &zip_path,
            "release\\App 2.0.0.exe",
            &dest,
            Some("123"),
            |done, total| seen = (done, total),
            || false,
        )
        .unwrap();
        assert_eq!(picked, dest.join("release").join("App 2.0.0.exe"));
        assert_eq!(std::fs::read(&picked).unwrap(), b"MZ-installer");
        assert_eq!(seen, (12, 12)); // progress ran to the end
        assert!(!dest.join("node_modules").exists());
        // A wrong name says what the package actually holds.
        let message =
            extract_zip_entry(&zip_path, "setup.exe", &dest, Some("123"), |_, _| {}, || false).unwrap_err();
        assert!(message.contains("release/App 2.0.0.exe"), "{message}");
        assert!(
            extract_zip_entry(
                &zip_path,
                "release/App 2.0.0.exe",
                &dest,
                Some("wrong"),
                |_, _| {},
                || false
            )
            .is_err()
        );
        assert!(extract_zip_entry(&zip_path, "nope.exe", &dest, Some("123"), |_, _| {}, || false).is_err());
        // The whole archive still unpacks with the password.
        let all = dir.join("all");
        extract_zip(&zip_path, &all, Some("123"), |_, _| {}, || false).unwrap();
        assert!(all.join("node_modules").join("big.js").exists());
        // Stopped: nothing more is written.
        let stopped = dir.join("stopped");
        assert_eq!(extract_zip(&zip_path, &stopped, Some("123"), |_, _| {}, || true).unwrap_err(), CANCELLED);
        assert!(!stopped.join("node_modules").join("big.js").metadata().is_ok_and(|meta| meta.len() > 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn zip_extraction_refuses_path_traversal() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let dir = std::env::temp_dir().join(format!("myle-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("test.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            let opts =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            w.start_file("app/tool.exe", opts).unwrap();
            w.write_all(b"MZ").unwrap();
            w.start_file("../escape.txt", opts).unwrap();
            w.write_all(b"nope").unwrap();
            w.finish().unwrap();
        }
        let dest = dir.join("out");
        extract_zip(&zip_path, &dest, None, |_, _| {}, || false).unwrap();
        assert_eq!(
            std::fs::read(dest.join("app").join("tool.exe")).unwrap(),
            b"MZ"
        );
        assert!(!dir.join("escape.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_new_version_goes_over_the_old_one_and_keeps_the_apps_own_files() {
        let dir = crate::test_dirs::temp_dir("zip-move-over");
        let (fresh, app) = (dir.join("app.myle-new"), dir.join("app"));
        for (path, text) in [("app/app.exe", "old"), ("app/settings.ini", "mine"), ("app.myle-new/app.exe", "new"), ("app.myle-new/lib/a.dll", "lib")] {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), text).unwrap();
        }
        let text = |path: &str| std::fs::read_to_string(app.join(path)).unwrap();
        // Running: nothing moves, not even the files that could.
        use std::os::windows::fs::OpenOptionsExt;
        let running = std::fs::File::options().read(true).share_mode(1).open(app.join("app.exe")).unwrap();
        assert!(move_over(&fresh, &app).unwrap_err().contains("app.exe is in use"));
        assert!(!app.join("lib").exists());
        drop(running);
        move_over(&fresh, &app).unwrap();
        assert_eq!((text("app.exe"), text("settings.ini"), text("lib/a.dll")), ("new".into(), "mine".into(), "lib".into()));
    }
}
