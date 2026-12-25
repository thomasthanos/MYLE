// ! System Cleaner: measures and removes the usual Windows leftovers. ! ! The page sends category ids only. Paths, patterns and the elevated script ! all come from the fixed table in `targets.rs`.
pub mod downloads;
pub mod health;
pub(crate) mod elevated;
mod recycle_bin;
mod rules;
mod targets;
pub use elevated::run_helper_from_args as run_elevated_helper_from_args;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use serde::Serialize;
use tauri::State;
use tauri::ipc::Channel;
use crate::apps::Jobs;
use targets::{Category, Kind};
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryInfo {
    id: String,
    title: String,
    description: String,
    hint: String,
    icon: String,
    /// At least one folder of this category is handled by the administrator pass.
    may_need_admin: bool,
    /// The category has no user folders to scan before administrator approval.
    admin_only: bool,
    /// Ticked only by the user, never by a scan.
    opt_in: bool,
}
/// Static card data, so the page can draw before any scanning happens. Off the
/// main thread: it looks for the folders of some 150 programs.
#[tauri::command(async)]
pub fn cleaner_categories() -> Vec<CategoryInfo> {
    targets::CATEGORIES
        .iter()
        .filter_map(|c| Some((c, hint(c)?)))
        .map(|(c, hint)| CategoryInfo {
            id: c.id.into(),
            title: c.title.into(),
            description: c.description.into(),
            hint,
            icon: c.icon.into(),
            may_need_admin: c.targets().iter().any(|t| t.admin),
            admin_only: !c.targets().is_empty() && c.targets().iter().all(|t| t.admin),
            opt_in: c.opt_in,
        })
        .collect()
}

/// What a category's card says it covers: for the caches of known programs, the
/// ones found on this PC, and `None` when there are none to show a card for.
fn hint(category: &Category) -> Option<String> {
    if !category.hint.is_empty() {
        return Some(category.hint.into());
    }
    let mut programs: Vec<&str> = Vec::new();
    for target in category.targets() {
        if !programs.contains(&target.program) && !target.paths().is_empty() {
            programs.push(target.program);
        }
    }
    (!programs.is_empty()).then(|| programs.join(", "))
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum ScanEvent {
    /// One category finished measuring.
    Category {
        id: String,
        bytes: u64,
        files: u64,
        locked: bool,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CleanEvent {
    Progress {
        done: usize,
        total: usize,
        current: String,
    },
    Category {
        id: String,
        bytes: u64,
        files: u64,
        skipped: u64,
        /// Bytes belonging to skipped items.
        skipped_bytes: u64,
        in_use: u64,
        in_use_bytes: u64,
        /// Of `skipped`, those the administrator pass tries again.
        admin_skipped: u64,
        /// Of `skipped_bytes`, the part the administrator pass tries again.
        admin_skipped_bytes: u64,
        locked: bool,
        /// Programs whose cache was left alone because they are running.
        close_first: Vec<String>,
    },
}
#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    bytes: u64,
    /// Categories with folders excluded from the scan.
    locked: Vec<String>,
    /// Stopped by the user: the figures are not the whole of it.
    cancelled: bool,
}
#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanSummary {
    freed: u64,
    files: u64,
    skipped: u64,
    /// Bytes belonging to skipped items.
    skipped_bytes: u64,
    /// Of `skipped`, those in administrator folders: the administrator pass
    /// tries them again and counts what it still leaves.
    admin_skipped: u64,
    /// Of `skipped_bytes`, the part the administrator pass tries again.
    admin_skipped_bytes: u64,
    /// Categories with folders excluded from the cleanup pass.
    locked: Vec<String>,
}
fn pick(ids: &[String]) -> Vec<&'static Category> {
    ids.iter().filter_map(|id| targets::find(id)).collect()
}
fn scan_categories(ids: Option<&[String]>) -> impl Iterator<Item = &'static Category> {
    targets::CATEGORIES
        .iter()
        .filter(move |category| ids.is_none_or(|ids| ids.iter().any(|id| id == category.id)))
}
// --------------------------------------------------------------------------- Scan
/// So many categories are measured at once: a big folder does not keep the
/// small ones waiting.
const SIDE_BY_SIDE: usize = 4;
/// Goes up with every "Cancel": a scan that began before it stops.
static STOPS: AtomicU64 = AtomicU64::new(0);
fn scan_switch() -> impl Fn() -> bool + Clone + Send + Sync + 'static {
    let began = STOPS.load(Ordering::SeqCst);
    move || STOPS.load(Ordering::SeqCst) != began
}
/// Stops the running scan, the one of the system folders as well.
#[tauri::command]
pub fn cleaner_cancel_scan() {
    STOPS.fetch_add(1, Ordering::SeqCst);
}
#[tauri::command]
pub async fn cleaner_scan(ids: Option<Vec<String>>, on_event: Channel<ScanEvent>) -> Result<ScanSummary, String> {
    let stop = scan_switch();
    let categories: Vec<&'static Category> = scan_categories(ids.as_deref()).collect();
    let measuring = tauri::async_runtime::spawn_blocking(move || {
        scan(&categories, &stop, |event| {
            let _ = on_event.send(event);
        })
    });
    measuring.await.map_err(|e| e.to_string())
}
fn scan(categories: &[&'static Category], stop: &(impl Fn() -> bool + Sync), on_event: impl Fn(ScanEvent) + Sync) -> ScanSummary {
    let next = AtomicUsize::new(0);
    let summary = Mutex::new(ScanSummary::default());
    std::thread::scope(|threads| {
        for _ in 0..SIDE_BY_SIDE.min(categories.len()) {
            threads.spawn(|| {
                while let Some(category) = categories.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let measured = measure(category, stop);
                    // Half a figure is worse than none.
                    if stop() {
                        return;
                    }
                    let mut summary = summary.lock().unwrap_or_else(|p| p.into_inner());
                    summary.bytes += measured.bytes;
                    if measured.locked {
                        summary.locked.push(category.id.into());
                    }
                    on_event(ScanEvent::Category {
                        id: category.id.into(),
                        bytes: measured.bytes,
                        files: measured.files,
                        locked: measured.locked,
                    });
                }
            });
        }
    });
    let mut summary = summary.into_inner().unwrap_or_else(|p| p.into_inner());
    summary.cancelled = stop();
    summary
}
/// Whether the application itself was started as administrator.
#[tauri::command]
pub fn cleaner_is_elevated() -> bool {
    crate::elevated_pipe::is_elevated(std::process::id())
}

