// ! System Cleaner's Software Health: eight scans of what installed ! software leaves, starts, may use and shows, and the reversible changes ! offered for each finding. ! ! The page sends finding ids only. What a finding points at (a folder, a ! registry key, a service) stays here, from the scan that found it, so a ! change can only ever touch what a scan listed. Every change is ! non-destructive: files go to the Recycle Bin, a registry key is exported ! to a .reg file before it is deleted, and every switch is written to the ! restore list with the value it had.
mod registry_leftovers;
mod scans;
pub(crate) mod sys;
use registry_leftovers::{KeyRef, Proof};
pub(crate) use scans::install_locations;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;
use winreg::RegValue;
use winreg::enums::{KEY_ALL_ACCESS, KEY_WOW64_64KEY, RegType};
/// The eight modules, in page order.
pub const MODULES: [&str; 8] = [
    "leftovers",
    "broken",
    "redundant",
    "hibernation",
    "permissions",
    "notifications",
    "installers",
    "suspicious",
];
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub module: &'static str,
    pub title: String,
    /// The app the item belongs to, when the scan could tell.
    pub app: Option<String>,
    /// What ties the item to the app and supports the decision: one line
    /// each, Registry keys by hive, view and path.
    pub evidence: Vec<String>,
    pub detail: String,
    pub path: Option<String>,
    pub size: Option<u64>,
    /// 0..100: how sure the scan is that this is safe to act on.
    pub confidence: Option<u8>,
    /// For switches: on now?
    pub enabled: Option<bool>,
    /// Short labels: "Unsigned", "Developer mode", "Camera"…
    pub flags: Vec<String>,
    /// What can be done: "recycle", "forceClean", "deleteKey", "disable",
    /// "enable", "manual", "revoke", "allow", "mute", "unmute", "block", "open".
    pub actions: Vec<&'static str>,
    pub cleanup_action: Option<&'static str>,
    pub recommended: bool,
    pub review_reason: Option<String>,
    /// What stands in the way right now; without it, it can be cleaned or changed.
    pub blocked: Option<Blocked>,
}
/// What has to happen before a finding can be cleaned or changed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Blocked {
    /// Its program is open, and uses it.
    Program { name: String },
    /// This account may not.
    Admin,
}
impl Blocked {
    fn program(name: &str) -> Self {
        Self::Program { name: name.into() }
    }
    fn reason(&self) -> String {
        match self {
            Self::Program { name } => format!("{name} is open and uses it. Close {name}, then try again."),
            Self::Admin => ADMIN_ONLY.into(),
        }
    }
}
const ADMIN_ONLY: &str = "Only an administrator can do this. Restart MYLE as administrator.";
/// What a finding points at; never leaves the backend.
#[derive(Clone, Debug)]
pub enum Target {
    Paths(Vec<PathBuf>),
    UninstallKey {
        hive: &'static str,
        path: String,
        dirs: Vec<PathBuf>,
    },
    Startup {
        hive: &'static str,
        approved: String,
        name: String,
    },
    Service {
        name: String,
        start: u32,
    },
    Consent {
        path: String,
    },
    Background {
        path: String,
    },
    Notify {
        path: String,
    },
    ChromeSite {
        exe: &'static str,
        prefs: PathBuf,
        key: String,
    },
    FirefoxNotify {
        exe: &'static str,
        user_js: PathBuf,
    },
    Open {
        exe: String,
        url: String,
    },
    Task {
        name: String,
    },
    /// A known app's leftovers (`registry_leftovers`): physical Registry keys
    /// and folders, changed only while `proof` still holds. `prune` is the
    /// app's parent key, removed when nothing is left in it.
    AppLeftover {
        keys: Vec<KeyRef>,
        folders: Vec<PathBuf>,
        proof: Proof,
        prune: Option<KeyRef>,
    },
    Info,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Undo {
    RegImport {
        file: String,
    },
    Binary {
        hive: String,
        path: String,
        name: String,
        old: Option<Vec<u8>>,
    },
    Text {
        hive: String,
        path: String,
        name: String,
        old: Option<String>,
    },
    Dword {
        hive: String,
        path: String,
        names: Vec<String>,
        old: Vec<Option<u32>>,
    },
    Service {
        name: String,
        start: u32,
    },
    ChromeSite {
        exe: String,
        prefs: String,
        key: String,
        old: serde_json::Value,
    },
    UserJs {
        exe: String,
        path: String,
        old: Option<String>,
    },
    Task {
        name: String,
    },
    /// Files in the Recycle Bin: restored from there.
    Recycled {
        paths: Vec<String>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreEntry {
    pub id: String,
    /// Unix milliseconds.
    pub at: i64,
    pub module: String,
    pub title: String,
    pub undo: Undo,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleReport {
    pub module: &'static str,
    pub findings: Vec<Finding>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "camelCase")]
pub enum HealthEvent {
    /// A module started scanning.
    Started { module: &'static str },
    /// How far a module is, 0..1.
    Step { module: &'static str, fraction: f32 },
    /// A module finished: its findings, straight away.
    Result { report: ModuleReport },
}
/// What happened to one finding, as the backend saw it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub id: String,
    /// Cleaned or already gone.
    pub ok: bool,
    /// "cleaned", "alreadyGone", "kept" or "failed".
    pub status: &'static str,
    /// Why it was kept or failed.
    pub message: Option<String>,
    pub title: String,
    pub app: Option<String>,
    /// The findings that stay but are different now: a switch that was used, one that turned out to be blocked.
    pub changed: Vec<Finding>,
}
/// The outcome of one change, before it becomes an `ApplyResult`.
#[derive(Clone, Debug, PartialEq)]
enum Outcome {
    Cleaned,
    AlreadyGone,
    /// Left in place on purpose, with the reason.
    Kept(String),
    /// Left in place until something else happens, with the reason.
    Blocked(Blocked, String),
    Failed(String),
}
impl From<Result<(), String>> for Outcome {
    fn from(result: Result<(), String>) -> Self {
        match result {
            Ok(()) => Self::Cleaned,
            Err(message) if message == ADMIN_ONLY => Blocked::Admin.into(),
            Err(message) => Self::Failed(message),
        }
    }
}
impl From<Blocked> for Outcome {
    fn from(blocked: Blocked) -> Self {
        let reason = blocked.reason();
        Self::Blocked(blocked, reason)
    }
}
impl ApplyResult {
    fn of(id: String, finding: Option<&Finding>, outcome: Outcome) -> Self {
        let (status, message) = match outcome {
            Outcome::Cleaned => ("cleaned", None),
            Outcome::AlreadyGone => ("alreadyGone", None),
            Outcome::Kept(reason) | Outcome::Blocked(_, reason) => ("kept", Some(reason)),
            Outcome::Failed(reason) => ("failed", Some(reason)),
        };
        Self {
            id,
            ok: matches!(status, "cleaned" | "alreadyGone"),
            status,
            message,
            title: finding.map_or_else(|| "Unavailable item".into(), |f| f.title.clone()),
            app: finding.and_then(|f| f.app.clone()),
            changed: Vec::new(),
        }
    }
}
static FOUND: LazyLock<Mutex<HashMap<String, (Finding, Target)>>> = LazyLock::new(Default::default);
static OPERATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
// Shared with Uninstall Apps (shelved/uninstall-apps); kept for when it returns.
#[allow(dead_code)]
pub(crate) fn operation() -> Result<tokio::sync::MutexGuard<'static, ()>, String> {
    OPERATION.try_lock().map_err(|_| "Software Health or Uninstall Apps is busy.".into())
}
/// Target identity is independent of the scan, display name and switch state.
fn target_identity(target: &Target) -> String {
    let lower = |s: &str| s.replace('/', "\\").to_lowercase();
    match target {
        Target::Paths(paths) => {
            let mut paths: Vec<_> = paths.iter().map(|p| lower(&p.to_string_lossy())).collect();
            paths.sort();
            format!("paths:{paths:?}")
        }
        Target::UninstallKey { hive, path, .. } => {
            format!("uninstall:{}:{}", lower(hive), lower(path))
        }
        Target::Startup {
            hive,
            approved,
            name,
        } => format!(
            "startup:{}:{}:{}",
            lower(hive),
            lower(approved),
            lower(name)
        ),
        Target::Service { name, .. } => format!("service:{}", lower(name)),
        Target::Consent { path } => format!("consent:{}", lower(path)),
        Target::Background { path } => format!("background:{}", lower(path)),
        Target::Notify { path } => format!("notify:{}", lower(path)),
        Target::ChromeSite { prefs, key, .. } => {
            format!("chrome:{}:{key}", lower(&prefs.to_string_lossy()))
        }
        Target::FirefoxNotify { user_js, .. } => {
            format!("firefox:{}", lower(&user_js.to_string_lossy()))
        }
        Target::Open { exe, url } => format!("open:{}:{url}", lower(exe)),
        Target::Task { name } => format!("task:{}", lower(name)),
        Target::AppLeftover { keys, folders, .. } => {
            let mut parts: Vec<_> = keys
                .iter()
                .map(|key| lower(&key.shown()))
                .chain(folders.iter().map(|p| lower(&p.to_string_lossy())))
                .collect();
            parts.sort();
            format!("app:{parts:?}")
        }
        Target::Info => "info".into(),
    }
}
/// The program that has to be closed before `target` is changed: its file, and its name for people.
fn program_of(module: &str, target: &Target) -> Option<(&'static str, &'static str)> {
    match target {
        Target::Paths(paths) if module == "redundant" => paths.first().and_then(|path| scans::cache_owner(path)),
        Target::ChromeSite { exe, .. } | Target::FirefoxNotify { exe, .. } => Some((exe, scans::browser_name(exe))),
        _ => None,
    }
}
fn prepare_finding(f: &mut Finding, target: &Target) {
    let identity = if matches!(target, Target::Info) {
        format!("info:{}:{:?}", f.title, f.path)
    } else {
        target_identity(target)
    };
    let digest: String = Sha256::digest(identity.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    f.id = format!("{}-{digest}", f.module);
    f.cleanup_action = match (f.module, target) {
        ("leftovers" | "redundant" | "installers", Target::Paths(_)) => Some("recycle"),
        ("leftovers" | "broken", Target::UninstallKey { .. }) => Some("deleteKey"),
        ("leftovers", Target::AppLeftover { .. }) => f.actions.first().copied(),
        _ => None,
    };
    if f.cleanup_action.is_some() && !f.recommended && f.review_reason.is_none() {
        f.review_reason =
            Some("It may still belong to a program you use.".into());
    }
}
/// One finding per id (the first): the page keys its list by id, and a
/// repeated one stops the list from showing at all.
fn keep_first_of_each_id(items: &mut Vec<(Finding, Target)>) {
    let mut ids = std::collections::HashSet::new();
    items.retain(|(finding, _)| ids.insert(finding.id.clone()));
}
fn target_claims(target: &Target) -> Vec<String> {
    let path = |p: &PathBuf| {
        format!(
            "path:{}",
            p.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        )
    };
    match target {
        Target::Paths(paths) => paths.iter().map(path).collect(),
        Target::AppLeftover { keys, folders, .. } => keys
            .iter()
            .map(|key| format!("key:{}", key.shown().to_lowercase()))
            .chain(folders.iter().map(path))
            .collect(),
        _ => vec![target_identity(target)],
    }
}
#[cfg(test)]
fn claim_target(target: &Target, seen: &mut std::collections::HashSet<String>) -> bool {
    claim_keys(&target_claims(target), seen)
}
#[derive(Clone, Debug, Deserialize)]
pub struct BatchItem {
    pub id: String,
    pub action: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchProgress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}
#[cfg(test)]
mod identity_tests {
    use super::*;
    #[test]
    fn a_repeated_finding_is_listed_once() {
        // Three processes of one program, as the hibernation scan once sent.
        let process = |detail: &str| Finding {
            id: String::new(),
            module: "hibernation",
            title: "claude".into(),
            detail: detail.into(),
            path: Some(r"C:\Program Files\Claude\claude.exe".into()),
            size: None,
            confidence: None,
            enabled: None,
            flags: vec![],
            actions: vec![],
            cleanup_action: None,
            recommended: false,
            ..Default::default()
        };
        let mut items: Vec<_> = ["first", "second", "third"].map(|detail| (process(detail), Target::Info)).into();
        items.push((Finding { title: "other".into(), ..process("other") }, Target::Info));
        for (finding, target) in &mut items {
            prepare_finding(finding, target);
        }
        keep_first_of_each_id(&mut items);
        let kept: Vec<_> = items.iter().map(|(f, _)| f.detail.as_str()).collect();
        assert_eq!(kept, ["first", "other"]);
    }
    #[test]
    fn target_identity_is_stable_and_windows_paths_ignore_case() {
        assert_eq!(
            target_identity(&Target::Paths(vec![PathBuf::from(r"C:\Cache\App")])),
            target_identity(&Target::Paths(vec![PathBuf::from(r"c:\cache\app")]))
        );
        assert_ne!(
            target_identity(&Target::Consent {
                path: "camera".into()
            }),
            target_identity(&Target::Consent {
                path: "microphone".into()
            })
        );
    }
    #[test]
    fn batch_rejects_duplicate_and_conflicting_targets_before_execution() {
        let target = Target::Paths(vec![PathBuf::from(r"C:\Cache")]);
        let mut seen = std::collections::HashSet::new();
        assert!(claim_target(&target, &mut seen));
        assert!(!claim_target(&target, &mut seen));
        let nested = Target::Paths(vec![PathBuf::from(r"C:\Cache\child")]);
        assert!(!claim_target(&nested, &mut seen));
    }
    #[test]
    fn overlap_does_not_discard_unprocessed_folders_or_registry_keys() {
        let covered = std::collections::HashSet::from(["path:c:\\cache".to_string()]);
        let target = Target::Paths(vec![
            PathBuf::from(r"C:\Cache\child"),
            PathBuf::from(r"C:\Other"),
        ]);
        let Some(Target::Paths(paths)) = uncovered_target(&target, "recycle", &covered) else {
            panic!("Other folder was lost");
        };
        assert_eq!(paths, vec![PathBuf::from(r"C:\Other")]);
        let target = Target::UninstallKey {
            hive: "HKCU",
            path: "Software\\Fixture".into(),
            dirs: vec![PathBuf::from(r"C:\Cache")],
        };
        let Some(Target::UninstallKey { dirs, .. }) =
            uncovered_target(&target, "forceClean", &covered)
        else {
            panic!("Registry key was lost");
        };
        assert!(dirs.is_empty());
        let child_covered = std::collections::HashSet::from(["path:c:\\cache\\child".to_string()]);
        assert!(
            uncovered_target(
                &Target::Paths(vec![PathBuf::from(r"C:\Cache")]),
                "recycle",
                &child_covered
            )
            .is_some()
        );
    }
    #[test]
    fn recommendation_never_uses_confidence_as_automatic_permission() {
        let mut f = Finding {
            id: String::new(),
            module: "leftovers",
            title: "old folder".into(),
            detail: String::new(),
            path: None,
            size: None,
            confidence: Some(100),
            enabled: None,
            flags: vec![],
            actions: vec!["recycle"],
            cleanup_action: None,
            recommended: false,
            ..Default::default()
        };
        prepare_finding(&mut f, &Target::Paths(vec![PathBuf::from(r"C:\old")]));
        assert!(!f.recommended);
        assert_eq!(f.cleanup_action, Some("recycle"));
        let original = f.id.clone();
        prepare_finding(&mut f, &Target::Paths(vec![PathBuf::from(r"C:\old")]));
        assert_eq!(original, f.id);
        f.module = "broken";
        f.actions = vec!["forceClean", "deleteKey"];
        prepare_finding(
            &mut f,
            &Target::UninstallKey {
                hive: "HKCU",
                path: "Software\\Example".into(),
                dirs: vec![PathBuf::from(r"C:\old")],
            },
        );
        assert_eq!(f.cleanup_action, Some("deleteKey"));
        assert!(!f.recommended);
    }
    #[tokio::test]
    async fn native_commands_refuse_concurrent_changes_and_stale_ids() {
        let guard = OPERATION.lock().await;
        assert!(
            apply_batch(vec![], false, &[], None)
                .await
                .unwrap_err()
                .contains("busy")
        );
        assert!(
            cleaner_health_restore("no-such-fixture".into())
                .await
                .unwrap_err()
                .contains("busy")
        );
        drop(guard);
        let results = apply_batch(
            vec![BatchItem {
                id: "no-such-fixture".into(),
                action: "recycle".into(),
            }],
            false,
            &[],
            None,
        )
        .await
        .unwrap();
        assert_eq!(results.len(), 1);
        assert!(!results[0].ok);
        assert!(results[0].message.as_ref().unwrap().contains("Scan again"));
    }
    #[test]
    fn conflicting_actions_are_rejected_without_touching_targets() {
        let target = Target::UninstallKey {
            hive: "HKCU",
            path: "Software\\Fixture".into(),
            dirs: vec![],
        };
        let f = Finding {
            id: "fixture".into(),
            module: "broken",
            title: "fixture".into(),
            detail: String::new(),
            path: None,
            size: None,
            confidence: None,
            enabled: None,
            flags: vec![],
            actions: vec!["deleteKey", "forceClean"],
            cleanup_action: Some("deleteKey"),
            recommended: false,
            ..Default::default()
        };
        let requests = vec![
            (
                BatchItem {
                    id: f.id.clone(),
                    action: "deleteKey".into(),
                },
                Some((f.clone(), target.clone())),
            ),
            (
                BatchItem {
                    id: f.id.clone(),
                    action: "forceClean".into(),
                },
                Some((f.clone(), target)),
            ),
        ];
        assert!(
            validate_batch(&requests)
                .unwrap_err()
                .contains("different actions")
        );
    }
    #[tokio::test]
    async fn exported_registry_fixture_can_be_restored() {
        let fixture = crate::test_dirs::TestKey::new("health-restore");
        let path = fixture.path();
        let root = sys::root("HKCU");
        fixture.open().set_value("Fixture", &"original").unwrap();
        let file = crate::test_dirs::temp_dir("health-restore").join("copy.reg");
        sys::export_key("HKCU", path, &file).unwrap();
        root.delete_subkey_all(path).unwrap();
        undo(&Undo::RegImport {
            file: file.to_string_lossy().into_owned(),
        })
        .await
        .unwrap();
        let restored = root.open_subkey(path).unwrap();
        assert_eq!(
            restored.get_value::<String, _>("Fixture").unwrap(),
            "original"
        );
    }
}
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
fn health_dir() -> Result<PathBuf, String> {
    // Tests keep their restore list and backups apart from the person's own.
    #[cfg(test)]
    let dir = std::env::temp_dir().join(format!("myle-health-tests-{}", std::process::id()));
    #[cfg(not(test))]
    let dir = crate::storage::roaming_dir()?.join("software-health");
    std::fs::create_dir_all(dir.join("backups")).map_err(|e| e.to_string())?;
    crate::storage::hide(&dir);
    Ok(dir)
}
#[cfg(test)]
thread_local! {
    /// A test's way to make the restore list unwritable.
    static JOURNAL_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn journal_path() -> Result<PathBuf, String> {
    Ok(health_dir()?.join("restore.json"))
}
fn read_journal() -> Result<Vec<RestoreEntry>, String> {
    crate::storage::read_json(&journal_path()?).map(Option::unwrap_or_default)
}
fn write_journal(list: &[RestoreEntry]) -> Result<(), String> {
    #[cfg(test)]
    if JOURNAL_FAILS.get() {
        return Err("The restore list could not be written.".into());
    }
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    crate::game_saves::atomic::write(&journal_path()?, &bytes)
}
fn remember(module: &str, title: &str, undo: Undo) -> Result<(), String> {
    let mut list = read_journal()?;
    list.insert(
        0,
        RestoreEntry {
            id: uuid::Uuid::new_v4().simple().to_string(),
            at: now_ms(),
            module: module.into(),
            title: title.into(),
            undo,
        },
    );
    list.truncate(500);
    write_journal(&list)
}
// ─── Commands ──────────────────────────────────────────────────────────────
/// Scans `modules` (all when empty), reporting each as it starts and ends.
#[tauri::command]
pub async fn cleaner_health_scan(
    modules: Vec<String>,
    on_event: Channel<HealthEvent>,
) -> Result<Vec<ModuleReport>, String> {
    let _operation = OPERATION
        .try_lock()
        .map_err(|_| "Software Health is busy. Wait for the current operation.".to_string())?;
    let wanted: Vec<&'static str> = MODULES
        .iter()
        .copied()
        .filter(|m| modules.is_empty() || modules.iter().any(|w| w == m))
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        // Every module at once: they read different places, and the slow ones (PowerShell, folder sizes) no longer hold the others back.
        let reports = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for module in wanted.iter().copied() {
                let on_event = &on_event;
                let reports = &reports;
                scope.spawn(move || {
                    let _ = on_event.send(HealthEvent::Started { module });
                    let tick = |fraction: f32| {
                        let _ = on_event.send(HealthEvent::Step { module, fraction });
                    };
                    let (mut items, error) = match scans::scan(module, &tick) {
                        Ok(result) => (result.items, result.warning),
                        Err(error) => (Vec::new(), Some(error)),
                    };
                    for (finding, target) in &mut items {
                        prepare_finding(finding, target);
                    }
                    keep_first_of_each_id(&mut items);
                    let findings: Vec<Finding> = items.iter().map(|(f, _)| f.clone()).collect();
                    {
                        let mut store = FOUND.lock().unwrap_or_else(|p| p.into_inner());
                        store.retain(|_, (f, _)| f.module != module);
                        store.extend(items.into_iter().map(|(f, t)| (f.id.clone(), (f, t))));
                    }
                    let report = ModuleReport {
                        module,
                        findings,
                        error,
                    };
                    let _ = on_event.send(HealthEvent::Result {
                        report: report.clone(),
                    });
                    reports
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push(report);
                });
            }
        });
        let mut list = reports.into_inner().unwrap_or_else(|p| p.into_inner());
        list.sort_by_key(|r| MODULES.iter().position(|m| *m == r.module));
        list
    })
    .await
    .map_err(|e| e.to_string())
}
/// The findings whose program was closed since the scan, or opened again, as they stand now. Asked every few seconds
/// while the page shows such a finding; costs one look at what runs.
#[tauri::command(async)]
pub fn cleaner_health_recheck() -> Vec<Finding> {
    // A scan or a change replaces the findings itself.
    if OPERATION.try_lock().is_err() {
        return Vec::new();
    }
    let Some(running) = crate::cleaner::targets::running_programs() else { return Vec::new() };
    let mut store = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    store.values_mut().filter_map(|(finding, target)| look_again(finding, target, &running)).collect()
}
/// The finding, if its program was closed or opened since it was last looked at.
fn look_again(finding: &mut Finding, target: &Target, running: &std::collections::HashSet<String>) -> Option<Finding> {
    let (exe, name) = program_of(finding.module, target)?;
    let now = running.contains(&exe.to_lowercase()).then(|| Blocked::program(name));
    (finding.blocked != now).then(|| {
        finding.blocked = now;
        finding.clone()
    })
}
/// Does `action` to the findings `ids` of the last scan. `close_programs`: the ones the user agreed to close, by name;
/// no other is touched, also one that was opened since the question.
#[tauri::command]
pub async fn cleaner_health_apply_batch(
    items: Vec<BatchItem>,
    automatic: Option<bool>,
    close_programs: Vec<String>,
    on_event: Channel<BatchProgress>,
) -> Result<Vec<ApplyResult>, String> {
    apply_batch(items, automatic.unwrap_or(false), &close_programs, Some(on_event)).await
}
async fn apply_batch(
    items: Vec<BatchItem>,
    automatic: bool,
    close_programs: &[String],
    on_event: Option<Channel<BatchProgress>>,
) -> Result<Vec<ApplyResult>, String> {
    let _operation = OPERATION
        .try_lock()
        .map_err(|_| "Software Health is busy. Wait for the current operation.".to_string())?;
    if items.len() > 10_000 {
        return Err("Too many selected items. Scan again.".into());
    }
    // Snapshot every target before any change. Inputs only contain scan IDs.
    let mut items: Vec<_> = {
        let store = FOUND.lock().unwrap_or_else(|p| p.into_inner());
        items
            .into_iter()
            .map(|item| {
                let found = store.get(&item.id).cloned();
                (item, found)
            })
            .collect()
    };
    validate_batch(&items)?;
    // Cover parents before their children so overlapping folder selections never skip an unprocessed part of a parent directory.
    items.sort_by_key(|(request, found)| {
        found.as_ref().map_or(usize::MAX, |(_, target)| {
            action_claims(target, &request.action)
                .iter()
                .filter(|claim| claim.starts_with("path:"))
                .map(|claim| claim.matches('\\').count())
                .min()
                .unwrap_or(usize::MAX)
        })
    });
    let total = items.len();
    let elevated = crate::elevated_pipe::is_elevated(std::process::id());
    let mut covered: HashMap<String, ApplyResult> = HashMap::new();
    // The programs that did not close: asked once, not once for each of their items.
    let mut open: HashMap<&'static str, Outcome> = HashMap::new();
    let mut results = Vec::new();
    let say = |done: usize, current: String| {
        if let Some(channel) = &on_event {
            let _ = channel.send(BatchProgress { done, total, current });
        }
    };
    for (index, (request, item)) in items.into_iter().enumerate() {
        let BatchItem { id, action } = request;
        say(index, item.as_ref().map_or_else(|| "Unavailable item".into(), |(f, _)| f.title.clone()));
        let Some((finding, target)) = item else {
            results.push(ApplyResult::of(id, None, Outcome::Failed("Scan again: this item is no longer listed.".into())));
            continue;
        };
        // Scan & clean leaves the choice to this backend: each finding is
        // cleaned with its own action, or kept with the reason.
        let action = if automatic {
            match automatic_choice(&finding, &target) {
                Ok(chosen) if action == "auto" || action == chosen => chosen.to_string(),
                Ok(_) => {
                    results.push(ApplyResult::of(id, Some(&finding), Outcome::Kept("Choose this item in the list to apply a different action.".into())));
                    continue;
                }
                Err(reason) => {
                    results.push(ApplyResult::of(id, Some(&finding), Outcome::Kept(reason)));
                    continue;
                }
            }
        } else {
            action
        };
        if !finding.actions.contains(&action.as_str()) {
            results.push(ApplyResult::of(id, Some(&finding), Outcome::Failed(format!("\"{action}\" is not offered for this item."))));
            continue;
        }
        let claims = action_claims(&target, &action);
        let target = if action != "open" {
            let earlier = covered
                .iter()
                .filter(|(old, _)| claims.iter().any(|claim| overlaps(claim, old)))
                .map(|(_, result)| result)
                .find(|result| !result.ok);
            if let Some(earlier) = earlier {
                let message = earlier.message.clone().unwrap_or_default();
                let outcome = if earlier.status == "kept" { Outcome::Kept(message) } else { Outcome::Failed(message) };
                results.push(ApplyResult::of(id, Some(&finding), outcome));
                continue;
            }
            let seen = covered.keys().cloned().collect();
            let Some(remaining) = uncovered_target(&target, &action, &seen) else {
                let mut result = ApplyResult::of(id, Some(&finding), Outcome::Cleaned);
                result.message = Some("Already covered by another selected item.".into());
                results.push(result);
                continue;
            };
            remaining
        } else {
            target
        };
        let claims = action_claims(&target, &action);
        // Its program goes first: Windows does not move files that are in use, and a browser writes its settings over ours.
        let program = program_of(finding.module, &target).filter(|(exe, _)| !automatic && crate::processes::runs(exe));
        let outcome = match program {
            Some((exe, _)) if open.contains_key(exe) => open[exe].clone(),
            Some((exe, name)) => {
                let closed = if close_programs.iter().any(|agreed| agreed == name) {
                    say(index, format!("Closing {name}…"));
                    let used = target.clone();
                    blocking(move || {
                        crate::closing::close(exe, name)?;
                        // Its helpers go a moment later, and hold its files until then.
                        if let Target::Paths(paths) = &used {
                            paths.iter().for_each(|path| crate::closing::wait_for(path));
                        }
                        Ok(())
                    })
                    .await
                    .and_then(|closed| closed)
                } else {
                    Err(Blocked::program(name).reason())
                };
                match closed {
                    Ok(()) => {
                        say(index, finding.title.clone());
                        apply_one(&finding, &target, &action, automatic, elevated).await
                    }
                    Err(reason) => {
                        let outcome = Outcome::Blocked(Blocked::program(name), reason);
                        open.insert(exe, outcome.clone());
                        outcome
                    }
                }
            }
            None => apply_one(&finding, &target, &action, automatic, elevated).await,
        };
        let changed = settle(&id, &target, &action, &outcome);
        let mut result = ApplyResult::of(id, Some(&finding), outcome);
        for claim in claims {
            covered.insert(claim, result.clone());
        }
        result.changed = changed;
        results.push(result);
    }
    say(total, String::new());
    Ok(results)
}
/// The way back of a switch: what it offers once `action` was done, and whether it is on then.
fn switched(action: &str) -> Option<(&'static str, bool)> {
    Some(match action {
        "disable" => ("enable", false),
        "enable" => ("disable", true),
        "revoke" => ("allow", false),
        "allow" => ("revoke", true),
        "mute" => ("unmute", false),
        "unmute" => ("mute", true),
        _ => return None,
    })
}
/// Brings the findings kept here up to date with what was just done, and returns the ones that stay but are different:
/// the page needs no new scan for it.
fn settle(id: &str, target: &Target, action: &str, outcome: &Outcome) -> Vec<Finding> {
    let mut store = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    match outcome {
        Outcome::Cleaned | Outcome::AlreadyGone => match switched(action) {
            Some((back, on)) => {
                // The same start-up entry can stand in two categories.
                let same = target_identity(target);
                store
                    .values_mut()
                    .filter(|(finding, other)| finding.enabled.is_some() && target_identity(other) == same)
                    .map(|(finding, _)| {
                        finding.enabled = Some(on);
                        finding.actions = vec![back];
                        finding.clone()
                    })
                    .collect()
            }
            None => {
                if action != "open" {
                    store.remove(id);
                }
                Vec::new()
            }
        },
        Outcome::Blocked(blocked, _) => store
            .get_mut(id)
            .map(|(finding, _)| {
                finding.blocked = Some(blocked.clone());
                finding.clone()
            })
            .into_iter()
            .collect(),
        Outcome::Kept(_) | Outcome::Failed(_) => Vec::new(),
    }
}
/// What Scan & clean does with a finding on its own: the action, or why the
/// finding stays. Only items with positive evidence of what they are and
/// whose owner is gone qualify: recommended folders and files the Recycle Bin
/// takes back, and a known app's leftovers whose proof held at the scan
/// (`Proof`, checked again right before the change).
fn automatic_choice(finding: &Finding, target: &Target) -> Result<&'static str, String> {
    const NO_EVIDENCE: &str = "MYLE found this item but has no evidence strong enough to remove it on its own. Review it in the list.";
    let review = || finding.review_reason.clone().unwrap_or_else(|| NO_EVIDENCE.into());
    if let Some(blocked) = finding.blocked.as_ref().filter(|_| finding.recommended) {
        return Err(blocked.reason());
    }
    match target {
        Target::Paths(_) if matches!(finding.module, "leftovers" | "redundant" | "installers") => {
            if finding.flags.iter().any(|flag| flag == "Downloads") {
                return Err("Installers in your Downloads folder stay: you may still want them. Choose one in the list to remove it.".into());
            }
            if finding.recommended && finding.actions.contains(&"recycle") {
                Ok("recycle")
            } else {
                Err(review())
            }
        }
        Target::AppLeftover { .. } => finding.cleanup_action.filter(|_| finding.recommended).ok_or_else(review),
        Target::UninstallKey { .. } => Err(finding.review_reason.clone().unwrap_or_else(|| {
            "A broken entry in Windows' list of installed apps is removed only when you choose it: it may be the last record of what was installed.".into()
        })),
        _ => Err(review()),
    }
}
type ScannedRequest = (BatchItem, Option<(Finding, Target)>);
fn validate_batch(items: &[ScannedRequest]) -> Result<(), String> {
    let mut actions = HashMap::new();
    for (request, found) in items {
        let Some((finding, target)) = found else {
            continue;
        };
        if !finding.actions.contains(&request.action.as_str()) {
            continue;
        }
        if let Some(previous) = actions.insert(target_identity(target), &request.action)
            && previous != &request.action
        {
            return Err(
                "The same item has different actions selected. Choose one action and review again."
                    .into(),
            );
        }
    }
    Ok(())
}
fn action_claims(target: &Target, action: &str) -> Vec<String> {
    let mut claims = target_claims(target);
    if action == "forceClean"
        && let Target::UninstallKey { dirs, .. } = target
    {
        claims.extend(target_claims(&Target::Paths(dirs.clone())));
    }
    claims
}
fn overlaps(a: &str, b: &str) -> bool {
    a == b
        || a.starts_with("path:")
            && b.starts_with("path:")
            && (a.starts_with(&format!("{b}\\")) || b.starts_with(&format!("{a}\\")))
}
fn uncovered_target(
    target: &Target,
    action: &str,
    seen: &std::collections::HashSet<String>,
) -> Option<Target> {
    let uncovered_paths = |paths: &[PathBuf]| {
        paths
            .iter()
            .filter(|path| {
                !target_claims(&Target::Paths(vec![(*path).clone()]))
                    .iter()
                    .any(|claim| {
                        seen.iter()
                            .any(|old| claim == old || claim.starts_with(&format!("{old}\\")))
                    })
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    match target {
        Target::Paths(paths) => {
            let paths = uncovered_paths(paths);
            (!paths.is_empty()).then_some(Target::Paths(paths))
        }
        Target::UninstallKey { hive, path, dirs } if action == "forceClean" => {
            if seen.contains(&target_identity(target)) {
                return None;
            }
            Some(Target::UninstallKey {
                hive,
                path: path.clone(),
                dirs: uncovered_paths(dirs),
            })
        }
        _ => (!seen.contains(&target_identity(target))).then(|| target.clone()),
    }
}
#[cfg(test)]
fn claim_keys(claims: &[String], seen: &mut std::collections::HashSet<String>) -> bool {
    if claims
        .iter()
        .any(|claim| seen.iter().any(|old| overlaps(claim, old)))
    {
        return false;
    }
    seen.extend(claims.iter().cloned());
    true
}
#[tauri::command(async)]
pub fn cleaner_health_restore_list() -> Result<Vec<RestoreEntry>, String> {
    read_journal()
}
/// Puts back what a restore entry changed, and drops it from the list.
#[tauri::command]
pub async fn cleaner_health_restore(id: String) -> Result<(), String> {
    let _operation = OPERATION
        .try_lock()
        .map_err(|_| "Software Health is busy. Wait for the current operation.".to_string())?;
    let list = read_journal()?;
    let entry = list
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .ok_or("No such change on the restore list.")?;
    undo(&entry.undo).await?;
    let rest: Vec<RestoreEntry> = list.into_iter().filter(|e| e.id != id).collect();
    write_journal(&rest)
}
/// Whether `path` is a full path on one of this PC's drives (`C:\…`, also
/// as `\\?\C:\…`): never a network share, a device or a relative path.
fn on_a_drive(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}
/// Opens a file or folder in Windows File Explorer.
#[tauri::command(async)]
pub fn cleaner_health_reveal(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    // Before anything touches it: a network path would make Windows connect to (and sign in at) whatever server the page names.
    if !on_a_drive(&target) {
        return Err("Only a file or folder on this PC can be shown.".into());
    }
    if !target.exists() {
        return Err(format!("The path does not exist on disk: {path}"));
    }
    if target.is_file() {
        if tauri_plugin_opener::reveal_item_in_dir(&target).is_ok() {
            return Ok(());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new(crate::apps::process::explorer())
                .raw_arg(format!("/select,\"{path}\""))
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Explorer did not start: {e}"))
        }
        #[cfg(not(windows))]
        {
            tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
        }
    } else {
        if tauri_plugin_opener::open_path(&path, None::<&str>).is_ok() {
            return Ok(());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new(crate::apps::process::explorer())
                .raw_arg(format!("\"{path}\""))
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Explorer did not start: {e}"))
        }
        #[cfg(not(windows))]
        {
            tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
        }
    }
}
// ─── Changes ───────────────────────────────────────────────────────────────
fn writable(hive: &str, path: &str) -> Result<winreg::RegKey, String> {
    sys::root(hive)
        .create_subkey_with_flags(path, KEY_ALL_ACCESS | KEY_WOW64_64KEY)
        .map(|(key, _)| key)
        .map_err(|e| denied(hive, e))
}
fn denied(hive: &str, error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::PermissionDenied && hive == "HKLM" {
        ADMIN_ONLY.into()
    } else {
        error.to_string()
    }
}
/// Before a browser file is edited: the browser must be closed.
fn closed(exe: &str) -> Result<(), String> {
    if sys::running(exe) {
        Err(format!("Close {} first: it writes over its settings while it is open.", scans::browser_name(exe)))
    } else {
        Ok(())
    }
}
/// Moves `paths` to the Recycle Bin on a thread of its own (the shell wants
/// COM there), then records only what actually went, so the restore list
/// never offers an item that was refused and is still in place.
async fn recycle_and_remember(
    module: &'static str,
    title: &str,
    paths: Vec<PathBuf>,
    rule: Option<&'static str>,
) -> Result<(), String> {
    let (moved, result) = tauri::async_runtime::spawn_blocking(move || sys::recycle(&paths, rule))
        .await
        .map_err(|e| e.to_string())?;
    if !moved.is_empty() {
        remember(
            module,
            title,
            Undo::Recycled {
                paths: moved.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            },
        )?;
    }
    result
}
/// What was done, for the history: "Zoom, camera (blocked)".
fn in_words(finding: &Finding, action: &str) -> String {
    let done = match action {
        "disable" => "turned off",
        "enable" => "turned on",
        "allow" => "allowed",
        "mute" => "muted",
        "unmute" => "unmuted",
        "manual" => "only when needed",
        _ => "blocked",
    };
    match (finding.module, finding.flags.first()) {
        ("permissions", Some(what)) => format!("{}, {} ({done})", finding.title, what.to_lowercase()),
        _ => format!("{} ({done})", finding.title),
    }
}
/// Runs a Windows tool (reg.exe, schtasks.exe) on a blocking thread: each
/// takes up to seconds, and the async workers stay free for the app.
async fn run_tool(program: &str, args: &[&str]) -> Result<String, String> {
    let program = crate::apps::process::system32_str(program);
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    tauri::async_runtime::spawn_blocking(move || {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        sys::run(&program, &args)
    })
    .await
    .map_err(|e| e.to_string())?
}
/// What a failed move to the Recycle Bin means for the person: an item that
/// changed at the last moment or needs administrator rights stays on purpose.
fn recycle_outcome(result: Result<(), String>) -> Outcome {
    use crate::disk_analyzer::delete::{ADMIN, CHANGED, GONE};
    match result {
        Ok(()) => Outcome::Cleaned,
        // The last check before the move (`sys::recycle`) refused it.
        Err(message) if message.contains("0x80004004") || message.ends_with(CHANGED) => {
            Outcome::Kept("It changed right before it was moved, so it stays. Scan again to check it.".into())
        }
        Err(message) if message.ends_with(GONE) => Outcome::AlreadyGone,
        Err(message) if message.ends_with(ADMIN) => Blocked::Admin.into(),
        Err(message) => Outcome::Failed(message),
    }
}
/// Moves `paths` to the Recycle Bin; one that a program holds open says which program.
async fn move_to_bin(module: &'static str, title: &str, paths: Vec<PathBuf>, rule: Option<&'static str>) -> Outcome {
    let result = recycle_and_remember(module, title, paths.clone(), rule).await;
    if result.as_ref().is_err_and(|message| message.ends_with(crate::disk_analyzer::delete::IN_USE)) {
        let holders = blocking(move || {
            let mut names: Vec<String> = paths.iter().flat_map(|path| crate::closing::holders(path)).collect();
            names.dedup();
            names
        });
        return Outcome::Failed(in_use(&holders.await.unwrap_or_default()));
    }
    recycle_outcome(result)
}
/// Who to close, in a sentence.
fn in_use(names: &[String]) -> String {
    match names {
        [] => "A program has something in it open. Close that program, then try again.".into(),
        [one] => format!("{one} has something in it open. Close it, then try again."),
        [rest @ .., last] => format!("{} and {last} have something in it open. Close them, then try again.", rest.join(", ")),
    }
}
/// The items of `paths` still there; `Err` when one cannot be checked.
fn present_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut present = Vec::new();
    for path in paths {
        match std::fs::symlink_metadata(path) {
            Ok(_) => present.push(path.clone()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", path.display())),
        }
    }
    Ok(present)
}
async fn blocking<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(task).await.map_err(|e| e.to_string())
}
async fn apply_one(
    finding: &Finding,
    target: &Target,
    action: &str,
    automatic: bool,
    elevated: bool,
) -> Outcome {
    let module = finding.module;
    let title = &finding.title;
    match (target, action) {
        (Target::Paths(paths), "recycle") => {
            let present = match present_paths(paths) {
                Ok(present) if present.is_empty() => return Outcome::AlreadyGone,
                Ok(present) => present,
                Err(error) => return Outcome::Failed(error),
            };
            // Scan & clean checks each item as it is now: a reason to keep it
            // (the app runs again, the folder is no longer empty) keeps it.
            if automatic {
                for path in &present {
                    if let Err(reason) = scans::recycle_check(module, path) {
                        return Outcome::Kept(reason);
                    }
                }
            }
            move_to_bin(module, title, present, automatic.then_some(module)).await
        }
        (Target::UninstallKey { hive, path, dirs }, "deleteKey" | "forceClean") => {
            let (entry_hive, entry_path) = (*hive, path.clone());
            match blocking(move || scans::entry_now(entry_hive, &entry_path)).await {
                Ok(Ok(scans::EntryNow::Broken)) => {}
                Ok(Ok(scans::EntryNow::Gone)) => return Outcome::AlreadyGone,
                Ok(Ok(scans::EntryNow::Back(reason))) => return Outcome::Kept(reason),
                Ok(Err(error)) | Err(error) => return Outcome::Failed(error),
            }
            let key = KeyRef { hive, path: path.clone() };
            let file = match health_dir() {
                Ok(dir) => dir.join("backups").join(format!("{}-{}-{}.reg", sys::norm(title), now_ms(), uuid::Uuid::new_v4().simple())),
                Err(error) => return Outcome::Failed(error),
            };
            {
                let (keys, file) = (vec![key.clone()], file.clone());
                match blocking(move || backup_keys(&keys, &file)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) | Err(error) => return Outcome::Failed(error),
                }
            }
            // Persist the backup before any removal, including a partially completed force-clean. A failed journal write leaves data intact.
            if let Err(error) = remember(module, title, Undo::RegImport { file: file.to_string_lossy().into_owned() }) {
                return Outcome::Failed(error);
            }
            if action == "forceClean" {
                let present: Vec<PathBuf> = dirs.iter().filter(|d| d.is_dir()).cloned().collect();
                if !present.is_empty() {
                    match move_to_bin(module, &format!("{title}: folders"), present, None).await {
                        Outcome::Cleaned | Outcome::AlreadyGone => {}
                        stays => return stays,
                    }
                }
            }
            delete_key(&key).map_err(|error| denied(hive, error)).into()
        }
        (Target::AppLeftover { keys, folders, proof, prune }, "deleteKey" | "recycle") => {
            clean_app_leftover(finding, keys, folders, proof, prune.as_ref(), elevated).await
        }
        _ => apply_change(finding, target, action).await.into(),
    }
}
/// A known app's leftover (`Target::AppLeftover`): what is still there is
/// checked against its proof, then each Registry key is backed up (the backup
/// read back and on the restore list) before it goes, and folders go to the
/// Recycle Bin.
async fn clean_app_leftover(
    finding: &Finding,
    keys: &[KeyRef],
    folders: &[PathBuf],
    proof: &Proof,
    prune: Option<&KeyRef>,
    elevated: bool,
) -> Outcome {
    let (keys, folders, proof) = (keys.to_vec(), folders.to_vec(), proof.clone());
    let checked = blocking(move || -> Result<(Vec<KeyRef>, Vec<PathBuf>), Outcome> {
        let mut present = Vec::new();
        for key in keys {
            match key.present() {
                Ok(true) => present.push(key),
                Ok(false) => {}
                Err(error) => return Err(Outcome::Failed(format!("MYLE could not read {}: {error}", key.shown()))),
            }
        }
        let folders = present_paths(&folders).map_err(Outcome::Failed)?;
        if present.is_empty() && folders.is_empty() {
            return Err(Outcome::AlreadyGone);
        }
        proof.verify(&present).map_err(Outcome::Kept)?;
        Ok((present, folders))
    })
    .await;
    let (keys, folders) = match checked {
        Ok(Ok(found)) => found,
        Ok(Err(outcome)) => return outcome,
        Err(error) => return Outcome::Failed(error),
    };
    if !elevated && keys.iter().any(|key| key.hive == "HKLM") {
        return Blocked::Admin.into();
    }
    if !keys.is_empty() {
        let outcome = remove_keys(finding.module, &finding.title, keys, prune.cloned()).await;
        if outcome != Outcome::Cleaned {
            return outcome;
        }
    }
    if !folders.is_empty() {
        return move_to_bin(finding.module, &finding.title, folders, Some("owned")).await;
    }
    Outcome::Cleaned
}
/// Backs up and removes `keys`, one backup file per hive, each on the restore
/// list before its first key goes.
async fn remove_keys(module: &'static str, title: &str, keys: Vec<KeyRef>, prune: Option<KeyRef>) -> Outcome {
    // Rights first: a key this account may not remove gets no backup and stays.
    for key in &keys {
        if let Err(error) = key_parent(key, true) {
            return if error.kind() == std::io::ErrorKind::PermissionDenied {
                Blocked::Admin.into()
            } else {
                Outcome::Failed(format!("MYLE could not open {}: {error}", key.shown()))
            };
        }
    }
    let dir = match health_dir() {
        Ok(dir) => dir.join("backups"),
        Err(error) => return Outcome::Failed(error),
    };
    let stamp = format!("{}-{}", now_ms(), uuid::Uuid::new_v4().simple());
    for hive in ["HKCU", "HKLM"] {
        let group: Vec<KeyRef> = keys.iter().filter(|key| key.hive == hive).cloned().collect();
        if group.is_empty() {
            continue;
        }
        let file = dir.join(format!("{}-{}-{stamp}.reg", sys::norm(title), hive.to_lowercase()));
        {
            let (group, file) = (group.clone(), file.clone());
            match blocking(move || backup_keys(&group, &file)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) | Err(error) => return Outcome::Failed(error),
            }
        }
        if let Err(error) = remember(module, title, Undo::RegImport { file: file.to_string_lossy().into_owned() }) {
            return Outcome::Failed(error);
        }
        for (removed, key) in group.iter().enumerate() {
            if let Err(error) = delete_key(key) {
                return Outcome::Failed(format!(
                    "{removed} of {} Registry keys were removed, then Windows refused {}: {error}. Their backup is on the restore list.",
                    group.len(),
                    key.shown()
                ));
            }
        }
    }
    if let Some(parent) = prune {
        prune_if_empty(&parent);
    }
    Outcome::Cleaned
}
/// The key's parent, opened to change it (`write`) or to read it.
fn key_parent(key: &KeyRef, write: bool) -> std::io::Result<winreg::RegKey> {
    let (parent, _) = key
        .path
        .rsplit_once('\\')
        .ok_or_else(|| std::io::Error::other("A Registry hive itself is never removed."))?;
    let access = if write { KEY_ALL_ACCESS } else { winreg::enums::KEY_READ };
    sys::root(key.hive).open_subkey_with_flags(parent, access | KEY_WOW64_64KEY)
}
/// Removes one physical key and its tree; one that is already gone counts.
fn delete_key(key: &KeyRef) -> std::io::Result<()> {
    let leaf = key.path.rsplit('\\').next().unwrap_or_default();
    match key_parent(key, true)?.delete_subkey_all(leaf) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
/// Removes an app's parent key once nothing is left in it.
fn prune_if_empty(parent: &KeyRef) {
    if let Ok(open) = parent.open(winreg::enums::KEY_READ)
        && open.query_info().is_ok_and(|info| info.sub_keys == 0 && info.values == 0)
    {
        drop(open);
        let _ = delete_key(parent);
    }
}
/// A `.reg` file as text (`reg export` writes UTF-16 with a byte order mark).
fn read_reg_file(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("The backup could not be read: {e}"))?;
    Ok(match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(wide) => String::from_utf16_lossy(&wide.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>()),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    })
}
fn verify_backup(text: &str, keys: &[KeyRef]) -> Result<(), String> {
    let lower = text.to_lowercase();
    match keys.iter().find(|key| !lower.contains(&format!("[{}]", key.reg_name().to_lowercase()))) {
        Some(key) => Err(format!("The backup of {} could not be verified, so nothing was removed.", key.shown())),
        None => Ok(()),
    }
}
/// Exports `keys` (one hive) into one `.reg` file and reads it back: every
/// key must be in it before anything is removed. `reg import` puts each key
/// back where it was, a 32-bit one under its `WOW6432Node` path.
fn backup_keys(keys: &[KeyRef], file: &Path) -> Result<(), String> {
    let mut text = String::from("Windows Registry Editor Version 5.00\r\n");
    for (index, key) in keys.iter().enumerate() {
        let part = file.with_extension(format!("part{index}.reg"));
        let exported = sys::export_key(key.hive, &key.path, &part).and_then(|()| read_reg_file(&part));
        let _ = std::fs::remove_file(&part);
        let body = exported?;
        let body = body.trim_start_matches('\u{feff}');
        text.push_str(body.split_once('\n').map_or("", |(_, rest)| rest));
        if !text.ends_with("\r\n") {
            text.push_str("\r\n");
        }
    }
    verify_backup(&text, keys)?;
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    crate::game_saves::atomic::write(file, &bytes)?;
    verify_backup(&read_reg_file(file)?, keys)
}
async fn apply_change(finding: &Finding, target: &Target, action: &str) -> Result<(), String> {
    let module = finding.module;
    let title = &in_words(finding, action);
    match (target, action) {
        (
            Target::Startup {
                hive,
                approved,
                name,
            },
            "disable" | "enable",
        ) => {
            let key = writable(hive, approved)?;
            let old = key.get_raw_value(name).ok().map(|v| v.bytes.into_owned());
            let mut bytes = vec![
                if action == "disable" { 3u8 } else { 2u8 },
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ];
            if action == "disable" {
                // When it was turned off (FILETIME), as Task Manager writes it.
                let ft = (now_ms() as u64 / 1000 + 11_644_473_600) * 10_000_000;
                bytes[4..12].copy_from_slice(&ft.to_le_bytes());
            }
            remember(
                module,
                title,
                Undo::Binary {
                    hive: (*hive).into(),
                    path: approved.clone(),
                    name: name.clone(),
                    old,
                },
            )?;
            key.set_raw_value(
                name,
                &RegValue {
                    bytes: bytes.into(),
                    vtype: RegType::REG_BINARY,
                },
            )
            .map_err(|e| denied(hive, e))
        }
        (Target::Service { name, start }, "manual") => {
            remember(
                module,
                title,
                Undo::Service {
                    name: name.clone(),
                    start: *start,
                },
            )?;
            set_service_start(name, "demand").await
        }
        (Target::Consent { path }, "revoke" | "allow") => {
            let key = writable("HKCU", path)?;
            let old = sys::string(&key, "Value");
            remember(
                module,
                title,
                Undo::Text {
                    hive: "HKCU".into(),
                    path: path.clone(),
                    name: "Value".into(),
                    old,
                },
            )?;
            key.set_value("Value", &if action == "revoke" { "Deny" } else { "Allow" })
                .map_err(|e| e.to_string())
        }
        (Target::Background { path }, "revoke" | "allow") => {
            let names = vec!["Disabled".to_string(), "DisabledByUser".to_string()];
            set_dwords(
                module,
                title,
                "HKCU",
                path,
                &names,
                if action == "revoke" { 1 } else { 0 },
            )
        }
        (Target::Notify { path }, "mute" | "unmute") => {
            let names = vec!["Enabled".to_string()];
            set_dwords(
                module,
                title,
                "HKCU",
                path,
                &names,
                if action == "mute" { 0 } else { 1 },
            )
        }
        (Target::ChromeSite { exe, prefs, key }, "block") => {
            closed(exe)?;
            let text = std::fs::read_to_string(prefs).map_err(|e| e.to_string())?;
            let mut json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let site = json
                .pointer_mut("/profile/content_settings/exceptions/notifications")
                .and_then(|n| n.get_mut(key))
                .ok_or("The site is no longer in the browser's settings.")?;
            let old = site
                .get("setting")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            site["setting"] = serde_json::json!(2);
            remember(
                module,
                title,
                Undo::ChromeSite {
                    exe: (*exe).into(),
                    prefs: prefs.to_string_lossy().into_owned(),
                    key: key.clone(),
                    old,
                },
            )?;
            crate::game_saves::atomic::write(
                prefs,
                &serde_json::to_vec(&json).map_err(|e| e.to_string())?,
            )
        }
        (Target::FirefoxNotify { exe, user_js }, "block") => {
            closed(exe)?;
            // Firefox's own settings file: written over only once it was read, or when there is none.
            let old = match std::fs::read_to_string(user_js) {
                Ok(text) => Some(text),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(format!("Firefox's settings could not be read, so nothing was changed: {error}")),
            };
            let mut text = old.clone().unwrap_or_default();
            if !text.ends_with('\n') && !text.is_empty() {
                text.push('\n');
            }
            text.push_str("user_pref(\"permissions.default.desktop-notification\", 2); // MYLE: block new notification requests\n");
            remember(
                module,
                title,
                Undo::UserJs {
                    exe: (*exe).into(),
                    path: user_js.to_string_lossy().into_owned(),
                    old,
                },
            )?;
            crate::game_saves::atomic::write(user_js, text.as_bytes())
        }
        (Target::Open { exe, url }, "open") => std::process::Command::new(exe)
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not open {exe}: {e}")),
        (Target::Task { name }, "disable") => {
            remember(
                module,
                title,
                Undo::Task { name: name.clone() },
            )?;
            run_tool("schtasks.exe", &["/Change", "/TN", name, "/Disable"])
                .await
                .map(|_| ())
                .map_err(|e| task_error(&e))
        }
        (Target::Task { name }, "enable") => {
            run_tool("schtasks.exe", &["/Change", "/TN", name, "/Enable"])
                .await
                .map(|_| ())
                .map_err(|e| task_error(&e))
        }
        _ => Err("Not offered for this item.".into()),
    }
}
fn task_error(error: &str) -> String {
    if error.to_lowercase().contains("denied") {
        ADMIN_ONLY.into()
    } else {
        error.to_string()
    }
}
fn set_dwords(
    module: &str,
    title: &str,
    hive: &str,
    path: &str,
    names: &[String],
    value: u32,
) -> Result<(), String> {
    let key = writable(hive, path)?;
    let old: Vec<Option<u32>> = names.iter().map(|n| sys::dword(&key, n)).collect();
    remember(
        module,
        title,
        Undo::Dword {
            hive: hive.into(),
            path: path.into(),
            names: names.to_vec(),
            old,
        },
    )?;
    for name in names {
        key.set_value(name, &value).map_err(|e| denied(hive, e))?;
    }
    Ok(())
}
/// `sc config <name> start= <kind>` through a UAC prompt.
async fn set_service_start(name: &str, kind: &str) -> Result<(), String> {
    let args = vec![
        "config".to_string(),
        name.to_string(),
        "start=".to_string(),
        kind.to_string(),
    ];
    let code = crate::apps::process::run_elevated(&crate::apps::process::system32_str("sc.exe"), &args, true).await?;
    match code {
        0 => Ok(()),
        1223 => Err("The administrator prompt was declined.".into()),
        other => Err(format!("sc.exe ended with {other}.")),
    }
}
async fn undo(undo: &Undo) -> Result<(), String> {
    match undo {
        Undo::RegImport { file } => {
            // HKCU imports work as is; HKLM ones need the administrator prompt.
            if run_tool("reg.exe", &["import", file, "/reg:64"]).await.is_ok() {
                return Ok(());
            }
            let args = ["import".to_string(), file.clone(), "/reg:64".to_string()];
            match crate::apps::process::run_elevated(&crate::apps::process::system32_str("reg.exe"), &args, true).await? {
                0 => Ok(()),
                code => Err(format!("reg import ended with {code}.")),
            }
        }
        Undo::Binary {
            hive,
            path,
            name,
            old,
        } => {
            let key = writable(hive, path)?;
            match old {
                Some(bytes) => key.set_raw_value(
                    name,
                    &RegValue {
                        bytes: bytes.clone().into(),
                        vtype: RegType::REG_BINARY,
                    },
                ),
                None => key.delete_value(name),
            }
            .map_err(|e| denied(hive, e))
        }
        Undo::Text {
            hive,
            path,
            name,
            old,
        } => {
            let key = writable(hive, path)?;
            match old {
                Some(text) => key.set_value(name, text),
                None => key.delete_value(name),
            }
            .map_err(|e| denied(hive, e))
        }
        Undo::Dword {
            hive,
            path,
            names,
            old,
        } => {
            let key = writable(hive, path)?;
            for (name, value) in names.iter().zip(old) {
                match value {
                    Some(v) => key.set_value(name, v),
                    None => key.delete_value(name).or(Ok(())),
                }
                .map_err(|e| denied(hive, e))?;
            }
            Ok(())
        }
        Undo::Service { name, start } => {
            let kind = match start {
                2 => "auto",
                3 => "demand",
                4 => "disabled",
                _ => "auto",
            };
            set_service_start(name, kind).await
        }
        Undo::ChromeSite {
            exe,
            prefs,
            key,
            old,
        } => {
            closed(exe)?;
            let text = std::fs::read_to_string(prefs).map_err(|e| e.to_string())?;
            let mut json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            if let Some(site) = json
                .pointer_mut("/profile/content_settings/exceptions/notifications")
                .and_then(|n| n.get_mut(key))
            {
                site["setting"] = old.clone();
            }
            // Written whole or not at all, as applying it is: a half-written Preferences resets the browser profile.
            crate::game_saves::atomic::write(Path::new(prefs), &serde_json::to_vec(&json).map_err(|e| e.to_string())?)
        }
        Undo::UserJs { exe, path, old } => {
            closed(exe)?;
            match old {
                Some(text) => crate::game_saves::atomic::write(Path::new(path), text.as_bytes()),
                None => std::fs::remove_file(path).map_err(|e| e.to_string()),
            }
        }
        Undo::Task { name } => run_tool("schtasks.exe", &["/Change", "/TN", name, "/Enable"])
            .await
            .map(|_| ())
            .map_err(|e| task_error(&e)),
        Undo::Recycled { .. } => Err(
            "These files are in the Recycle Bin: restore them from there (right-click, Restore)."
                .into(),
        ),
    }
}
#[cfg(test)]
mod reveal_tests {
    use super::on_a_drive;
    use std::path::Path;
    #[test]
    fn only_paths_on_this_pcs_drives_are_shown() {
        assert!(on_a_drive(Path::new(r"C:\Users\Ann\AppData\Local\Old App")));
        assert!(on_a_drive(Path::new(r"\\?\D:\Games\x.log")));
        for refused in [r"\\server\share\x", r"\\?\UNC\server\share", r"\\.\PhysicalDrive0", r"relative\x", r"C:x", "//server/share"] {
            assert!(!on_a_drive(Path::new(refused)), "{refused}");
        }
    }
}
#[cfg(test)]
mod blocked_tests {
    use super::*;
    fn keep(finding: &Finding, target: &Target) {
        FOUND.lock().unwrap().insert(finding.id.clone(), (finding.clone(), target.clone()));
    }
    fn kept(id: &str) -> Option<Finding> {
        FOUND.lock().unwrap().get(id).map(|(finding, _)| finding.clone())
    }
    /// A start-up entry as two scans find it.
    fn start_up(module: &'static str) -> (Finding, Target) {
        let mut finding = scans::finding(module, "Fixture");
        finding.enabled = Some(true);
        finding.actions = vec!["disable"];
        let target = Target::Startup { hive: "HKCU", approved: "Software\\Fixture".into(), name: "health-settle".into() };
        prepare_finding(&mut finding, &target);
        (finding, target)
    }
    #[test]
    fn a_switch_turns_over_wherever_it_is_listed_and_needs_no_new_scan() {
        let [(first, target), (second, _)] = ["hibernation", "suspicious"].map(start_up);
        assert_ne!(first.id, second.id);
        keep(&first, &target);
        keep(&second, &target);
        let changed = settle(&first.id, &target, "disable", &Outcome::Cleaned);
        assert_eq!(changed.len(), 2);
        assert!(changed.iter().all(|finding| finding.enabled == Some(false) && finding.actions == ["enable"]));
        assert!(settle(&second.id, &target, "enable", &Outcome::Failed("no".into())).is_empty());
        let back = settle(&second.id, &target, "enable", &Outcome::Cleaned);
        assert!(back.iter().all(|finding| finding.enabled == Some(true) && finding.actions == ["disable"]));
        assert_eq!(kept(&first.id).unwrap().enabled, Some(true));
        // Opened in the browser: nothing about it changed. Cleaned: it is gone from here too.
        assert!(settle(&first.id, &target, "open", &Outcome::Cleaned).is_empty() && kept(&first.id).is_some());
        for id in [&first.id, &second.id] {
            assert!(settle(id, &target, "manual", &Outcome::Cleaned).is_empty() && kept(id).is_none());
        }
    }
    #[test]
    fn a_cache_waits_while_its_program_is_open_and_not_a_moment_longer() {
        let logs = sys::env_dir("APPDATA").unwrap().join(r"discord\logs");
        let target = Target::Paths(vec![logs]);
        let mut finding = scans::finding("redundant", "Discord logs");
        let (open, closed) = (std::collections::HashSet::from(["discord.exe".to_string()]), std::collections::HashSet::new());
        assert!(look_again(&mut finding, &target, &closed).is_none());
        assert_eq!(look_again(&mut finding, &target, &open).unwrap().blocked, Some(Blocked::program("Discord")));
        assert!(look_again(&mut finding, &target, &open).is_none(), "said once");
        assert_eq!(look_again(&mut finding, &target, &closed).unwrap().blocked, None);
        // The same folder as a leftover has no program to wait for.
        finding.module = "leftovers";
        assert!(look_again(&mut finding, &target, &open).is_none());
    }
    #[test]
    fn what_blocks_an_item_reaches_the_page_and_stays_with_it() {
        assert_eq!(serde_json::to_value(Blocked::program("Discord")).unwrap(), serde_json::json!({ "kind": "program", "name": "Discord" }));
        assert_eq!(serde_json::to_value(Blocked::Admin).unwrap(), serde_json::json!({ "kind": "admin" }));
        assert_eq!(Outcome::from(Err::<(), _>(denied("HKLM", std::io::ErrorKind::PermissionDenied.into()))), Blocked::Admin.into());
        assert_eq!(recycle_outcome(Err(format!(r"C:\ProgramData\Old: {}", crate::disk_analyzer::delete::ADMIN))), Blocked::Admin.into());
        let mut finding = scans::finding("leftovers", "Old");
        let target = Target::Paths(vec![PathBuf::from(r"C:\ProgramData\Old health fixture")]);
        prepare_finding(&mut finding, &target);
        keep(&finding, &target);
        let changed = settle(&finding.id, &target, "recycle", &Blocked::Admin.into());
        assert_eq!(changed[0].blocked, Some(Blocked::Admin));
        let result = ApplyResult::of(finding.id.clone(), Some(&finding), Blocked::Admin.into());
        assert_eq!((result.ok, result.status, result.message.as_deref()), (false, "kept", Some(ADMIN_ONLY)));
        FOUND.lock().unwrap().remove(&finding.id);
    }
    #[test]
    fn the_history_says_what_was_done_in_words() {
        let mut finding = scans::finding("permissions", "Zoom");
        finding.flags = vec!["Camera".into()];
        assert_eq!(in_words(&finding, "revoke"), "Zoom, camera (blocked)");
        assert_eq!(in_words(&scans::finding("hibernation", "Steam"), "disable"), "Steam (turned off)");
        assert_eq!(in_words(&scans::finding("notifications", "example.com"), "block"), "example.com (blocked)");
    }
    #[test]
    fn whoever_holds_a_file_is_named() {
        assert_eq!(in_use(&["Notepad".into()]), "Notepad has something in it open. Close it, then try again.");
        assert_eq!(in_use(&["A".into(), "B".into(), "C".into()]), "A, B and C have something in it open. Close them, then try again.");
        assert!(in_use(&[]).starts_with("A program has"));
    }
}
#[cfg(test)]
mod apply_tests {
    use super::*;
    use crate::test_dirs::TestKey;
    use winreg::enums::{KEY_READ, KEY_WOW64_32KEY, KEY_WRITE};

