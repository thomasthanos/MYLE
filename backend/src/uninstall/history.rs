use super::{
    cleanup::{Backup, FileIdentity},
    inventory,
    inventory::{Record, Scope, View},
    leftovers::Evidence,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Running,
    Removed,
    Cancelled,
    RebootRequired,
    StillInstalled,
    VerificationUnavailable,
    AwaitingLauncher,
    Failed,
    NeedsSettings,
    StaleEntry,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub at: u64,
    pub status: Status,
    pub message: String,
    pub code: Option<i32>,
    #[serde(default)]
    pub boot_record: Option<u64>,
    #[serde(default)]
    pub root_id: Option<FileIdentity>,
    #[serde(default)]
    pub uninstaller: Option<(PathBuf, FileIdentity)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub evidence: Option<Evidence>,
    #[serde(default)]
    pub auto_cleanup: bool,
    pub record: Record,
}

impl Job {
    pub fn name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.record.name)
    }

    pub(super) fn can_back_up_folder(&self) -> bool {
        self.status == Status::Failed && self.root_id.is_some()
            && matches!(self.record.identity, inventory::Identity::Folder { scope: Scope::User, .. })
            && self.message.strip_prefix("Could not run the uninstaller: ") == Some(super::unlisted::TOO_LARGE_FOR_BIN)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    pub job_id: String,
    pub label: String,
    pub status: String,
    pub message: Option<String>,
    pub backup: Option<Backup>,
    #[serde(default)]
    pub file: Option<(PathBuf, FileIdentity)>,
    #[serde(default)]
    pub restore: Option<Restore>,
    /// The boot (`boot_record`) during which Windows was asked to finish this
    /// item at its next restart. Once Windows has restarted since, History
    /// checks the item (`settle_scheduled`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot_record: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Restore {
    /// A key's exact backup (`removal::KeyBackup`, JSON), written back into the
    /// same hive and WOW64 view. `key` is the key it was made for, recorded
    /// when it was removed; a restore takes the backup only when it holds that
    /// key (records from before it was kept have none: per-user keys only).
    KeyTree {
        file: PathBuf,
        hive: Scope,
        view: View,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// A scheduled task as Windows exported it (XML), made by the administrator
    /// helper; registered again under the same path.
    TaskXml { path: String, file: PathBuf },
    /// A firewall rule's raw value from `FirewallPolicy\FirewallRules`; the
    /// administrator helper's backup `file` (`removal::ValueBackup`) holds the
    /// same, and is what a restore writes back. Takes effect after a restart.
    FirewallRule {
        id: String,
        data: String,
        #[serde(default)]
        file: Option<PathBuf>,
    },
    /// One value's exact backup (`removal::ValueBackup`, JSON), written back
    /// into the same key and WOW64 view.
    Value { file: PathBuf, hive: Scope, view: View },
    /// A file or folder moved to MYLE's local backups after the Recycle Bin refused it.
    MovedFile,
    /// A kind this version cannot restore (an early `regFile` export): it stays
    /// in History, without a Restore button.
    #[serde(other)]
    Unsupported,
}

/// Where every job's backups live (`backups_dir`).
pub fn backups_root() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?
        .join("uninstall-apps")
        .join("backups"))
}

pub fn backups_dir(job_id: &str) -> Result<PathBuf, String> {
    if job_id.is_empty() || !job_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("Invalid uninstall job id.".into());
    }
    let dir = backups_root()?.join(job_id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    version: u32,
    pub jobs: Vec<Job>,
    pub changes: Vec<Change>,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            version: 1,
            jobs: Vec::new(),
            changes: Vec::new(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub at: u64,
    pub status: Status,
    pub message: String,
    pub code: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleanup: Option<super::CleanupSummary>,
    /// The Installed Apps row this result is for (a run's results only), so a
    /// queue that goes on past an app that could not start still maps each
    /// result to its row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_back_up_folder: bool,
}

impl JobSummary {
    /// An app of a queue that never reached its uninstaller (it changed, is no
    /// longer listed, …): nothing was journalled, and the queue goes on.
    pub fn not_started(app_id: &str, message: String) -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            version: String::new(),
            at: now(),
            status: Status::Failed,
            message,
            code: None,
            cleanup: None,
            app_id: Some(app_id.to_owned()),
            can_back_up_folder: false,
        }
    }
}