/// Relaunches the application as Administrator through a UAC prompt,
/// keeping navigation to the system cleaner.
#[tauri::command]
pub async fn cleaner_relaunch_elevated(app: tauri::AppHandle) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_str = current_exe
        .to_str()
        .ok_or_else(|| "The application path is not valid Unicode.".to_string())?;

    // The new copy waits for this one to go, so a declined prompt changes nothing here.
    let args = ["--open-system-cleaner".to_string(), crate::one_copy::TAKES_OVER.to_string()];
    match crate::apps::process::start_elevated(exe_str, &args).await? {
        0 => {
            app.exit(0);
            Ok(())
        }
        crate::apps::process::ERROR_CANCELLED => Err(crate::elevated_pipe::DECLINED.into()),
        code => Err(format!("Could not start as administrator (code {code})")),
    }
}

#[tauri::command]
pub async fn cleaner_admin_ready() -> bool {
    cleaner_is_elevated() || elevated::is_running().await
}
/// Measures only the system folders. The caller adds these figures to its
/// existing user scan. The helper asks for approval the first time it starts.
#[tauri::command]
pub async fn cleaner_scan_elevated(ids: Option<Vec<String>>, on_event: Channel<ScanEvent>) -> Result<ScanSummary, String> {
    let locked: Vec<&'static Category> = scan_categories(ids.as_deref())
        .filter(|c| c.targets().iter().any(|t| t.admin))
        .collect();
    let stop = scan_switch();
    let folders = locked.clone();
    // On its own: stopped here, the helper still ends what it is doing, and serves the next scan.
    let measuring = tauri::async_runtime::spawn(async move { elevated::run(&folders, elevated::Action::Measure).await });
    let totals = tokio::select! {
        totals = measuring => totals.map_err(|e| e.to_string())??,
        _ = async { while !stop() { tokio::time::sleep(std::time::Duration::from_millis(100)).await } } => {
            return Ok(ScanSummary { cancelled: true, ..ScanSummary::default() });
        }
    };
    let mut summary = ScanSummary::default();
    for category in locked {
        let measured = totals.get(category.id).copied().unwrap_or_default();
        summary.bytes += measured.bytes;
        let _ = on_event.send(ScanEvent::Category {
            id: category.id.into(),
            bytes: measured.bytes,
            files: measured.files,
            locked: measured.failed,
        });
    }
    Ok(summary)
}
fn measure(category: &Category, stop: &impl Fn() -> bool) -> targets::Measured {
    match category.kind {
        Kind::RecycleBin => {
            let (bytes, files) = recycle_bin::query().unwrap_or_default();
            targets::Measured {
                bytes,
                files,
                locked: false,
            }
        }
        Kind::Folders(list) => list
            .iter()
            .fold(targets::Measured::default(), |mut acc, target| {
                if target.admin {
                    acc.locked = true;
                    return acc;
                }
                let one = targets::measure(target, stop);
                acc.bytes += one.bytes;
                acc.files += one.files;
                acc.locked |= one.locked;
                acc
            }),
    }
}
// --------------------------------------------------------------------------- Clean
#[tauri::command]
pub async fn cleaner_clean(
    jobs: State<'_, Jobs>,
    ids: Vec<String>,
    on_event: Channel<CleanEvent>,
) -> Result<CleanSummary, String> {
    // winget and our own downloads keep installers in %TEMP% between the download and the install; emptying it then breaks the install. Held until the cleaning ends, so no install can start meanwhile either.
    let reservation = reserve(&jobs)?;
    let categories = pick(&ids);
    let handle = tauri::async_runtime::spawn_blocking(move || {
        let _reservation = reservation;
        let total = categories.len();
        let mut summary = CleanSummary::default();
        for (index, category) in categories.iter().enumerate() {
            let _ = on_event.send(CleanEvent::Progress {
                done: index,
                total,
                current: category.title.into(),
            });
            let (cleaned, close_first) = clean(category);
            summary.freed += cleaned.bytes;
            summary.files += cleaned.files;
            summary.skipped += cleaned.skipped;
            summary.skipped_bytes += cleaned.skipped_bytes;
            summary.admin_skipped += cleaned.admin_skipped;
            summary.admin_skipped_bytes += cleaned.admin_skipped_bytes;
            if cleaned.locked {
                summary.locked.push(category.id.into());
            }
            let _ = on_event.send(CleanEvent::Category {
                id: category.id.into(),
                bytes: cleaned.bytes,
                files: cleaned.files,
                skipped: cleaned.skipped,
                skipped_bytes: cleaned.skipped_bytes,
                in_use: cleaned.in_use,
                in_use_bytes: cleaned.in_use_bytes,
                admin_skipped: cleaned.admin_skipped,
                admin_skipped_bytes: cleaned.admin_skipped_bytes,
                locked: cleaned.locked,
                close_first,
            });
        }
        let _ = on_event.send(CleanEvent::Progress {
            done: total,
            total,
            current: String::new(),
        });
        summary
    });
    handle.await.map_err(|e| e.to_string())
}
/// Removes what only an administrator can remove, in one UAC prompt.
#[tauri::command]
pub async fn cleaner_clean_elevated(
    jobs: State<'_, Jobs>,
    ids: Vec<String>,
    on_event: Channel<CleanEvent>,
) -> Result<CleanSummary, String> {
    let _reservation = reserve(&jobs)?;
    let categories: Vec<&'static Category> = pick(&ids)
        .into_iter()
        .filter(|c| c.targets().iter().any(|t| t.admin))
        .collect();
    let totals = elevated::run(&categories, elevated::Action::Clean).await?;
    let mut summary = CleanSummary::default();
    for category in categories {
        let entry = totals.get(category.id).copied().unwrap_or_default();
        summary.freed += entry.bytes;
        summary.files += entry.files;
        summary.skipped += entry.skipped;
        summary.skipped_bytes += entry.skipped_bytes;
        let _ = on_event.send(CleanEvent::Category {
            id: category.id.into(),
            bytes: entry.bytes,
            files: entry.files,
            skipped: entry.skipped,
            skipped_bytes: entry.skipped_bytes,
            in_use: entry.in_use,
            in_use_bytes: entry.in_use_bytes,
            admin_skipped: 0,
            admin_skipped_bytes: 0,
            locked: entry.failed,
            close_first: Vec::new(),
        });
    }
    Ok(summary)
}
/// The whole job registry, for as long as the cleaning takes: no app install
/// or update is running, and none can start until this is dropped.
fn reserve(jobs: &Jobs) -> Result<crate::apps::JobHandle, String> {
    jobs.start_exclusive(&format!("system-cleaner-{}", uuid::Uuid::new_v4().simple()))
        .map_err(|_| "Wait for the running app installs or updates to finish, then clean.".to_string())
}
/// Cleans a category, and names the programs that have to be closed first.
fn clean(category: &Category) -> (targets::Cleaned, Vec<String>) {
    let mut close_first: Vec<String> = Vec::new();
    let cleaned = match category.kind {
        Kind::RecycleBin => {
            let (bytes, files) = recycle_bin::query().unwrap_or_default();
            match recycle_bin::empty() {
                Ok(()) => targets::Cleaned {
                    bytes,
                    files,
                    ..Default::default()
                },
                Err(_) => targets::Cleaned {
                    skipped: files,
                    skipped_bytes: bytes,
                    ..Default::default()
                },
            }
        }
        Kind::Folders(list) => list
            .iter()
            .fold(targets::Cleaned::default(), |mut acc, target| {
                if target.admin {
                    acc.locked = true;
                    return acc;
                }
                // Asked again for each folder: a program can start meanwhile.
                if !target.running.is_empty() && is_running(target, targets::running_programs().as_ref()) {
                    let kept = targets::measure(target, &|| false);
                    acc.skipped += kept.files;
                    acc.skipped_bytes += kept.bytes;
                    acc.in_use += kept.files;
                    acc.in_use_bytes += kept.bytes;
                    if kept.files > 0 && !close_first.iter().any(|name| name == target.program) {
                        close_first.push(target.program.to_owned());
                    }
                    return acc;
                }
                let one = targets::clean(target);
                acc.bytes += one.bytes;
                acc.files += one.files;
                acc.skipped += one.skipped;
                acc.skipped_bytes += one.skipped_bytes;
                acc.in_use += one.in_use;
                acc.in_use_bytes += one.in_use_bytes;
                acc.locked |= one.locked;
                acc
            }),
    };
    (cleaned, close_first)
}