    fn leftover(keys: Vec<KeyRef>, folders: Vec<PathBuf>, keep: Option<&str>) -> (Finding, Target) {
        let mut finding = scans::finding("leftovers", "Fixture leftover");
        finding.app = Some("Fixture".into());
        finding.actions = vec!["deleteKey"];
        finding.recommended = true;
        let target = Target::AppLeftover { keys, folders, proof: Proof::Fixture { keep: keep.map(str::to_owned) }, prune: None };
        prepare_finding(&mut finding, &target);
        (finding, target)
    }

    /// A 32-bit (WOW6432Node) key with a 64-bit twin of the same name.
    fn redirected_fixture() -> (String, KeyRef, [TestKey; 2]) {
        let name = uuid::Uuid::new_v4().braced().to_string();
        let path = format!(r"Software\Classes\Interface\{name}");
        let root = sys::root("HKCU");
        let (wow, _) = root.create_subkey_with_flags(format!(r"{path}\TypeLib"), KEY_WRITE | KEY_WOW64_32KEY).unwrap();
        wow.set_value("", &"32-bit fixture").unwrap();
        let (native, _) = root.create_subkey_with_flags(&path, KEY_WRITE | KEY_WOW64_64KEY).unwrap();
        native.set_value("", &"64-bit twin").unwrap();
        let key = KeyRef { hive: "HKCU", path: format!(r"Software\Classes\WOW6432Node\Interface\{name}") };
        let both = [TestKey::at(path.clone()), TestKey::at(key.path.clone())];
        (path, key, both)
    }