impl From<&Job> for JobSummary {
    fn from(job: &Job) -> Self {
        Self {
            id: job.id.clone(),
            name: job.name().to_owned(),
            version: job.record.version.clone(),
            at: job.at,
            status: job.status,
            message: job.message.clone(),
            code: job.code,
            cleanup: None,
            app_id: None,
            can_back_up_folder: job.can_back_up_folder(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSummary {
    pub id: String,
    pub job_id: String,
    pub label: String,
    pub status: String,
    pub message: Option<String>,
    pub can_restore: bool,
    /// The app the change belongs to, for the cleanup summary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

impl From<&Change> for ChangeSummary {
    fn from(change: &Change) -> Self {
        Self {
            id: change.id.clone(),
            job_id: change.job_id.clone(),
            label: change.label.clone(),
            status: change.status.clone(),
            message: change.message.clone(),
            app: None,
            can_restore: (change.backup.is_some()
                && matches!(change.status.as_str(), "removed" | "pending" | "conflict"))
                || (change
                    .restore
                    .as_ref()
                    .is_some_and(|restore| !matches!(restore, Restore::Unsupported))
                    && (matches!(change.status.as_str(), "removed" | "backedUp" | "conflict" | "failed")
                        || (change.status == "pending" && matches!(change.restore, Some(Restore::MovedFile))))),
        }
    }
}

/// Whether `uninstall_restore` may act on a change in its current status. A
/// `failed` change counts only when it kept a restore record: its backup was
/// written before the removal failed, and the restore verifies itself.
pub fn status_allows_restore(change: &Change) -> bool {
    matches!(change.status.as_str(), "removed" | "backedUp" | "pending" | "conflict")
        || (change.status == "failed" && change.restore.is_some())
}

#[derive(Serialize)]
pub struct History {
    pub jobs: Vec<JobSummary>,
    pub changes: Vec<ChangeSummary>,
}

fn file() -> Result<PathBuf, String> {
    Ok(crate::storage::local_dir()?
        .join("uninstall-apps")
        .join("history.json"))
}

fn read(path: &Path) -> Result<Journal, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let journal: Journal = serde_json::from_slice(&bytes)
                .map_err(|_| "Uninstall history is unreadable. Cleanup is paused to preserve the existing backups.")?;
            if journal.version != 1 {
                return Err("This version of MYLE cannot read the uninstall history.".into());
            }
            Ok(journal)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Journal::default()),
        Err(e) => Err(format!("Could not read uninstall history: {e}")),
    }
}

pub fn load() -> Result<Journal, String> {
    read(&file()?)
}

/// How many runs History keeps. Older ones go, unless something of theirs can
/// still be restored or is not settled: the whole file is read and written for
/// every item a cleanup changes.
const KEPT_JOBS: usize = 200;

fn trim(journal: &mut Journal, kept: usize) {
    let Some(old) = journal.jobs.len().checked_sub(kept).filter(|old| *old > 0) else {
        return;
    };
    let needed: HashSet<&str> = journal
        .changes
        .iter()
        .filter(|change| {
            ChangeSummary::from(*change).can_restore
                || matches!(change.status.as_str(), "pending" | "scheduled" | "waitingForFiles")
        })
        .map(|change| change.job_id.as_str())
        .collect();
    let settled = |job: &Job| matches!(job.status, Status::Removed | Status::Cancelled | Status::Failed | Status::StaleEntry);
    let gone: HashSet<String> = journal.jobs[..old]
        .iter()
        .filter(|job| settled(job) && !needed.contains(job.id.as_str()))
        .map(|job| job.id.clone())
        .collect();
    journal.jobs.retain(|job| !gone.contains(&job.id));
    journal.changes.retain(|change| !gone.contains(&change.job_id));
}

pub fn save(journal: &mut Journal) -> Result<(), String> {
    trim(journal, KEPT_JOBS);
    let path = file()?;
    std::fs::create_dir_all(path.parent().ok_or("Uninstall history has no directory.")?)
        .map_err(|e| e.to_string())?;
    let data = serde_json::to_vec(journal).map_err(|e| e.to_string())?;
    crate::game_saves::atomic::write(&path, &data)
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

pub async fn boot_record() -> Option<u64> {
    use std::time::Duration;
    let mut command = crate::apps::process::hidden(crate::apps::process::system32("wevtutil.exe"));
    command
        .args([
            "qe",
            "System",
            "/q:*[System[Provider[@Name='Microsoft-Windows-Kernel-General'] and EventID=12]]",
            "/c:1",
            "/rd:true",
            "/f:xml",
        ])
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(4), command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout)
        .ok()?
        .split_once("<EventRecordID>")?
        .1
        .split_once("</EventRecordID>")?
        .0
        .parse()
        .ok()
}

/// Confirm the original installation is gone. A desktop app may leave its EXE
/// behind. Keep checking Windows Installer for MSI products and the launcher
/// inventory for Steam.
pub fn desktop_absent(record: &Record) -> Result<bool, String> {
    if let inventory::Identity::ObsFolder { root } | inventory::Identity::Folder { root, .. } = &record.identity {
        return Ok(inventory::missing_on_local_drive(root));
    }
    if super::launchers::steam_id(record).is_some() {
        return super::launchers::steam_absent(record);
    }
    if inventory::desktop_registered(&record.identity)? {
        return Ok(false);
    }
    if let Some(product) = &record.msi {
        return Ok(inventory::msi_contexts(product)?.is_empty());
    }
    Ok(true)
}

/// Whether History can check a `scheduled` change after a restart: it names
/// its file or folder, or the Registry key its backup was made of (a service's).
pub fn checkable_after_restart(change: &Change) -> bool {
    change.status == "scheduled"
        && (change.file.is_some() || matches!(change.restore, Some(Restore::KeyTree { key: Some(_), .. })))
}

/// Whether the item of a `scheduled` change is still there: its file or folder
/// (the very one: another item under its name means it went), else the
/// Registry key its backup was made of. `None` when MYLE cannot tell.
pub fn scheduled_present(change: &Change) -> Option<bool> {
    if let Some((path, before)) = &change.file {
        return match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => inventory::missing_on_local_drive(path).then_some(false),
            Err(_) => None,
            Ok(_) => super::cleanup::file_identity(path).ok().map(|now| now == *before),
        };
    }
    match &change.restore {
        Some(Restore::KeyTree { hive, view, key: Some(key), .. }) => {
            super::cleanup::registry_present(*hive, *view, key, None).ok()
        }
        _ => None,
    }
}

/// Settles what Windows was to finish at its next restart (spec §4) once it
/// has restarted since: `now` (`boot_record`) is newer than the boot the change
/// recorded, or, for one without, its job's. An item that is gone becomes
/// `removed`, one still there `failed`; one `present` cannot tell about stays
/// `scheduled`. Returns whether anything changed.
pub fn settle_scheduled(journal: &mut Journal, now: u64, present: impl Fn(&Change) -> Option<bool>) -> bool {
    let Journal { jobs, changes, .. } = journal;
    let job_boot = |job_id: &str| jobs.iter().find(|job| job.id == job_id).and_then(|job| job.boot_record);
    let mut settled = false;
    for change in changes.iter_mut().filter(|change| change.status == "scheduled") {
        let Some(scheduled_in) = change.boot_record.or_else(|| job_boot(&change.job_id)) else {
            continue;
        };
        if now <= scheduled_in {
            continue;
        }
        match present(change) {
            Some(false) => {
                change.status = "removed".into();
                change.message = Some("Windows removed it when it restarted.".into());
            }
            Some(true) => {
                change.status = "failed".into();
                change.message = Some("Windows restarted, but it is still there.".into());
            }
            None => continue,
        }
        settled = true;
    }
    settled
}

pub fn summary(journal: &Journal) -> History {
    History {
        jobs: journal.jobs.iter().rev().map(JobSummary::from).collect(),
        changes: journal
            .changes
            .iter()
            .rev()
            .map(|change| {
                let mut summary = ChangeSummary::from(change);
                if matches!(summary.status.as_str(), "failed" | "changed" | "waitingForFiles" | "protected")
                    && change.restore.is_none()
                    && cleanup_target_is_gone(change)
                {
                    summary.status = "alreadyGone".into();
                    summary.message = Some("MYLE checked again and confirmed this item is gone.".into());
                }
                summary
            })
            .collect(),
    }
}

fn cleanup_target_is_gone(change: &Change) -> bool {
    if let Some((path, _)) = &change.file {
        return inventory::missing_on_local_drive(path);
    }
    if let Some(backup) = &change.backup {
        return backup.still_present() == Ok(false);
    }
    // Older TypeLib failures carried the key in the label but no Registry view.
    if change.message.as_deref().is_some_and(|message| message.ends_with("is shared by Windows or other programs."))
        && let Some(key) = change.label.strip_prefix("HKEY_LOCAL_MACHINE\\")
        && let Some(id) = key.to_ascii_lowercase().strip_prefix(r"software\classes\typelib\")
            .and_then(|leaf| leaf.strip_prefix('{'))
            .and_then(|leaf| leaf.strip_suffix('}'))
            .and_then(|leaf| uuid::Uuid::parse_str(leaf).ok())
    {
        return [View::Registry32, View::Registry64].into_iter().all(|view| {
            let key = format!(r"Software\Classes\TypeLib\{{{id}}}");
            super::cleanup::registry_present(Scope::Machine, view, &key, None) == Ok(false)
        });
    }
    // Older Compatibility Assistant failures recorded the full value name in the label.
    if change.message.as_deref() != Some(super::cleanup::COMPATIBILITY_BLOCKED) {
        return false;
    }
    let Some((key, name)) = change.label.strip_prefix("HKEY_CURRENT_USER\\")
        .and_then(|label| label.split_once(" · "))
    else {
        return false;
    };
    super::cleanup::is_compatibility_key(key)
        && inventory::missing_on_local_drive(Path::new(name))
        && [View::Registry32, View::Registry64].into_iter().all(|view| {
            super::cleanup::registry_present(Scope::User, view, key, Some(name)) == Ok(false)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_app_is_present_while_windows_lists_it() {
        use crate::uninstall::inventory::{Identity, Scope, View};
        let key = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
        let record = Record {
            identity: Identity::Desktop {
                scope: Scope::User,
                view: View::Registry64,
                key: key.clone(),
            },
            name: "Fixture".into(),
            publisher: "Maker".into(),
            version: "1.0".into(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let (listed, _) = hkcu.create_subkey(&key).unwrap();
        listed.set_value("DisplayName", &"Fixture").unwrap();
        drop(listed);
        assert_eq!(desktop_absent(&record), Ok(false));
        hkcu.delete_subkey_all(&key).unwrap();
        assert_eq!(desktop_absent(&record), Ok(true));
    }

    #[test]
    fn old_runs_go_unless_something_of_theirs_is_still_open() {
        let record = Record {
            identity: crate::uninstall::inventory::Identity::Store { package: "Fixture".into() },
            name: "Fixture".into(),
            publisher: String::new(),
            version: String::new(),
            location: None,
            icon: None,
            command: None,
            msi: None,
            winget: None,
            protected: false,
            display: Default::default(),
        };
        let job = |id: &str, status| Job {
            id: id.into(),
            at: 0,
            status,
            message: String::new(),
            code: None,
            boot_record: None,
            root_id: None,
            uninstaller: None,
            display_name: None,
            evidence: None,
            auto_cleanup: false,
            record: record.clone(),
        };
        let change = |job_id: &str, status: &str, restore| Change {
            id: format!("{job_id}-{status}"),
            job_id: job_id.into(),
            label: String::new(),
            status: status.into(),
            message: None,
            backup: None,
            file: None,
            restore,
            boot_record: None,
        };
        let mut journal = Journal {
            jobs: vec![
                job("settled", Status::Removed),
                job("restorable", Status::Removed),
                job("at-restart", Status::Removed),
                job("open", Status::StillInstalled),
                job("recent", Status::Removed),
                job("newest", Status::Removed),
            ],
            changes: vec![
                change("settled", "recycled", None),
                change("restorable", "backedUp", Some(Restore::MovedFile)),
                change("restorable", "recycled", None),
                change("at-restart", "scheduled", None),
                change("recent", "recycled", None),
            ],
            ..Journal::default()
        };
        let ids = |journal: &Journal| journal.jobs.iter().map(|job| job.id.clone()).collect::<Vec<_>>();
        trim(&mut journal, 10);
        assert_eq!(journal.jobs.len(), 6, "a short history is kept whole");
        trim(&mut journal, 2);
        assert_eq!(ids(&journal), ["restorable", "at-restart", "open", "recent", "newest"]);
        assert_eq!(journal.changes.len(), 4, "a kept run keeps all of its changes");
        assert!(journal.changes.iter().all(|change| change.job_id != "settled"));
    }

    #[test]
    fn unreadable_backups_do_not_become_an_empty_journal() {
        let path =
            std::env::temp_dir().join(format!("myle-uninstall-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"{").unwrap();
        let result = read(&path);
        std::fs::remove_file(path).unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn old_journal_without_new_fields_loads_and_new_fields_round_trip() {
        let old = r#"{"version":1,"jobs":[],"changes":[{"id":"a","jobId":"j","label":"l","status":"removed","message":null,"backup":null}]}"#;
        let mut journal: Journal = serde_json::from_str(old).unwrap();
        assert!(journal.changes[0].restore.is_none());
        journal.changes[0].restore = Some(Restore::FirewallRule {
            id: "r".into(),
            data: "d".into(),
            file: Some(PathBuf::from(r"C:\b\r.json")),
        });
        let text = serde_json::to_string(&journal).unwrap();
        assert!(text.contains(r#""kind":"firewallRule""#));
        let back: Journal = serde_json::from_str(&text).unwrap();
        assert!(matches!(
            back.changes[0].restore,
            Some(Restore::FirewallRule { file: Some(_), .. })
        ));
        assert!(ChangeSummary::from(&back.changes[0]).can_restore);
        // A rule recorded without its backup file still loads.
        let bare: Restore = serde_json::from_str(r#"{"kind":"firewallRule","id":"r","data":"d"}"#).unwrap();
        assert!(matches!(bare, Restore::FirewallRule { file: None, .. }));
    }

    #[test]
    fn a_value_backup_round_trips_and_can_be_restored() {
        let value = Restore::Value { file: PathBuf::from(r"C:\b\v.json"), hive: Scope::Machine, view: View::Registry32 };
        let text = serde_json::to_string(&value).unwrap();
        assert!(text.contains(r#""kind":"value""#), "{text}");
        let back: Restore = serde_json::from_str(&text).unwrap();
        assert!(matches!(back, Restore::Value { hive: Scope::Machine, view: View::Registry32, .. }));
        let change = Change {
            id: "c".into(),
            job_id: "j".into(),
            label: "l".into(),
            status: "removed".into(),
            message: None,
            backup: None,
            file: None,
            restore: Some(back),
            boot_record: None,
        };
        assert!(ChangeSummary::from(&change).can_restore);
    }

    #[test]
    fn a_failed_change_with_a_kept_restore_can_be_restored() {
        let restore = Restore::Value { file: PathBuf::from(r"C:\b\v.json"), hive: Scope::Machine, view: View::Registry32 };
        let mut change = Change {
            id: "c".into(),
            job_id: "j".into(),
            label: "l".into(),
            status: "failed".into(),
            message: Some("Its backup was kept. Scan again.".into()),
            backup: None,
            file: None,
            restore: Some(restore),
            boot_record: None,
        };
        assert!(ChangeSummary::from(&change).can_restore);
        assert!(status_allows_restore(&change));
        change.restore = None;
        assert!(!ChangeSummary::from(&change).can_restore);
        assert!(!status_allows_restore(&change));
    }

    fn job_at(id: &str, boot_record: Option<u64>) -> Job {
        Job {
            id: id.into(),
            at: 0,
            status: Status::Removed,
            message: String::new(),
            code: None,
            boot_record,
            root_id: None,
            uninstaller: None,
            display_name: None,
            evidence: None,
            auto_cleanup: true,
            record: Record {
                identity: inventory::Identity::Desktop { scope: Scope::User, view: View::Registry64, key: "k".into() },
                name: "Fixture".into(),
                publisher: "Maker".into(),
                version: "1.0".into(),
                location: None,
                icon: None,
                command: None,
                msi: None,
                winget: None,
                protected: false,
                display: Default::default(),
            },
        }
    }

    fn scheduled(id: &str, job_id: &str, boot_record: Option<u64>) -> Change {
        Change {
            id: id.into(),
            job_id: job_id.into(),
            label: id.into(),
            status: "scheduled".into(),
            message: Some("Windows will remove this item after a restart.".into()),
            backup: None,
            file: None,
            restore: None,
            boot_record,
        }
    }

    #[test]
    fn history_updates_failed_file_display_only_after_confirming_it_is_gone() {
        let path = super::super::leftovers::long_temp_dir().join(format!("myle-failed-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"x").unwrap();
        let identity = super::super::cleanup::file_identity(&path).unwrap();
        let mut change = scheduled("file", "job", None);
        change.status = "failed".into();
        change.file = Some((path.clone(), identity));
        let journal = Journal { changes: vec![change], ..Journal::default() };

        assert_eq!(summary(&journal).changes[0].status, "failed");
        std::fs::remove_file(path).unwrap();
        assert_eq!(summary(&journal).changes[0].status, "alreadyGone");
        assert_eq!(journal.changes[0].status, "failed");
    }

    // Requirement 10: a change Windows was to finish at a restart is settled
    // only once Windows has restarted since it was scheduled.
    #[test]
    fn scheduled_changes_settle_after_windows_restarts() {
        let mut journal = Journal {
            jobs: vec![job_at("j", Some(3)), job_at("old", Some(3))],
            changes: vec![
                scheduled("gone", "j", Some(5)),
                scheduled("still", "j", Some(5)),
                scheduled("unknown", "j", Some(5)),
                scheduled("earlier", "old", None),
                scheduled("unrecorded", "none", None),
            ],
            ..Journal::default()
        };
        let present = |change: &Change| match change.id.as_str() {
            "gone" | "earlier" | "unrecorded" => Some(false),
            "still" => Some(true),
            _ => None,
        };
        let status = |journal: &Journal, id: &str| {
            journal.changes.iter().find(|c| c.id == id).map(|c| c.status.clone()).unwrap()
        };
        // Still the boot it was scheduled in: nothing is checked, except the one
        // that recorded no boot of its own, whose job's boot (3) is older.
        assert!(settle_scheduled(&mut journal, 5, present));
        assert_eq!(status(&journal, "gone"), "scheduled");
        assert_eq!(status(&journal, "earlier"), "removed");
        // Windows restarted (6 > 5): gone is removed, still there is failed.
        assert!(settle_scheduled(&mut journal, 6, present));
        assert_eq!(status(&journal, "gone"), "removed");
        assert_eq!(status(&journal, "still"), "failed");
        assert!(journal.changes.iter().find(|c| c.id == "still").unwrap().message.is_some());
        // One MYLE cannot check, or with no boot recorded anywhere, stays scheduled.
        assert_eq!(status(&journal, "unknown"), "scheduled");
        assert_eq!(status(&journal, "unrecorded"), "scheduled");
        assert!(!settle_scheduled(&mut journal, 7, present), "nothing left to settle");
    }

    #[test]
    fn a_scheduled_file_is_checked_by_its_identity_and_a_service_by_its_key() {
        let path = std::env::temp_dir().join(format!("myle-scheduled-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"x").unwrap();
        let identity = super::super::cleanup::file_identity(&path).unwrap();
        let mut change = scheduled("file", "j", Some(1));
        change.file = Some((path.clone(), identity));
        assert!(checkable_after_restart(&change));
        assert_eq!(scheduled_present(&change), Some(true));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(scheduled_present(&change), Some(false));

        let key = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
        let mut service = scheduled("service", "j", Some(1));
        service.restore = Some(Restore::KeyTree { file: PathBuf::from(r"C:\b\s.json"), hive: Scope::User, view: View::Registry64, key: Some(key.clone()) });
        let (created, _) = Scope::User.key().create_subkey(&key).unwrap();
        drop(created);
        assert_eq!(scheduled_present(&service), Some(true));
        Scope::User.key().delete_subkey(&key).unwrap();
        assert_eq!(scheduled_present(&service), Some(false));

        let unknown = scheduled("value", "j", Some(1));
        assert!(!checkable_after_restart(&unknown));
        assert_eq!(scheduled_present(&unknown), None);
    }

    #[test]
    fn a_key_backup_keeps_its_view_and_an_early_reg_file_is_never_restorable() {
        let wow = Restore::KeyTree {
            file: PathBuf::from(r"C:\b\a.json"),
            hive: Scope::User,
            view: View::Registry32,
            key: Some(r"Software\Classes\CLSID\{x}".into()),
        };
        let back: Restore = serde_json::from_str(&serde_json::to_string(&wow).unwrap()).unwrap();
        assert_eq!(back, wow, "the key it was made for is kept");
        // A record from before the key was kept still loads, without one.
        let old: Restore =
            serde_json::from_str(r#"{"kind":"keyTree","file":"C:\\b\\a.json","hive":"user","view":"Registry64"}"#).unwrap();
        assert!(matches!(old, Restore::KeyTree { key: None, .. }));
        assert!(matches!(
            back,
            Restore::KeyTree { view: View::Registry32, hive: Scope::User, .. }
        ));
        let early = r#"{"version":1,"jobs":[],"changes":[{"id":"a","jobId":"j","label":"l","status":"removed","message":null,"backup":null,"restore":{"kind":"regFile","file":"C:\\b\\a.reg","hive":"user","view":"Registry64"}}]}"#;
        let journal: Journal = serde_json::from_str(early).unwrap();
        assert!(matches!(journal.changes[0].restore, Some(Restore::Unsupported)));
        assert!(!ChangeSummary::from(&journal.changes[0]).can_restore);
        let mut current = journal.changes[0].clone();
        current.restore = Some(wow);
        assert!(ChangeSummary::from(&current).can_restore);
    }

    #[test]
    fn evidence_round_trips() {
        let evidence = Evidence {
            name: "N".into(),
            msi_keys: vec![r"02:\Software\X".into()],
            ..Evidence::default()
        };
        let back: Evidence =
            serde_json::from_str(&serde_json::to_string(&evidence).unwrap()).unwrap();
        assert_eq!(back.msi_keys, evidence.msi_keys);
    }
}