/// Whether the program whose cache this is runs. When Windows does not say, it might.
fn is_running(target: &targets::Target, running: Option<&std::collections::HashSet<String>>) -> bool {
    running.is_none_or(|running| target.running.iter().any(|name| running.contains(&name.to_lowercase())))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_install_starts_while_cleaning_and_none_is_cut_short() {
        let jobs = Jobs::default();
        let cleaning = reserve(&jobs).unwrap();
        assert!(jobs.start("some-app").is_err());
        drop(cleaning);
        let install = jobs.start("some-app").unwrap();
        assert!(reserve(&jobs).is_err());
        drop(install);
        assert!(reserve(&jobs).is_ok());
    }
    #[test]
    fn cards_describe_every_category_and_flag_the_admin_ones() {
        let cards = cleaner_categories();
        // A card for every place of Windows, and for the caches of programs that are here.
        assert!(cards.len() >= 6 && cards.len() <= targets::CATEGORIES.len());
        assert!(cards.iter().all(|card| !card.hint.is_empty()));
        let by_id = |id: &str| cards.iter().find(|c| c.id == id).unwrap();
        assert!(by_id("prefetch").admin_only);
        assert!(by_id("windows-update").admin_only);
        assert!(!by_id("temp").admin_only);
        assert!(!by_id("errors").admin_only);
        assert!(by_id("errors").may_need_admin);
        assert!(!by_id("recycle-bin").admin_only);
        assert!(
            by_id("temp").may_need_admin,
            "C:\\Windows\\Temp needs rights"
        );
        assert!(!by_id("recycle-bin").may_need_admin);
        assert!(!by_id("thumbnails").may_need_admin);
    }
    #[test]
    fn standard_pass_leaves_system_only_targets_to_the_admin_helper() {
        let dir = crate::test_dirs::temp_dir("cleaner-admin-only");
        let file = dir.join("test.tmp");
        std::fs::write(&file, b"data").unwrap();
        let path = Box::leak(dir.to_str().unwrap().to_owned().into_boxed_str());
        let list = Box::leak(Box::new([targets::Target {
            dir: path,
            patterns: &[],
            admin: true,
            program: "",
            running: &[],
            fresh_stays: false,
        }]));
        let category = Category {
            kind: Kind::Folders(list),
            ..*targets::find("windows-update").unwrap()
        };
        assert_eq!(measure(&category, &|| false), targets::Measured { locked: true, ..Default::default() });
        assert_eq!(clean(&category), (targets::Cleaned { locked: true, ..Default::default() }, Vec::new()));
        assert!(file.exists());
    }
    #[test]
    fn every_category_is_measured_once_and_a_stopped_scan_says_so() {
        let dir = crate::test_dirs::temp_dir("cleaner-scan");
        let categories: Vec<&'static Category> = (0..9)
            .map(|index| {
                let folder = dir.join(index.to_string());
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::write(folder.join("file"), vec![0; index]).unwrap();
                let list: &'static [targets::Target] = Box::leak(Box::new([targets::Target {
                    dir: folder.to_string_lossy().into_owned().leak(),
                    patterns: &[],
                    admin: false,
                    program: "",
                    running: &[],
                    fresh_stays: false,
                }]));
                let category: &'static Category = Box::leak(Box::new(Category {
                    id: format!("c{index}").leak(),
                    kind: Kind::Folders(list),
                    ..*targets::find("windows-update").unwrap()
                }));
                category
            })
            .collect();
        let seen = Mutex::new(Vec::new());
        let note = |ScanEvent::Category { id, bytes, .. }| seen.lock().unwrap().push((id, bytes));
        assert_eq!(scan(&categories, &|| false, note), ScanSummary { bytes: 36, ..Default::default() });
        let mut all = std::mem::take(&mut *seen.lock().unwrap());
        all.sort();
        assert_eq!(all, (0..9).map(|index| (format!("c{index}"), index)).collect::<Vec<_>>());
        assert!(scan(&categories, &|| true, note).cancelled && seen.lock().unwrap().is_empty());
    }
    #[test]
    fn a_running_programs_cache_is_left_alone_and_the_program_named() {
        let dir = std::env::temp_dir().join(format!("myle-cleaner-running-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Cache")).unwrap();
        std::fs::write(dir.join("Cache").join("page"), b"data").unwrap();
        let own: &'static str = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned().leak();
        let with = |running: Vec<&'static str>| Category {
            kind: Kind::Folders(Box::leak(Box::new([targets::Target {
                dir: format!(r"{}\Cache", dir.display()).leak(),
                patterns: &[],
                admin: false,
                program: "Browser",
                running: running.leak(),
                fresh_stays: false,
            }]))),
            ..*targets::find("temp").unwrap()
        };
        let (kept, close_first) = clean(&with(vec!["nothing.exe", own]));
        assert_eq!((kept.files, kept.in_use, kept.in_use_bytes), (0, 1, 4));
        assert_eq!(close_first, ["Browser"]);
        let (cleaned, close_first) = clean(&with(vec!["nothing.exe"]));
        assert_eq!((cleaned.files, cleaned.in_use), (1, 0));
        assert!(close_first.is_empty());
        // Windows does not say what runs: nothing is touched.
        assert!(is_running(&with(vec!["nothing.exe"]).targets()[0], None));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn unknown_ids_are_dropped_rather_than_guessed() {
        assert_eq!(pick(&["temp".into(), "nope".into()]).len(), 1);
        assert!(pick(&[r"..\..\Windows".into()]).is_empty());
    }
    #[test]
    fn a_scan_accepts_only_matching_categories_when_ids_are_supplied() {
        let ids = ["prefetch".to_string(), "unknown".to_string(), "prefetch".to_string()];
        let selected: Vec<_> = scan_categories(Some(&ids)).map(|category| category.id).collect();
        assert_eq!(selected, ["prefetch"]);
        assert_eq!(scan_categories(Some(&[])).count(), 0);
        assert_eq!(scan_categories(None).count(), targets::CATEGORIES.len());
    }
    #[test]
    fn events_serialize_for_the_page() {
        let json = serde_json::to_value(ScanEvent::Category {
            id: "temp".into(),
            bytes: 10,
            files: 2,
            locked: true,
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "event": "category", "data": { "id": "temp", "bytes": 10, "files": 2, "locked": true } })
        );
        let cleaned = serde_json::to_value(CleanEvent::Category {
            id: "temp".into(),
            bytes: 10,
            files: 2,
            skipped: 3,
            skipped_bytes: 2048,
            in_use: 1,
            in_use_bytes: 512,
            admin_skipped: 1,
            admin_skipped_bytes: 1024,
            locked: false,
            close_first: vec!["Discord".into()],
        })
        .unwrap();
        assert_eq!(cleaned["data"]["closeFirst"], serde_json::json!(["Discord"]));
        assert_eq!(cleaned["data"]["adminSkipped"], 1);
        assert_eq!(cleaned["data"]["skippedBytes"], 2048);
        assert_eq!(cleaned["data"]["inUse"], 1);
        assert_eq!(cleaned["data"]["inUseBytes"], 512);
        assert_eq!(cleaned["data"]["adminSkippedBytes"], 1024);
        let summary = serde_json::to_value(CleanSummary {
            admin_skipped: 4,
            skipped_bytes: 512,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(summary["adminSkipped"], 4);
        assert_eq!(summary["skippedBytes"], 512);
    }
}