    fn value(path: &str, view: u32) -> Option<String> {
        sys::root("HKCU").open_subkey_with_flags(path, KEY_READ | view).ok().and_then(|key| key.get_value::<String, _>("").ok())
    }

    #[tokio::test]
    async fn a_32_bit_key_is_backed_up_removed_and_restored_in_its_own_view() {
        let (path, key, _both) = redirected_fixture();
        let (finding, target) = leftover(vec![key.clone()], Vec::new(), None);
        let outcome = apply_one(&finding, &target, "deleteKey", true, true).await;
        let removed_32 = key.present().unwrap();
        let twin_after = value(&path, KEY_WOW64_64KEY);
        // This change's entry on the restore list: its backup names this key.
        let wanted = format!("[{}]", key.reg_name().to_lowercase());
        let (entry, backup) = read_journal()
            .unwrap()
            .into_iter()
            .find_map(|entry| match &entry.undo {
                Undo::RegImport { file } => read_reg_file(Path::new(file)).ok().filter(|text| text.to_lowercase().contains(&wanted)).map(|text| (entry.clone(), text)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the backup is not on the restore list; the change ended as {outcome:?}"));
        // Pressing clean again: nothing is left to change.
        let again = apply_one(&finding, &target, "deleteKey", true, true).await;
        undo(&entry.undo).await.unwrap();
        let restored = sys::root("HKCU")
            .open_subkey_with_flags(format!(r"{path}\TypeLib"), KEY_READ | KEY_WOW64_32KEY)
            .and_then(|key| key.get_value::<String, _>(""));
        assert_eq!(outcome, Outcome::Cleaned);
        assert!(!removed_32, "the 32-bit key was removed");
        assert_eq!(twin_after.as_deref(), Some("64-bit twin"), "the 64-bit twin stays");
        assert!(backup.to_lowercase().contains(&format!("[{}]", key.reg_name().to_lowercase())), "{backup}");
        assert_eq!(again, Outcome::AlreadyGone);
        assert_eq!(restored.unwrap(), "32-bit fixture");
    }

    #[tokio::test]
    async fn nothing_changes_when_the_backup_cannot_be_put_on_the_restore_list() {
        let (_path, key, _both) = redirected_fixture();
        let (finding, target) = leftover(vec![key.clone()], Vec::new(), None);
        JOURNAL_FAILS.set(true);
        let interrupted = apply_one(&finding, &target, "deleteKey", true, true).await;
        JOURNAL_FAILS.set(false);
        let still_there = key.present().unwrap();
        assert!(matches!(interrupted, Outcome::Failed(ref message) if message.contains("restore list")), "{interrupted:?}");
        assert!(still_there);
    }

    #[tokio::test]
    async fn a_failed_proof_or_missing_rights_keeps_the_item_with_its_reason() {
        let (_path, key, _both) = redirected_fixture();
        let (finding, target) = leftover(vec![key.clone()], Vec::new(), Some("Fixture app is installed again."));
        let reinstalled = apply_one(&finding, &target, "deleteKey", true, true).await;
        let machine = KeyRef { hive: "HKLM", path: r"SOFTWARE\Microsoft\Windows\CurrentVersion".into() };
        let (admin_finding, admin_target) = leftover(vec![machine], Vec::new(), None);
        let needs_admin = apply_one(&admin_finding, &admin_target, "deleteKey", true, false).await;
        let still_there = key.present().unwrap();
        assert_eq!(reinstalled, Outcome::Kept("Fixture app is installed again.".into()));
        assert_eq!(needs_admin, Blocked::Admin.into());
        assert!(still_there);
    }

    #[tokio::test]
    async fn files_that_are_already_gone_or_changed_are_not_counted_as_cleaned() {
        let gone = std::env::temp_dir().join(format!("myle-health-gone-{}", uuid::Uuid::new_v4()));
        let mut finding = scans::finding("leftovers", "Old folder");
        finding.actions = vec!["recycle"];
        let outcome = apply_one(&finding, &Target::Paths(vec![gone]), "recycle", false, false).await;
        assert_eq!(outcome, Outcome::AlreadyGone);
        // An empty leftover folder that gained a file after the scan stays.
        let folder = std::env::temp_dir().join(format!("myle-health-grew-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("new.txt"), b"written after the scan").unwrap();
        let outcome = apply_one(&finding, &Target::Paths(vec![folder.clone()]), "recycle", true, false).await;
        let kept = folder.join("new.txt").exists();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(matches!(outcome, Outcome::Kept(ref reason) if reason.contains("no longer empty")), "{outcome:?}");
        assert!(kept);
    }

    #[tokio::test]
    async fn a_broken_entry_that_came_back_or_went_is_not_removed_again() {
        let fixture = TestKey::new("health-entry");
        let path = fixture.path().to_string();
        let exe = crate::test_dirs::temp_dir("health-entry").join("uninstall.exe");
        std::fs::write(&exe, b"fixture").unwrap();
        let key = fixture.open();
        key.set_value("DisplayName", &"Fixture App").unwrap();
        key.set_value("UninstallString", &format!("\"{}\" /uninstall", exe.display())).unwrap();
        drop(key);
        let mut finding = scans::finding("broken", "Fixture App");
        finding.actions = vec!["forceClean", "deleteKey"];
        let target = Target::UninstallKey { hive: "HKCU", path: path.clone(), dirs: Vec::new() };
        let back = apply_one(&finding, &target, "deleteKey", false, false).await;
        sys::root("HKCU").delete_subkey_all(&path).unwrap();
        std::fs::remove_file(&exe).unwrap();
        let gone = apply_one(&finding, &target, "deleteKey", false, false).await;
        assert!(matches!(back, Outcome::Kept(ref reason) if reason.contains("reinstalled or repaired")), "{back:?}");
        assert_eq!(gone, Outcome::AlreadyGone);
    }

    #[test]
    fn scan_and_clean_decides_in_the_backend_and_gives_reasons() {
        let mut cache = scans::finding("redundant", "Cache");
        cache.actions = vec!["recycle"];
        cache.recommended = true;
        let paths = Target::Paths(vec![PathBuf::from(r"C:\Cache")]);
        prepare_finding(&mut cache, &paths);
        assert_eq!(automatic_choice(&cache, &paths), Ok("recycle"));
        let mut setup = cache.clone();
        setup.flags.push("Downloads".into());
        assert!(automatic_choice(&setup, &paths).unwrap_err().contains("Downloads"));
        let mut folder = cache.clone();
        folder.recommended = false;
        folder.review_reason = Some("Found by its name only.".into());
        assert_eq!(automatic_choice(&folder, &paths), Err("Found by its name only.".into()));
        let (mut machine, target) = leftover(vec![KeyRef { hive: "HKLM", path: r"SOFTWARE\Fixture".into() }], Vec::new(), None);
        assert_eq!(automatic_choice(&machine, &target), Ok("deleteKey"));
        machine.blocked = Some(Blocked::Admin);
        assert_eq!(automatic_choice(&machine, &target), Err(ADMIN_ONLY.into()));
        cache.blocked = Some(Blocked::program("Discord"));
        assert!(automatic_choice(&cache, &paths).unwrap_err().starts_with("Discord is open"));
        let broken = Target::UninstallKey { hive: "HKCU", path: "Software\\Fixture".into(), dirs: Vec::new() };
        assert!(automatic_choice(&Finding { blocked: None, ..cache }, &broken).unwrap_err().contains("only when you choose it"));
    }
}
