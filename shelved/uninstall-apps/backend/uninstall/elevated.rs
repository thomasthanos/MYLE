//! The administrator half of Uninstall Apps: what an app leaves machine-wide.
//! MYLE runs without administrator rights; this helper is the same program
//! started with explicit Windows approval over `elevated_pipe`.
//! It removes HKLM keys and values, files the user may not
//! delete, services and kernel drivers, scheduled tasks and firewall rules,
//! each with a backup, puts them back, and makes restore points.
//!
//! It runs with administrator rights, so it trusts nothing the app sends.
//! Every request is checked here (`validate`), then the item itself as it is
//! now, with the helper's own view of this PC (`Places::of_this_pc`: every
//! profile's folders protected); whatever cannot be checked is kept.
//!
//! It never writes or deletes inside the user's folders (E2). Its backups live
//! in an admin-only folder, `%ProgramData%\MYLE\uninstall-backups\<SID>\<job>`
//! (`AdminBackups`), each folder and file owned by Administrators, readable by
//! the app's account and changeable by nobody else, checked on every use and
//! held for the whole request; files are deleted through their handles. A
//! restore takes only such a file, and only when the program it would start is
//! protected the same way (E5): `history.json` is the user's to change, and
//! nothing a program of the user's wrote is written back with administrator
//! rights. Every Registry path is opened one level at a time, as itself (E1).
// Task 10 calls `ask`, `removal::remove_as_admin` and `removal::restore_as_admin`.
#![allow(dead_code)]

use super::cleanup::{FileIdentity, StoredValue};
use super::history::Restore;
use super::inventory::{self, Scope, View};
use super::leftovers::guard::{self, Places};
use super::removal::{self, Backups, KeyAt, KeyBackup, KeyTree, Outcome, Removal, ValueBackup};
/// Uninstall Apps' safe enumeration of a key's values, for the Debloat
/// helper's restore point (E8).
pub(crate) use super::leftovers::safe_values;
use crate::debloat::helper::RestorePoint;
use crate::elevated_pipe::{self, Helper, Session};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

pub const HELPER: Helper = Helper {
    flag: "--uninstall-elevated-helper",
    pipe_prefix: r"\\.\pipe\myle-uninstall-",
    what: "administrator cleanup",
};

const APPROVAL_WINDOW: Duration = Duration::from_secs(5 * 60);
static APPROVED_SESSION: Mutex<Option<ApprovalSession>> = Mutex::const_new(None);

struct ApprovalSession {
    pipe: Session,
    reusable_until: Option<Instant>,
}

fn is_reusable(deadline: Option<Instant>, now: Instant) -> bool {
    deadline.is_some_and(|until| now < until)
}

impl ApprovalSession {
    async fn acquire() -> Result<Self, String> {
        let previous = APPROVED_SESSION.lock().await.take();
        if let Some(session) = previous.filter(|session| is_reusable(session.reusable_until, Instant::now())) {
            return Ok(session);
        }

        let pipe = Session::start_lifetime(&HELPER).await?;
        // An administrator who entered credentials for another account
        // approved this action. Reuse across actions requires the same account.
        let reusable_until = pipe.answers_for_current_account().then(|| Instant::now() + APPROVAL_WINDOW);
        if let Some(until) = reusable_until {
            tokio::spawn(async move {
                tokio::time::sleep_until(until).await;
                let mut approved = APPROVED_SESSION.lock().await;
                if approved.as_ref().is_some_and(|session| !is_reusable(session.reusable_until, Instant::now())) {
                    *approved = None;
                }
            });
        }
        Ok(Self { pipe, reusable_until })
    }

    async fn retain(self) {
        let mut approved = APPROVED_SESSION.lock().await;
        if is_reusable(self.reusable_until, Instant::now()) {
            *approved = Some(self);
        }
    }
}

/// One request, one JSON line. All of it is machine-wide (HKLM), and all of it
/// is checked again by the helper (`validate`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Request {
    /// A restore point "MYLE Uninstall"; `turn_on` first turns on System
    /// Protection for the Windows drive.
    RestorePoint { turn_on: bool },
    /// An HKLM key and everything below it (`removal::remove_machine_key`); the
    /// helper writes its backup into the job's folder.
    DeleteKey { view: View, key: String, job_id: String },
    /// One HKLM value, while it holds exactly `data` (R37).
    DeleteValue { view: View, key: String, name: String, data: StoredValue, job_id: String },
    /// A file or folder the user may not delete, to the Recycle Bin.
    DeletePath { path: PathBuf, identity: FileIdentity, dir: bool },
    /// A file (or empty folder) in use, deleted when Windows next starts.
    DeleteOnRestart { path: PathBuf, identity: FileIdentity },
    /// A Windows service or kernel driver, by its service name.
    DeleteService { name: String, driver: bool, job_id: String },
    /// A scheduled task, by its path (`\Vendor\Task`).
    DeleteTask { path: String, job_id: String },
    /// A Windows Firewall rule, by its id.
    RemoveFirewallRule { id: String, job_id: String },
    /// Puts back an HKLM key from the helper's backup of `expected_key`.
    ImportKeyTree { file: PathBuf, expected_key: String, view: View },
    /// Puts back an HKLM value from the helper's backup.
    RestoreValue { file: PathBuf, view: View },
    /// Registers a scheduled task again from the helper's XML backup.
    CreateTask { path: String, file: PathBuf },
    /// Writes a firewall rule back from the helper's backup.
    AddFirewallRule { id: String, data: String, file: PathBuf },
}

/// The helper's answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Reply {
    /// A restore is done.
    Done,
    /// Removed now; `restore` puts it back.
    Removed {
        #[serde(default)]
        restore: Option<Restore>,
    },
    /// In the Recycle Bin.
    Recycled,
    /// Removed when Windows next starts (a service still running, a driver's
    /// file, a file in use); `restore` puts back what was backed up.
    Scheduled {
        #[serde(default)]
        restore: Option<Restore>,
    },
    /// The Recycle Bin cannot take it; it is still there.
    TooLargeForBin,
    RestorePoint { point: RestorePoint },
    /// Not done: the request or the item is not one MYLE may change.
    Refused { message: String },
    /// Not done, for the reason given. `restore` is kept when a backup was
    /// made and the item may be gone (`removal::Outcome::Failed`).
    Failed {
        message: String,
        #[serde(default)]
        restore: Option<Restore>,
    },
}

const UNEXPECTED: &str = "The administrator helper gave an unexpected answer.";
const UNEXPECTED_REQUEST: &str = "The administrator helper was asked something unexpected, so nothing was changed.";

impl Reply {
    /// What happened to the item, as `removal` names it, and what puts it back.
    pub fn into_outcome(self) -> (Outcome, Option<Restore>) {
        match self {
            Reply::Removed { restore } => (Outcome::Removed, restore),
            Reply::Recycled => (Outcome::Recycled, None),
            Reply::Scheduled { restore } => (Outcome::Scheduled, restore),
            Reply::TooLargeForBin => (Outcome::TooLargeForBin, None),
            Reply::Refused { message } => (Outcome::Failed(message), None),
            Reply::Failed { message, restore } => (Outcome::Failed(message), restore),
            Reply::Done | Reply::RestorePoint { .. } => (Outcome::Failed(UNEXPECTED.into()), None),
        }
    }

    fn of(removal: Removal) -> Self {
        match removal.outcome {
            Outcome::Removed => Reply::Removed { restore: removal.restore },
            Outcome::Scheduled => Reply::Scheduled { restore: removal.restore },
            Outcome::Failed(message) => Reply::Failed { message, restore: removal.restore },
            outcome => Reply::of_outcome(outcome),
        }
    }

    fn of_outcome(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Removed => Reply::Removed { restore: None },
            Outcome::Recycled => Reply::Recycled,
            Outcome::Scheduled => Reply::Scheduled { restore: None },
            Outcome::TooLargeForBin => Reply::TooLargeForBin,
            Outcome::NeedsAdmin => {
                Reply::Failed { message: "Windows refused to remove it even with administrator rights.".into(), restore: None }
            }
            Outcome::Failed(message) => Reply::Failed { message, restore: None },
        }
    }
}

fn refused(message: impl Into<String>) -> Reply {
    Reply::Refused { message: message.into() }
}

fn done(result: Result<(), String>) -> Reply {
    match result {
        Ok(()) => Reply::Done,
        Err(message) => Reply::Failed { message, restore: None },
    }
}

/// `request`'s answer from the running helper, or from a new one (and its
/// approval prompt) when none runs.
pub async fn ask(request: &Request) -> Result<Reply, String> {
    let mut approval = CleanupApproval::default();
    let result = approval.ask(request).await;
    approval.finish().await;
    result
}

/// One confirmed selection of leftovers. Start only when an item actually
/// needs elevation. A denied or lost session stays closed for the whole batch.
#[derive(Default)]
pub(super) struct CleanupApproval {
    session: Option<Result<ApprovalSession, String>>,
    pub(super) queue: Option<super::queue_approval::Approval>,
}

impl CleanupApproval {
    /// One that asks nothing more: the user already declined Windows' approval
    /// for this batch, so its other machine-wide items wait for review too.
    pub(super) fn for_queue(apps: Vec<String>, auto_cleanup: bool, restore_point: bool) -> Self {
        Self { session: None, queue: Some(super::queue_approval::Approval::new(apps, auto_cleanup, restore_point)) }
    }

    pub(super) async fn ask(&mut self, request: &Request) -> Result<Reply, String> {
        if let Some(queue) = &mut self.queue {
            return queue.cleanup(request).await;
        }
        if self.session.is_none() {
            self.session = Some(ApprovalSession::acquire().await);
        }
        let session = self.session.as_mut().expect("the approval was requested");
        match session {
            Ok(session) => match session.pipe.ask(request).await {
                Ok(reply) => Ok(reply),
                Err(error) => {
                    let message = format!("The administrator cleanup stopped: {error}");
                    self.session = Some(Err(message.clone()));
                    Err(message)
                }
            },
            Err(error) => Err(error.clone()),
        }
    }

    pub(super) async fn finish(self) {
        if let Some(Ok(session)) = self.session {
            session.retain().await;
        }
    }
}

/// Whether a request fits on the line the helper reads (`elevated_pipe`'s
/// limit): a larger one (a huge value's data) would end the session, so it is
/// never sent.
pub(super) fn fits(request: &Request) -> Result<(), String> {
    let line = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    if line.len() as u64 >= elevated_pipe::MAX_REQUEST {
        return Err("This item is too large to send to the administrator helper, so it was kept.".into());
    }
    Ok(())
}

/// A restore point "MYLE Uninstall", made by the helper.
pub async fn restore_point(turn_on: bool) -> Result<RestorePoint, String> {
    match ask(&Request::RestorePoint { turn_on }).await? {
        Reply::RestorePoint { point } => Ok(point),
        Reply::Refused { message } | Reply::Failed { message, .. } => Err(message),
        _ => Err(UNEXPECTED.into()),
    }
}

/// Called before Tauri starts. `None` for a normal launch, an exit code for
/// the helper.
pub fn run_helper_from_args() -> Option<i32> {
    if let Some(code) = super::queue_approval::run_helper() {
        return Some(code);
    }
    let args = elevated_pipe::helper_args(&HELPER)?;
    let served = elevated_pipe::parse_serve_args(&HELPER, &args).and_then(|(pipe, app_pid)| {
        // Backups go to the app's account: the one approving the prompt may
        // be another administrator, with another profile.
        // E8: it exits once idle for as long as its approval lasts.
        elevated_pipe::serve_lifetime_until_idle(
            &HELPER,
            &pipe,
            app_pid,
            APPROVAL_WINDOW,
            |request, account| handle(request, Some(account)),
            || refused("Invalid cleanup request."),
        )
    });
    Some(match served {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Uninstall Apps helper: {error}");
            2
        }
    })
}

// --------------------------------------------------------------------------- The helper's side

/// What the helper checks requests against.
pub(super) struct Context<'a> {
    /// The deny list's view of this PC, gathered for this request.
    pub places: &'a Places,
    /// The helper's admin-only backups folder for the app's account
    /// (`admin_backups_root`).
    pub backups: &'a Path,
    /// The app account's SID: its user may read the helper's backups.
    pub account: &'a str,
    /// The drivers Windows uses as device filters.
    pub filters: &'a dyn ClassFilters,
}

impl Context<'_> {
    /// The helper's backups for this request (its folders are held until it
    /// is dropped, at the end of the request).
    fn store<'b>(&'b self, job_id: Option<&'b str>) -> AdminBackups<'b> {
        AdminBackups { root: self.backups, job_id, account: self.account, held: std::cell::RefCell::new(Vec::new()) }
    }
}

/// When the last restore point was made (E8: one per approval window).
static LAST_POINT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A restore point, at most one per approval window: a request in it after
/// one was made is answered `Created`. Only a point made counts (G6): one
/// refused because System Protection is off, or that failed, is tried again,
/// `turn_on` as asked.
fn restore_point_once(turn_on: bool, make: impl FnOnce(bool) -> RestorePoint) -> RestorePoint {
    let mut last = LAST_POINT.lock().unwrap_or_else(|p| p.into_inner());
    if last.is_some_and(|at| at.elapsed() < APPROVAL_WINDOW) {
        return RestorePoint::Created;
    }
    let point = make(turn_on);
    if point == RestorePoint::Created {
        *last = Some(std::time::Instant::now());
    }
    point
}

/// The helper's answer to `Request::RestorePoint`, given only by `handle`.
fn restore_point_reply(turn_on: bool) -> Reply {
    let point = restore_point_once(turn_on, |turn_on| crate::debloat::helper::restore_point(turn_on, "MYLE Uninstall"));
    Reply::RestorePoint { point }
}

/// `account`: the SID of the app's user, whose backups folder this is.
pub(super) fn handle(request: Request, account: Option<&str>) -> Reply {
    if let Request::RestorePoint { turn_on } = request {
        return restore_point_reply(turn_on);
    }
    let Some(account) = account.filter(|sid| valid_sid(sid)) else {
        return refused("Your Windows account was not found, so nothing was changed.");
    };
    let backups = match admin_backups_root(account) {
        Ok(root) => root,
        Err(message) => return refused(message),
    };
    let places = Places::of_this_pc();
    let cx = Context { places: &places, backups: &backups, account, filters: &LiveFilters };
    match validate(&request, &cx) {
        Ok(()) => act(request, &cx),
        Err(message) => refused(message),
    }
}

/// Whether the helper may act on `request` at all: the deny list, the shape of
/// every name and path, and every backup file inside the helper's admin-only
/// backups folder for the app's account. The item itself is checked again as
/// it is now when acting.
pub(super) fn validate(request: &Request, cx: &Context) -> Result<(), String> {
    match request {
        Request::RestorePoint { .. } => Ok(()),
        Request::DeleteKey { key, job_id, .. } => {
            valid_job(job_id)?;
            machine_key(key, cx.places, false)
        }
        Request::DeleteValue { key, name, job_id, .. } => {
            valid_job(job_id)?;
            machine_value(key, name, cx.places)
        }
        Request::DeletePath { path, .. } | Request::DeleteOnRestart { path, .. } => {
            guard::check_path(path, cx.places, None)?;
            // E7: never a file of Windows' own folders (Program Files\Windows*,
            // ProgramData\Microsoft, Common Files\Microsoft Shared…).
            if guard::file_is_not_windows(path, cx.places) { Ok(()) } else { Err(WINDOWS_OWN.into()) }
        }
        Request::DeleteService { name, job_id, .. } => {
            valid_job(job_id)?;
            service(name, cx)
        }
        Request::DeleteTask { path, job_id } => {
            valid_job(job_id)?;
            task_path(path)
        }
        Request::RemoveFirewallRule { id, job_id } => {
            valid_job(job_id)?;
            rule_id(id)
        }
        Request::ImportKeyTree { file, expected_key, .. } => {
            backup_file(file, cx.backups, "json")?;
            machine_key(expected_key, cx.places, true)
        }
        Request::RestoreValue { file, .. } => backup_file(file, cx.backups, "json"),
        Request::CreateTask { path, file } => {
            task_path(path)?;
            backup_file(file, cx.backups, "xml")
        }
        Request::AddFirewallRule { id, data, file } => {
            rule_id(id)?;
            rule_data(data)?;
            backup_file(file, cx.backups, "json")
        }
    }
}

fn act(request: Request, cx: &Context) -> Reply {
    match request {
        // `handle` answers restore points before validation (G6); none is made here.
        Request::RestorePoint { .. } => refused(UNEXPECTED_REQUEST),
        Request::DeleteKey { view, key, job_id } => {
            // E7: an event log source whose messages are Windows' own is kept.
            if let Err(message) = event_source_allowed(&key, view, cx.places) {
                return refused(message);
            }
            Reply::of(removal::remove_machine_key(view, &key, cx.places, &cx.store(Some(&job_id))))
        }
        Request::DeleteValue { view, key, name, data, job_id } => {
            let at = KeyAt { hive: Scope::Machine, view, key: &key };
            Reply::of(removal::remove_value_in(at, &name, &data, cx.places, &cx.store(Some(&job_id))))
        }
        Request::DeletePath { path, identity, dir } => Reply::of_outcome(removal::recycle_as_admin(&path, &identity, dir, cx.places)),
        // E6: the item and every folder on the way only administrators can change.
        Request::DeleteOnRestart { path, identity } => {
            match protected::item_protected(&path).and_then(|()| protected::only_administrators_can_move(&path)) {
                Ok(()) => Reply::of_outcome(removal::delete_on_restart(&path, &identity, cx.places)),
                Err(message) => refused(message),
            }
        }
        Request::DeleteService { name, driver, job_id } => services::delete(&name, driver, cx, &cx.store(Some(&job_id))),
        Request::DeleteTask { path, job_id } => tasks::delete(&path, cx.places, &cx.store(Some(&job_id))),
        Request::RemoveFirewallRule { id, job_id } => firewall::remove(&id, cx.places, &cx.store(Some(&job_id))),
        Request::ImportKeyTree { file, expected_key, view } => {
            let windows = cx.places.windows.first().cloned().unwrap_or_default();
            let variables = match system_variables() {
                Ok(variables) => variables,
                Err(message) => return refused(message),
            };
            done(removal::restore_key_in(Scope::Machine, &file, view, Some(&expected_key), &cx.store(None), |backup| {
                check_key_backup(backup, &expected_key, cx.places)?;
                // E5: a service comes back only with a protected program, never
                // its volatile `Enum`, and not while Windows still removes it.
                service_restore(backup, &windows, &services::live_values, &protected::program_protected)?;
                // G2: and every program anything in it would start, with every
                // path its arguments name.
                restored_programs_protected(&backup.key, &backup.tree, &windows, &variables, &protected::program_protected, &protected::folder_protected)
            }))
        }
        Request::RestoreValue { file, view } => {
            let windows = cx.places.windows.first().cloned().unwrap_or_default();
            let variables = match system_variables() {
                Ok(variables) => variables,
                Err(message) => return refused(message),
            };
            done(removal::restore_value_in(Scope::Machine, &file, view, &cx.store(None), |backup| {
                machine_value(&backup.key, &backup.name, cx.places)?;
                run_value_restore(backup, &windows, &variables, &protected::program_protected, &protected::folder_protected)
            }))
        }
        Request::CreateTask { path, file } => tasks::create(&path, &file, &cx.store(None)),
        Request::AddFirewallRule { id, data, file } => done(removal::restore_value_in(
            Scope::Machine,
            &file,
            View::Registry64,
            &cx.store(None),
            |backup| firewall::matches(backup, &id, &data),
        )),
    }
}

/// Refused (E3, E7): an item Windows itself, a boot driver, or security
/// software uses.
pub(super) const WINDOWS_OWN: &str = "Windows or a boot driver uses this, so it was kept.";

/// Refused (E5): a restore that would start a program anyone but an
/// administrator could replace.
pub(super) const UNPROTECTED_PROGRAM: &str = "The program this would start is missing or not protected, so it was not restored.";

/// E7: an event log source is removed only when none of its message files is
/// Windows' own (`EventMessageFile`, `;`-separated, environment variables
/// expanded). Any other key passes.
fn event_source_allowed(key: &str, view: View, places: &Places) -> Result<(), String> {
    let lower: Vec<String> = key.split('\\').map(str::to_lowercase).collect();
    if !(lower.first().is_some_and(|first| first == "system") && event_source(&lower)) {
        return Ok(());
    }
    let open = match removal::open_key(KeyAt { hive: Scope::Machine, view, key }, None, winreg::enums::KEY_READ) {
        Ok(Some(open)) => open.key,
        // Missing: the removal says so itself.
        Ok(None) => return Ok(()),
        Err(_) => return Err(WINDOWS_OWN.into()),
    };
    let files = match open.get_value::<String, _>("EventMessageFile") {
        Ok(files) => Some(files),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => return Err(WINDOWS_OWN.into()),
    };
    message_files_allowed(files.as_deref(), places)
}

/// `event_source_allowed`'s test of the `EventMessageFile` text.
fn message_files_allowed(files: Option<&str>, places: &Places) -> Result<(), String> {
    let Some(files) = files else { return Ok(()) };
    for file in files.split(';').map(str::trim).filter(|file| !file.is_empty()) {
        // G4: only the helper's own variables; one it does not know keeps it.
        let Ok(path) = expand_system(file) else { return Err(WINDOWS_OWN.into()) };
        if !guard::file_is_not_windows(Path::new(&path), places) {
            return Err(WINDOWS_OWN.into());
        }
    }
    Ok(())
}

/// The program a registered command line starts (`ImagePath`, a task's
/// `Command`, a `Run` value), as Windows resolves it, its variables expanded
/// from the helper's own (G4: never the user's); `None` when it names one the
/// helper does not know.
fn program_of(command: &str, windows: &Path) -> Option<PathBuf> {
    program_with(command, windows, &system_variables().ok()?)
}

/// `program_of` with the variables given.
fn program_with(command: &str, windows: &Path, variables: &[(String, String)]) -> Option<PathBuf> {
    let expanded = expand_with(command, variables).ok()?;
    super::leftovers::system::resolve_image(&expanded, windows)
}

/// The text of a `REG_SZ` or `REG_EXPAND_SZ` value.
fn command_text(value: &StoredValue) -> Option<String> {
    let raw = value.raw_value().ok()?;
    matches!(raw.vtype, winreg::enums::RegType::REG_SZ | winreg::enums::RegType::REG_EXPAND_SZ)
        .then(|| utf16_strings(&raw.bytes).into_iter().next().unwrap_or_default())
}

/// A DWORD value.
fn dword(value: &StoredValue) -> Option<u32> {
    let raw = value.raw_value().ok()?;
    (raw.vtype == winreg::enums::RegType::REG_DWORD && raw.bytes.len() == 4)
        .then(|| u32::from_le_bytes([raw.bytes[0], raw.bytes[1], raw.bytes[2], raw.bytes[3]]))
}

/// The values the live service key holds now (`None`: no such service).
type LiveValues<'a> = &'a dyn Fn(&str) -> Result<Option<Vec<(String, StoredValue)>>, String>;

/// E5 for a service's key (`SYSTEM\CurrentControlSet\Services\<name>`; other
/// keys pass): never while Windows still removes the service (its key holds
/// `DeleteFlag`), never its volatile `Enum`, and only when the program it
/// would start (`ImagePath`; a driver without one: `System32\drivers\<name>.sys`)
/// passes `program`.
fn service_restore(backup: &mut KeyBackup, windows: &Path, live: LiveValues, program: &dyn Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let parts: Vec<&str> = backup.key.split('\\').collect();
    let service = parts.len() == 4
        && parts[0].eq_ignore_ascii_case("SYSTEM")
        && parts[2].eq_ignore_ascii_case("Services")
        && !parts[3].eq_ignore_ascii_case("EventLog");
    if !service {
        return Ok(());
    }
    if let Some(now) = live(&backup.key)?
        && now.iter().any(|(name, value)| name.eq_ignore_ascii_case("DeleteFlag") && dword(value).is_some_and(|flag| flag != 0))
    {
        return Err("Windows is still removing this service. Restart Windows first.".into());
    }
    backup.tree.children.retain(|child| !child.name.eq_ignore_ascii_case("Enum"));
    let value = |wanted: &str| backup.tree.values.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted)).map(|(_, value)| value);
    let driver = value("Type").and_then(dword).is_some_and(|kind| kind & 0xF != 0);
    let image = match value("ImagePath").and_then(command_text) {
        Some(command) => program_of(&command, windows),
        None if driver => Some(windows.join("System32").join("drivers").join(format!("{}.sys", parts[3]))),
        None => None,
    };
    let image = image.ok_or(UNPROTECTED_PROGRAM)?;
    program(&image).map_err(|_| UNPROTECTED_PROGRAM.to_string())
}

/// E5/G2 for one value put back: when it names a program (`named_by`), that
/// program and every path its arguments name must pass `program`, and a folder
/// list every folder `folder`.
fn run_value_restore(
    backup: &ValueBackup,
    windows: &Path,
    variables: &[(String, String)],
    program: &dyn Fn(&Path) -> Result<(), String>,
    folder: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    value_programs_protected(&backup.key, &backup.name, &backup.value, windows, variables, program, folder)
}

/// Script and loader hosts (G2): what they run is in their arguments, so they
/// are put back only with a protected file there.
const HOSTS: &[&str] = &[
    "cmd.exe", "powershell.exe", "pwsh.exe", "wscript.exe", "cscript.exe", "mshta.exe", "rundll32.exe", "regsvr32.exe",
    "java.exe", "javaw.exe", "node.exe", "python.exe", "pythonw.exe", "py.exe", "msiexec.exe", "conhost.exe",
];

/// What a value names (G2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Names {
    /// A command line: a program and its arguments.
    Command,
    /// A `;`-separated list of folders (`App Paths\<exe>` `Path`).
    Folders,
}

/// Which values of a machine-wide key name a program (G2), by the key's path:
/// a service's `ImagePath` and `FailureCommand`, its `Parameters\ServiceDll`
/// and `Performance\Library` (at any depth below `Services\<name>`, any control
/// set); an uninstall entry's `UninstallString`, `QuietUninstallString` and
/// `ModifyPath`; every `Run`/`RunOnce` value; a class's `InprocServer32` and
/// `LocalServer32` default; an `App Paths` entry's default and `Path`.
fn named_by(key: &str, value: &str) -> Option<Names> {
    let lower: Vec<String> = key.split('\\').map(str::to_lowercase).collect();
    let p: Vec<&str> = lower.iter().map(String::as_str).collect();
    let v = value.to_lowercase();
    let control_set = |part: &str| part == "currentcontrolset" || part.starts_with("controlset");
    if p.len() >= 4 && p[0] == "system" && control_set(p[1]) && p[2] == "services" && p[3] != "eventlog" {
        return match (&p[4..], v.as_str()) {
            ([], "imagepath" | "failurecommand") | (["parameters"], "servicedll") | (["performance"], "library") => Some(Names::Command),
            _ => None,
        };
    }
    if p.first() != Some(&"software") {
        return None;
    }
    let rest = match &p[1..] {
        ["wow6432node", rest @ ..] => rest,
        rest => rest,
    };
    match (rest, v.as_str()) {
        (["microsoft", "windows", "currentversion", "uninstall", _], "uninstallstring" | "quietuninstallstring" | "modifypath") => {
            Some(Names::Command)
        }
        (["microsoft", "windows", "currentversion", "run" | "runonce"], _) => Some(Names::Command),
        (["microsoft", "windows", "currentversion", "app paths", _], "") => Some(Names::Command),
        (["microsoft", "windows", "currentversion", "app paths", _], "path") => Some(Names::Folders),
        (["classes", "clsid", guid, "inprocserver32" | "localserver32"] | ["classes", "wow6432node", "clsid", guid, "inprocserver32" | "localserver32"], "")
            if super::leftovers::guard::braced(guid) =>
        {
            Some(Names::Command)
        }
        _ => None,
    }
}

/// A command line's program text and its arguments, as Windows reads them: a
/// quoted program up to its closing quote, an unquoted one up to the end of the
/// first program name (`.exe`, `.dll`…) that ends a word, else the first word;
/// arguments split at spaces outside quotes, quotes removed.
fn split_command(command: &str) -> (String, Vec<String>) {
    let text = command.trim();
    let (program, rest) = if let Some(quoted) = text.strip_prefix('"') {
        match quoted.find('"') {
            Some(end) => (&quoted[..end], &quoted[end + 1..]),
            None => (quoted, ""),
        }
    } else {
        let lower = text.to_ascii_lowercase();
        let ends_word = |end: usize| lower[end..].chars().next().is_none_or(char::is_whitespace);
        let end = [".exe", ".sys", ".dll", ".com", ".bat", ".cmd", ".ocx", ".cpl"]
            .iter()
            .flat_map(|ext| lower.match_indices(ext).map(move |(at, _)| at + ext.len()))
            .filter(|&end| ends_word(end))
            .min()
            .unwrap_or_else(|| text.find(char::is_whitespace).unwrap_or(text.len()));
        (&text[..end], &text[end..])
    };
    let mut arguments = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
                started = true;
            }
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        arguments.push(current);
    }
    (program.to_string(), arguments)
}

/// Every local path an argument names (G2): each `X:\…` in it (alone, or after
/// `=`, `:` or another separator), up to a `;` or quote (and for `rundll32`,
/// its `,entry`). A network path (`\\server\…`) cannot be checked: `Err`.
fn argument_paths(argument: &str, rundll: bool) -> Result<Vec<PathBuf>, ()> {
    let text = argument.trim().trim_matches(['"', '\'']);
    if text.starts_with(r"\\") && !text.starts_with(r"\\?\") {
        return Err(());
    }
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for at in 0..bytes.len().saturating_sub(2) {
        let starts = bytes[at].is_ascii_alphabetic()
            && bytes[at + 1] == b':'
            && matches!(bytes[at + 2], b'\\' | b'/')
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric());
        if !starts {
            continue;
        }
        let rest = &text[at..];
        let mut end = rest.find([';', '"', '\'', '|']).unwrap_or(rest.len());
        if rundll {
            end = end.min(rest.find(',').unwrap_or(rest.len()));
        }
        found.push(PathBuf::from(rest[..end].trim_end()));
    }
    Ok(found)
}

/// G2: a command line put back: the program it starts and every local path its
/// arguments name pass `program`; a script or loader host (`HOSTS`) needs at
/// least one such path. Variables come only from `variables` (G4).
pub(super) fn command_protected(
    command: &str,
    windows: &Path,
    variables: &[(String, String)],
    program: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let refused = || UNPROTECTED_PROGRAM.to_string();
    let expanded = expand_with(command, variables).map_err(|_| refused())?;
    let (exe, arguments) = split_command(&expanded);
    let exe = super::leftovers::system::resolve_image(&exe, windows).ok_or_else(refused)?;
    program(&exe).map_err(|_| refused())?;
    let name = exe.file_name().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut paths = 0;
    for argument in &arguments {
        for path in argument_paths(argument, name == "rundll32.exe").map_err(|()| refused())? {
            program(&path).map_err(|_| refused())?;
            paths += 1;
        }
    }
    if HOSTS.contains(&name.as_str()) && paths == 0 {
        return Err(refused());
    }
    Ok(())
}

/// G2 for one value of a key put back (`named_by`; other values pass).
fn value_programs_protected(
    key: &str,
    name: &str,
    value: &StoredValue,
    windows: &Path,
    variables: &[(String, String)],
    program: &dyn Fn(&Path) -> Result<(), String>,
    folder: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let Some(names) = named_by(key, name) else { return Ok(()) };
    let text = command_text(value).ok_or(UNPROTECTED_PROGRAM)?;
    match names {
        Names::Command => command_protected(&text, windows, variables, program),
        Names::Folders => {
            for entry in text.split(';').map(str::trim).filter(|entry| !entry.is_empty()) {
                let path = expand_with(entry, variables).map_err(|_| UNPROTECTED_PROGRAM.to_string())?;
                let path = inventory::local_path(Path::new(path.trim_end_matches('\\'))).ok_or(UNPROTECTED_PROGRAM)?;
                folder(&path).map_err(|_| UNPROTECTED_PROGRAM.to_string())?;
            }
            Ok(())
        }
    }
}

/// G2: every program a key put back would start (`named_by`, through the
/// whole tree below `key`) passes the checks.
pub(super) fn restored_programs_protected(
    key: &str,
    tree: &KeyTree,
    windows: &Path,
    variables: &[(String, String)],
    program: &dyn Fn(&Path) -> Result<(), String>,
    folder: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let mut pending = vec![(key.to_string(), tree)];
    while let Some((path, node)) = pending.pop() {
        for (name, value) in &node.values {
            value_programs_protected(&path, name, value, windows, variables, program, folder)?;
        }
        for child in &node.children {
            pending.push((format!(r"{path}\{}", child.name), child));
        }
    }
    Ok(())
}

// --------------------------------------------------------------------------- Checks

/// A job id as `history::backups_dir` takes it.
fn valid_job(job_id: &str) -> Result<(), String> {
    let valid = !job_id.is_empty() && job_id.len() <= 100 && job_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if valid { Ok(()) } else { Err("Invalid uninstall job id.".into()) }
}

/// A SID as Windows writes one ("S-1-5-21-…").
fn valid_sid(sid: &str) -> bool {
    sid.len() <= 184
        && sid.strip_prefix("S-1-").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

/// A Registry path: levels that are not empty, with no NUL or other control
/// character, nothing too long.
fn plain_key(key: &str) -> Result<(), String> {
    let valid = !key.is_empty()
        && key.chars().count() <= 1024
        && !key.chars().any(char::is_control)
        && key.split('\\').all(|part| !part.trim().is_empty() && part.chars().count() <= 255);
    if valid { Ok(()) } else { Err("This is not a valid Registry key path. It was kept.".into()) }
}

/// `SYSTEM\CurrentControlSet\Services\EventLog\<log>\<source>…`
fn event_source(lower: &[String]) -> bool {
    lower.len() >= 6 && lower[1] == "currentcontrolset" && lower[2] == "services" && lower[3] == "eventlog"
}

/// A machine-wide key the helper may delete, or with `restoring` put back: one
/// the deny list allows, and under `SYSTEM` only an event log source. A
/// service's own key goes only with the service (`DeleteService`, which checks
/// what it runs); with `restoring`, a service's key may come back from its backup.
pub(super) fn machine_key(key: &str, places: &Places, restoring: bool) -> Result<(), String> {
    plain_key(key)?;
    guard::check_key(Scope::Machine, key, places)?;
    let lower: Vec<String> = key.split('\\').map(str::to_lowercase).collect();
    if lower[0] == "system" && !event_source(&lower) && !(restoring && lower.len() == 4) {
        return Err(format!("{key} is part of a Windows service. A service is removed only as a service."));
    }
    Ok(())
}

/// One machine-wide value the helper may delete or put back: one the deny list
/// allows, never one of a service's settings (a firewall rule comes and goes
/// only as a firewall rule).
pub(super) fn machine_value(key: &str, name: &str, places: &Places) -> Result<(), String> {
    plain_key(key)?;
    if name.is_empty() || name.contains('\0') || name.chars().count() > 2047 {
        return Err("This is not a Registry value MYLE can remove. It was kept.".into());
    }
    guard::check_value(Scope::Machine, key, name, places)?;
    let lower: Vec<String> = key.split('\\').map(str::to_lowercase).collect();
    if lower[0] == "system" && !event_source(&lower) {
        return Err(format!("The value {name} is a Windows service's setting. It was kept."));
    }
    Ok(())
}

/// A service name: one Registry level, plain text.
fn service_name(name: &str) -> Result<(), String> {
    let valid = !name.trim().is_empty()
        && name.chars().count() <= 256
        && name != "."
        && name != ".."
        && !name.chars().any(|c| c.is_control() || matches!(c, '\\' | '/'));
    if valid { Ok(()) } else { Err("This is not a Windows service name.".into()) }
}

const FILTER: &str = "Windows still uses this driver as a device filter, so it was kept.";

/// A service or driver the helper may remove: its key one the deny list allows,
/// and not named in any device class's `UpperFilters`/`LowerFilters` (Windows
/// loads those for every device of the class; without one, devices stop working).
fn service(name: &str, cx: &Context) -> Result<(), String> {
    service_name(name)?;
    guard::check_key(Scope::Machine, &format!(r"SYSTEM\CurrentControlSet\Services\{name}"), cx.places)?;
    let filters = cx
        .filters
        .names()
        .map_err(|e| format!("Windows' device filters could not be read, so it was kept: {e}"))?;
    if filters.iter().any(|filter| filter.trim().eq_ignore_ascii_case(name)) {
        return Err(FILTER.into());
    }
    Ok(())
}

/// A scheduled task's path: absolute (`\Vendor\Task`), each level plain text,
/// no quote or control character, and never inside Windows' own `\Microsoft`.
fn task_path(path: &str) -> Result<(), String> {
    let refused = || Err(format!("{path} is not a scheduled task MYLE can change."));
    let Some(rest) = path.strip_prefix('\\') else { return refused() };
    if path.chars().count() > 1024 || path.chars().any(|c| c.is_control() || c == '"') {
        return refused();
    }
    let parts: Vec<&str> = rest.split('\\').collect();
    // E8: no trailing dot or space either, which Windows drops from a name.
    let plain = |part: &&str| {
        !part.trim().is_empty()
            && *part != "."
            && *part != ".."
            && !part.ends_with(['.', ' '])
            && !part.contains(['/', ':', '*', '?', '<', '>', '|'])
    };
    if !parts.iter().all(plain) || parts[0].eq_ignore_ascii_case("microsoft") {
        return refused();
    }
    Ok(())
}

/// A firewall rule id: plain text, and no wildcard (`Remove-NetFirewallRule
/// -Name` would take `*` as every rule).
fn rule_id(id: &str) -> Result<(), String> {
    let valid = !id.trim().is_empty()
        && id.chars().count() <= 2047
        && !id.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '[' | ']' | '`'));
    if valid { Ok(()) } else { Err("This is not a firewall rule MYLE can change.".into()) }
}

/// A firewall rule's raw text (`v2.31|Action=Allow|…`).
fn rule_data(data: &str) -> Result<(), String> {
    let valid = !data.is_empty() && data.len() <= 64 << 10 && data.contains('|') && !data.chars().any(char::is_control);
    if valid { Ok(()) } else { Err("This is not a firewall rule MYLE can restore.".into()) }
}

const NOT_OURS: &str = "The backup is not in MYLE's backups folder. It was not used.";

/// A backup file of the helper's: `<backups>\<job id>\<32 hex digits>.<extension>`
/// exactly as written, an existing plain file, reached through no junction or
/// link (it or any folder above it).
pub(super) fn backup_file(file: &Path, root: &Path, extension: &str) -> Result<(), String> {
    if inventory::local_path(root).is_none() || !inventory::within(file, root) {
        return Err(NOT_OURS.into());
    }
    let rest: Vec<Component> = file.components().skip(root.components().count()).collect();
    let [Component::Normal(job), Component::Normal(name)] = rest.as_slice() else {
        return Err(NOT_OURS.into());
    };
    let named = name.to_str().and_then(|name| name.strip_suffix(&format!(".{extension}"))).is_some_and(|stem| {
        stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    });
    if !named || job.to_str().is_none_or(|job| valid_job(job).is_err()) {
        return Err(NOT_OURS.into());
    }
    for part in file.ancestors().filter(|p| p.has_root()) {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        match std::fs::symlink_metadata(part) {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err("The backup is reached through a junction or link. It was not used.".into());
            }
            Ok(meta) if part == file && !meta.is_file() => return Err(NOT_OURS.into()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Err("The backup is no longer there.".into()),
            Err(e) => return Err(format!("Could not read the backup: {e}")),
        }
    }
    Ok(())
}

/// B3: a machine-wide key backup is written back only when it is the backup of
/// `expected`, the key is one the helper puts back (`machine_key`: a service's
/// own key, never its settings alone), and the deny list allows every key below
/// it and every value in them.
fn check_key_backup(backup: &KeyBackup, expected: &str, places: &Places) -> Result<(), String> {
    check_key_backup_with(
        backup,
        expected,
        &|key| guard::check_key(Scope::Machine, key, places),
        &|key, name| guard::check_value(Scope::Machine, key, name, places),
    )?;
    machine_key(&backup.key, places, true)
}

fn check_key_backup_with(
    backup: &KeyBackup,
    expected: &str,
    key_allowed: &dyn Fn(&str) -> Result<(), String>,
    value_allowed: &dyn Fn(&str, &str) -> Result<(), String>,
) -> Result<(), String> {
    if backup.key != expected {
        return Err("The backup is not the one made for this key. It was not used.".into());
    }
    key_allowed(&backup.key)?;
    let mut pending = vec![(backup.key.clone(), &backup.tree)];
    while let Some((path, node)) = pending.pop() {
        if path != backup.key {
            key_allowed(&path)?;
        }
        // The default value (no name) is the key's own, judged with the key.
        for (name, _) in node.values.iter().filter(|(name, _)| !name.is_empty()) {
            value_allowed(&path, name)?;
        }
        for child in &node.children {
            pending.push((format!(r"{path}\{}", child.name), child));
        }
    }
    Ok(())
}

// --------------------------------------------------------------------------- Device filters

/// The drivers every device class names in `UpperFilters` and `LowerFilters`
/// (a trait so tests can give their own).
pub(super) trait ClassFilters {
    fn names(&self) -> Result<Vec<String>, String>;
}

/// `HKLM\SYSTEM\CurrentControlSet\Control\Class\*`, read with `safe_values`.
/// Anything that cannot be read is an error: the driver is then kept.
struct LiveFilters;

impl ClassFilters for LiveFilters {
    fn names(&self) -> Result<Vec<String>, String> {
        use winreg::enums::{KEY_READ, KEY_WOW64_64KEY, RegType};
        let classes = Scope::Machine
            .key()
            .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Class", KEY_READ | KEY_WOW64_64KEY)
            .map_err(|e| e.to_string())?;
        let mut names = Vec::new();
        for class in classes.enum_keys() {
            let class = class.map_err(|e| e.to_string())?;
            let open = classes.open_subkey_with_flags(&class, KEY_READ).map_err(|e| format!("{class}: {e}"))?;
            for value in super::leftovers::safe_values(&open)? {
                let (name, raw) = value.map_err(|e| format!("{class}: {e}"))?;
                if !(name.eq_ignore_ascii_case("UpperFilters") || name.eq_ignore_ascii_case("LowerFilters")) {
                    continue;
                }
                if !matches!(raw.vtype, RegType::REG_MULTI_SZ | RegType::REG_SZ) {
                    return Err(format!("{class}: {name} is not a list of names."));
                }
                names.extend(utf16_strings(&raw.bytes));
            }
        }
        Ok(names)
    }
}

/// The NUL-separated strings of Registry text (`REG_SZ`, `REG_MULTI_SZ`).
fn utf16_strings(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    units.split(|&unit| unit == 0).filter(|part| !part.is_empty()).map(String::from_utf16_lossy).collect()
}

/// The text of a `REG_SZ` value, up to its NUL.
fn text_of(value: &StoredValue) -> Option<String> {
    let raw = value.raw_value().ok()?;
    (raw.vtype == winreg::enums::RegType::REG_SZ).then(|| utf16_strings(&raw.bytes).into_iter().next().unwrap_or_default())
}

// --------------------------------------------------------------------------- The helper's backups folder (E2)

/// `%ProgramData%`, as Windows' Known Folders name it (never the environment,
/// which the user's programs could set), on a local drive.
fn program_data() -> Result<PathBuf, String> {
    use windows_sys::Win32::UI::Shell::FOLDERID_ProgramData;
    crate::storage::known_folder(&FOLDERID_ProgramData)
        .and_then(|path| inventory::local_path(&path))
        .ok_or_else(|| "Windows could not locate ProgramData, so nothing was changed.".to_string())
}

/// The helper's own folder, `%ProgramData%\MYLE`: made by it and changeable by
/// administrators only. The deny list keeps every scanner out of it.
pub(crate) fn admin_folder() -> Result<PathBuf, String> {
    Ok(program_data()?.join("MYLE"))
}

// --------------------------------------------------------------------------- The helper's environment (G4)

/// The Windows folder as Windows names it (`GetWindowsDirectoryW`), never from
/// the environment.
fn windows_directory() -> Result<PathBuf, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetWindowsDirectoryW;
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer and its length match.
    let length = unsafe { GetWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err("Windows could not name its own folder.".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])))
}

/// The helper's own temporary folder, `%ProgramData%\MYLE\uninstall-backups\temp`
/// (administrators only): what its children get as `TEMP` and `TMP`.
fn helper_temp() -> Result<PathBuf, String> {
    Ok(admin_folder()?.join("uninstall-backups").join("temp"))
}

/// G4: the variables the helper gives every program it starts, and the only
/// ones it expands in what it checks: none of them from the user's
/// environment (a user's `COR_PROFILER` or `PSModulePath` must never reach an
/// administrator's process). Windows' folders from Windows itself, `PATH`
/// System32's own folders, `PSModulePath` Windows PowerShell's own modules.
pub(crate) fn system_variables() -> Result<Vec<(String, String)>, String> {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_ProgramFiles, FOLDERID_ProgramFilesCommon, FOLDERID_ProgramFilesCommonX64, FOLDERID_ProgramFilesCommonX86,
        FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86,
    };
    let known = |id, name: &str| {
        crate::storage::known_folder(id).ok_or_else(|| format!("Windows could not locate {name}, so nothing was changed."))
    };
    let windows = windows_directory()?;
    let system32 = crate::apps::process::system32("");
    let system32 = system32.to_string_lossy().trim_end_matches('\\').to_string();
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let drive: String = text(windows.clone()).chars().take(2).collect();
    let data = text(program_data()?);
    let temp = text(helper_temp()?);
    Ok(vec![
        ("SystemRoot".into(), text(windows.clone())),
        ("windir".into(), text(windows)),
        ("SystemDrive".into(), drive),
        ("ProgramData".into(), data.clone()),
        ("ALLUSERSPROFILE".into(), data),
        ("ProgramFiles".into(), text(known(&FOLDERID_ProgramFiles, "Program Files")?)),
        ("ProgramW6432".into(), text(known(&FOLDERID_ProgramFilesX64, "Program Files")?)),
        ("ProgramFiles(x86)".into(), text(known(&FOLDERID_ProgramFilesX86, "Program Files (x86)")?)),
        ("CommonProgramFiles".into(), text(known(&FOLDERID_ProgramFilesCommon, "Common Files")?)),
        ("CommonProgramW6432".into(), text(known(&FOLDERID_ProgramFilesCommonX64, "Common Files")?)),
        ("CommonProgramFiles(x86)".into(), text(known(&FOLDERID_ProgramFilesCommonX86, "Common Files (x86)")?)),
        ("ComSpec".into(), format!(r"{system32}\cmd.exe")),
        ("PATH".into(), format!(r"{system32};{system32}\Wbem;{system32}\WindowsPowerShell\v1.0")),
        ("TEMP".into(), temp.clone()),
        ("TMP".into(), temp),
        ("PSModulePath".into(), text(crate::debloat::helper::ps_home().join("Modules"))),
    ])
}

/// `system_variables`, with the helper's temporary folder made (administrators
/// only): the environment of every program the helper starts.
pub(crate) fn child_environment() -> Result<Vec<(String, String)>, String> {
    let ours = admin_folder()?;
    let _held = hold_backups_folder(&helper_temp()?, &ours, None, true)?;
    system_variables()
}

/// A program the helper starts (G4): hidden, and with `environment` only,
/// nothing of the helper's own (`env_clear`).
pub(crate) fn system_command(program: impl AsRef<std::ffi::OsStr>, environment: &[(String, String)]) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .creation_flags(crate::apps::process::CREATE_NO_WINDOW);
    command
}

/// G4: `%NAME%` replaced from `variables` (names compared without regard to
/// case); a name it does not know is refused. A `%` that does not open a name
/// (`%1`, `100%`) stays as it is.
pub(super) fn expand_with(text: &str, variables: &[(String, String)]) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let name = after.find('%').map(|end| &after[..end]).filter(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')' | '-' | '.'))
        });
        let Some(name) = name else {
            out.push_str(&rest[..=start]);
            rest = after;
            continue;
        };
        let value = variables
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("It names %{name}%, which MYLE does not expand, so it was kept."))?;
        out.push_str(&rest[..start]);
        out.push_str(&value.1);
        rest = &after[name.len() + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `expand_with` the helper's own variables (`system_variables`).
fn expand_system(text: &str) -> Result<String, String> {
    expand_with(text, &system_variables()?)
}

/// The helper's backups for one account: `%ProgramData%\MYLE\uninstall-backups\<SID>`.
fn admin_backups_root(sid: &str) -> Result<PathBuf, String> {
    if !valid_sid(sid) {
        return Err("Your Windows account was not found, so nothing was changed.".into());
    }
    Ok(admin_folder()?.join("uninstall-backups").join(sid))
}

pub(super) const NOT_PROTECTED: &str =
    "MYLE's administrator backups folder is not protected (or a folder on the way is a link), so nothing was changed.";

/// Holds every folder from the drive's root down to `dir` (with
/// `removal::hold_folder`: listed, never shared for deletion, never a link),
/// and checks each: Windows' folders on the way only administrators may
/// rename or empty, and the helper's own (`ours` and below) only
/// administrators may change at all and own. With `create`, a missing folder
/// of the helper's own is made with that protection first: administrators
/// only, and below `uninstall-backups\<account>` read for that account. A
/// folder of the helper's own someone else made first (anyone may add folders
/// to ProgramData) is moved aside through its own handle, untouched, and a new
/// one made (G6).
fn hold_backups_folder(dir: &Path, ours: &Path, account: Option<&str>, create: bool) -> Result<Vec<std::fs::File>, String> {
    let readable = account.map(|account| ours.join("uninstall-backups").join(account));
    let reader = |folder: &Path| account.filter(|_| readable.as_ref().is_some_and(|readable| inventory::within(folder, readable)));
    let chain: Vec<&Path> = dir.ancestors().filter(|p| p.has_root()).collect();
    let mut held = Vec::with_capacity(chain.len());
    for folder in chain.into_iter().rev() {
        let own = inventory::within(folder, ours);
        if own && create && std::fs::symlink_metadata(folder).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            protected::create_folder(folder, reader(folder))?;
        }
        let (mask, installer) = if own { (protected::CHANGES | protected::MOVES, false) } else { (protected::MOVES, true) };
        let checked = protected::folder_only_administrators(folder, mask, installer);
        if own && create && checked.is_err() && protected::rename_aside(folder).is_ok() {
            protected::create_folder(folder, reader(folder))?;
        }
        held.push(removal::hold_folder(folder).ok_or(NOT_PROTECTED)?);
        protected::folder_only_administrators(folder, mask, installer).map_err(|_| NOT_PROTECTED.to_string())?;
    }
    Ok(held)
}

/// The helper's backups: files in its admin-only folder (`hold_backups_folder`),
/// created owned by Administrators with the app's account allowed only to read
/// them, opened and deleted only through their handles, and taken back only
/// while they still are so (`protected`). Every folder used is held until the
/// store is dropped, at the end of the request.
pub(super) struct AdminBackups<'a> {
    /// `%ProgramData%\MYLE\uninstall-backups\<SID>`.
    root: &'a Path,
    /// The job a removal writes for; `None` for a restore.
    job_id: Option<&'a str>,
    account: &'a str,
    held: std::cell::RefCell<Vec<std::fs::File>>,
}

impl AdminBackups<'_> {
    /// Holds and checks every folder down to `dir` for the rest of the request.
    fn hold(&self, dir: &Path, create: bool) -> Result<(), String> {
        // `<ours>\uninstall-backups\<SID>`
        let ours = self.root.parent().and_then(Path::parent).ok_or(NOT_PROTECTED)?;
        let folders = hold_backups_folder(dir, ours, Some(self.account), create)?;
        self.held.borrow_mut().extend(folders);
        Ok(())
    }

    /// A backup file of this store with its bytes (at most `max`), held open
    /// so nothing can change or replace it while it is used.
    fn open(&self, file: &Path, max: u64) -> Result<(std::fs::File, Vec<u8>), String> {
        let extension = file.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        if !matches!(extension, "json" | "xml") {
            return Err(NOT_OURS.into());
        }
        backup_file(file, self.root, extension)?;
        self.hold(file.parent().ok_or(NOT_OURS)?, false)?;
        protected::open(file, max)
    }
}

impl Backups for AdminBackups<'_> {
    fn create(&self, extension: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let job_id = self.job_id.ok_or("There is no job to keep the backup with.")?;
        valid_job(job_id)?;
        if !valid_sid(self.account) {
            return Err("Your Windows account was not found.".into());
        }
        let dir = self.root.join(job_id);
        self.hold(&dir, true)?;
        let file = dir.join(format!("{}.{extension}", uuid::Uuid::new_v4().simple()));
        protected::create(&file, bytes, self.account)?;
        Ok(file)
    }

    fn read(&self, file: &Path, max: u64) -> Result<Vec<u8>, String> {
        self.open(file, max).map(|(_, bytes)| bytes)
    }

    /// Through its handle, never by its path: only a file of this store, with
    /// one name, that the helper made.
    fn discard(&self, file: &Path) {
        let extension = file.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        let ours = matches!(extension, "json" | "xml") && backup_file(file, self.root, extension).is_ok();
        if ours && file.parent().is_some_and(|dir| self.hold(dir, false).is_ok()) {
            let _ = protected::delete(file);
        }
    }
}

/// Files only Administrators (and SYSTEM) can change.
mod protected {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::Path;
    use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation, DACL_SECURITY_INFORMATION, GetAce,
        GetAclInformation, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, WinBuiltinAdministratorsSid, WinLocalSystemSid,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, DELETE, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileDispositionInfo, GetFileInformationByHandle, READ_CONTROL, SetFileInformationByHandle,
    };

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const ACCESS_DENIED_ACE_TYPE: u8 = 1;
    /// An entry only what the object holds inherits; it does not apply to the object.
    const INHERIT_ONLY_ACE: u8 = 0x08;
    /// `NT SERVICE\TrustedInstaller`, which owns Windows' own folders.
    const TRUSTED_INSTALLER: &str = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
    /// Rights that change a file's contents or its security: write data,
    /// append, write extended attributes, WRITE_DAC, WRITE_OWNER, GENERIC_ALL,
    /// GENERIC_WRITE, MAXIMUM_ALLOWED.
    pub(super) const CHANGES: u32 = 0x2 | 0x4 | 0x10 | 0x4_0000 | 0x8_0000 | 0x1000_0000 | 0x4000_0000 | 0x0200_0000;
    /// Rights that let one rename or delete a folder or what it holds, or
    /// change who may: DELETE, FILE_DELETE_CHILD, WRITE_DAC, WRITE_OWNER,
    /// GENERIC_ALL, MAXIMUM_ALLOWED. (Adding files and folders is not one.)
    pub(super) const MOVES: u32 = 0x1_0000 | 0x40 | 0x4_0000 | 0x8_0000 | 0x1000_0000 | 0x0200_0000;

    /// A security descriptor made from SDDL, freed when dropped.
    pub(super) struct Descriptor(pub(super) PSECURITY_DESCRIPTOR);

    impl Descriptor {
        pub(super) fn from_sddl(sddl: &str) -> Result<Self, String> {
            let wide: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
            let mut descriptor = std::ptr::null_mut();
            // SAFETY: `wide` is NUL-terminated; the descriptor is freed on drop.
            let made = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(), SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut())
            };
            if made == 0 || descriptor.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(Self(descriptor))
        }
    }

    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
            unsafe { LocalFree(self.0) };
        }
    }

    /// The security the helper gives its backups: owned by Administrators,
    /// full control for SYSTEM and Administrators, read for the app's account,
    /// nothing inherited.
    pub(super) fn sddl(account: &str) -> String {
        format!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;{account})")
    }

    /// Creates `file` (never over an existing one) with that security, holding
    /// `bytes` on disk. Needs administrator rights (only an administrator may
    /// make Administrators a file's owner).
    pub(super) fn create(file: &Path, bytes: &[u8], account: &str) -> Result<(), String> {
        let descriptor = Descriptor::from_sddl(&sddl(account))?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated; `attributes` and its descriptor live across the call.
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE | DELETE,
                FILE_SHARE_READ,
                &attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(format!("The backup could not be made: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: a handle CreateFileW just opened, owned from here on.
        let mut out = unsafe { File::from_raw_handle(handle) };
        let written = out
            .write_all(bytes)
            .and_then(|()| out.sync_all())
            .map_err(|e| format!("The backup could not be written: {e}"))
            .and_then(|()| trusted_file(&out));
        if let Err(e) = written {
            // Through the handle that made it: never by its path.
            let _ = delete_through(&out);
            return Err(e);
        }
        Ok(())
    }

    /// Deletes the file an open handle (with DELETE access) names.
    fn delete_through(file: &File) -> std::io::Result<()> {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the handle is open; `info` is the documented structure for the class.
        let set = unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const info).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if set == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }

    /// The file's attributes and its number of names, from its handle.
    fn file_info(file: &File) -> std::io::Result<BY_HANDLE_FILE_INFORMATION> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open; `info` receives the answer.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(info)
    }

    /// E2: deletes a backup the helper made, through its own handle (opened as
    /// itself, never through a link): only a plain file with a single name and
    /// the helper's security.
    pub(super) fn delete(file: &Path) -> Result<(), String> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES | READ_CONTROL)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(file)
            .map_err(|e| e.to_string())?;
        let info = file_info(&opened).map_err(|e| e.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 || info.nNumberOfLinks != 1 {
            return Err(super::NOT_OURS.into());
        }
        trusted_file(&opened)?;
        delete_through(&opened).map_err(|e| e.to_string())
    }

    /// G6: moves a folder someone other than an administrator made where the
    /// helper's own must be (`<name>.squatted-<uuid>` beside it), through its
    /// own handle: opened as itself (never a link), its owner checked, and
    /// renamed. Its owner, permissions and contents are never touched; one an
    /// administrator owns is never moved.
    pub(super) fn rename_aside(folder: &Path) -> Result<std::path::PathBuf, String> {
        use windows_sys::Win32::Storage::FileSystem::{FILE_RENAME_INFO, FileRenameInfo};
        let opened = std::fs::OpenOptions::new()
            .access_mode(DELETE | READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder)
            .map_err(|e| e.to_string())?;
        let info = file_info(&opened).map_err(|e| e.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
            return Err(super::NOT_PROTECTED.into());
        }
        let descriptor = security_of(&opened)?;
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY: a descriptor GetSecurityInfo returned.
        let read = unsafe { GetSecurityDescriptorOwner(descriptor.0, &mut owner, &mut defaulted) } != 0;
        if !read || owner.is_null() || administrator(owner, true) {
            return Err(super::NOT_PROTECTED.into());
        }
        let name = folder.file_name().ok_or(super::NOT_PROTECTED)?.to_string_lossy().into_owned();
        let aside = folder.with_file_name(format!("{name}.squatted-{}", uuid::Uuid::new_v4().simple()));
        let wide: Vec<u16> = aside.as_os_str().encode_wide().collect();
        // FILE_RENAME_INFO with the new name in place of its one-character array.
        let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
        let size = header + (wide.len() + 1) * 2;
        let mut buffer = vec![0u64; size.div_ceil(8)];
        // SAFETY: the buffer holds the header and the name, u64-aligned; the
        // fields are written in place before the call.
        let renamed = unsafe {
            let rename = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
            (*rename).Anonymous.ReplaceIfExists = false;
            (*rename).RootDirectory = std::ptr::null_mut();
            (*rename).FileNameLength = (wide.len() * 2) as u32;
            std::ptr::copy_nonoverlapping(wide.as_ptr(), (&raw mut (*rename).FileName).cast::<u16>(), wide.len());
            SetFileInformationByHandle(opened.as_raw_handle(), FileRenameInfo, buffer.as_ptr().cast(), size as u32)
        };
        if renamed == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(aside)
    }

    /// E2: makes one of the helper's own folders: owned by Administrators,
    /// full control for SYSTEM and Administrators only, plus read for
    /// `reader` when given; nothing inherited. A folder that is there already
    /// is left as it is (`folder_only_administrators` judges it).
    pub(super) fn create_folder(folder: &Path, reader: Option<&str>) -> Result<(), String> {
        let sddl = match reader {
            Some(account) => format!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;{account})"),
            None => "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)".to_string(),
        };
        let descriptor = Descriptor::from_sddl(&sddl)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: 0,
        };
        let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated; `attributes` and its descriptor live across the call.
        if unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) } == 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(format!("The backups folder could not be made, so nothing was changed: {error}"));
            }
        }
        Ok(())
    }

    /// A folder (opened as itself) whose owner and permissions let only
    /// administrators do what `mask` names (`only_administrators`).
    pub(super) fn folder_only_administrators(folder: &Path, mask: u32, installer: bool) -> Result<(), String> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(folder)
            .map_err(|e| e.to_string())?;
        let info = file_info(&opened).map_err(|e| e.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
            return Err(super::NOT_PROTECTED.into());
        }
        let descriptor = security_of(&opened)?;
        // SAFETY: a descriptor GetSecurityInfo returned.
        unsafe { only_administrators(descriptor.0, mask, installer) }.map_err(str::to_string)
    }

    /// The owner and permissions of an open file or folder.
    fn security_of(file: &File) -> Result<Descriptor, String> {
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the handle is open with READ_CONTROL; the descriptor is freed on drop.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || descriptor.is_null() {
            return Err(format!("Could not read the permissions: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
        Ok(Descriptor(descriptor))
    }

    const MOVABLE_ITEM: &str =
        "Someone other than an administrator could replace it, so it is not removed when Windows restarts.";

    /// E6: the item a restart would delete: opened as itself (never through a
    /// link), a single name, owned by an administrator (or TrustedInstaller),
    /// and nobody else may rename, delete or change who may.
    pub(super) fn item_protected(path: &Path) -> Result<(), String> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| MOVABLE_ITEM.to_string())?;
        let info = file_info(&opened).map_err(|_| MOVABLE_ITEM.to_string())?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(MOVABLE_ITEM.into());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 && info.nNumberOfLinks != 1 {
            return Err("It has more than one name, so it is not removed when Windows restarts.".into());
        }
        let descriptor = security_of(&opened).map_err(|_| MOVABLE_ITEM.to_string())?;
        // G6: a folder no one else may add to either (it must be empty to go).
        let mask = if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 { MOVES | CHANGES } else { MOVES };
        // SAFETY: a descriptor GetSecurityInfo returned.
        unsafe { only_administrators(descriptor.0, mask, true) }.map_err(|_| MOVABLE_ITEM.to_string())
    }

    /// E5: a program a restore would start: there, a plain file (Windows' own
    /// have a second name in WinSxS: names are not counted), owned by an
    /// administrator, SYSTEM or TrustedInstaller, nobody else may change,
    /// replace or rename it, and no folder on the way may be renamed by anyone
    /// else (`only_administrators_can_move`).
    pub(super) fn program_protected(path: &Path) -> Result<(), String> {
        const UNPROTECTED: &str = super::UNPROTECTED_PROGRAM;
        let opened = std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| UNPROTECTED.to_string())?;
        let info = file_info(&opened).map_err(|_| UNPROTECTED.to_string())?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(UNPROTECTED.into());
        }
        let descriptor = security_of(&opened).map_err(|_| UNPROTECTED.to_string())?;
        // SAFETY: a descriptor GetSecurityInfo returned.
        unsafe { only_administrators(descriptor.0, CHANGES | MOVES, true) }.map_err(|_| UNPROTECTED.to_string())?;
        only_administrators_can_move(path).map_err(|_| UNPROTECTED.to_string())
    }

    /// G2: a folder a restore would let programs load from (`App Paths`
    /// `Path`): there, owned by an administrator (or TrustedInstaller), nobody
    /// else may add to it, change, rename or re-permission it, and no folder on
    /// the way may be renamed by anyone else.
    pub(super) fn folder_protected(path: &Path) -> Result<(), String> {
        folder_only_administrators(path, CHANGES | MOVES, true).map_err(|_| super::UNPROTECTED_PROGRAM.to_string())?;
        only_administrators_can_move(&path.join("x")).map_err(|_| super::UNPROTECTED_PROGRAM.to_string())
    }

    /// Whether `NT SERVICE\TrustedInstaller` owns the file: Windows' own.
    pub(super) fn owned_by_trusted_installer(path: &Path) -> Result<bool, String> {
        let opened = std::fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|e| e.to_string())?;
        let descriptor = security_of(&opened)?;
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY: a descriptor GetSecurityInfo returned.
        if unsafe { GetSecurityDescriptorOwner(descriptor.0, &mut owner, &mut defaulted) } == 0 || owner.is_null() {
            return Err("The file's owner could not be read.".into());
        }
        Ok(sid_text(owner).as_deref() == Some(TRUSTED_INSTALLER))
    }

    /// Opens a backup the helper made (a plain file with one name and its
    /// security) for reading, with nobody else allowed to write to it or
    /// delete it while the handle is held; its bytes, at most `max`.
    pub(super) fn open(file: &Path, max: u64) -> Result<(File, Vec<u8>), String> {
        let opened = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(file)
            .map_err(|e| format!("Could not read the backup: {e}"))?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open; `info` receives the answer.
        let read = unsafe { GetFileInformationByHandle(opened.as_raw_handle(), &mut info) } != 0;
        if !read || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 || info.nNumberOfLinks != 1 {
            return Err(super::NOT_OURS.into());
        }
        trusted_file(&opened)?;
        let mut bytes = Vec::new();
        (&opened).take(max + 1).read_to_end(&mut bytes).map_err(|e| format!("Could not read the backup: {e}"))?;
        if bytes.len() as u64 > max {
            return Err("The backup is too large to restore.".into());
        }
        Ok((opened, bytes))
    }

    /// `trusted` for an open file.
    fn trusted_file(file: &File) -> Result<(), String> {
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the handle is open with READ_CONTROL; the descriptor is freed below.
        let status = unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 || descriptor.is_null() {
            return Err(format!("Could not read the backup's permissions: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
        let descriptor = Descriptor(descriptor);
        // SAFETY: a descriptor GetSecurityInfo returned.
        unsafe { trusted(descriptor.0) }
    }

    /// Administrators or SYSTEM; with `installer`, TrustedInstaller too.
    fn administrator(sid: PSID, installer: bool) -> bool {
        // SAFETY: `sid` points into a live security descriptor.
        let known = unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0 || IsWellKnownSid(sid, WinLocalSystemSid) != 0 };
        known || (installer && sid_text(sid).as_deref() == Some(TRUSTED_INSTALLER))
    }

    /// "S-1-5-…".
    fn sid_text(sid: PSID) -> Option<String> {
        let mut text = std::ptr::null_mut();
        // SAFETY: `sid` is valid; the text Windows allocates is freed below.
        unsafe {
            if ConvertSidToStringSidW(sid, &mut text) == 0 || text.is_null() {
                return None;
            }
            let length = (0..).take_while(|&at| *text.add(at) != 0).count();
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
            LocalFree(text.cast());
            Some(sid)
        }
    }

    /// Whether, by `descriptor`, only administrators (with `installer`,
    /// TrustedInstaller too) own its object and may do to it what `mask`
    /// names; `Err` says which of the two fails. Entries that only what the
    /// object holds inherits do not count; anything but plain allow and deny
    /// entries does, as a refusal.
    ///
    /// # Safety
    /// `descriptor` is a valid security descriptor.
    pub(super) unsafe fn only_administrators(descriptor: PSECURITY_DESCRIPTOR, mask: u32, installer: bool) -> Result<(), &'static str> {
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted = 0;
        // SAFETY (whole block): the caller's descriptor; every ACE pointer GetAce returns points into its DACL.
        unsafe {
            if GetSecurityDescriptorOwner(descriptor, &mut owner, &mut defaulted) == 0 || owner.is_null() || !administrator(owner, installer) {
                return Err("its owner");
            }
            let (mut present, mut dacl): (_, *mut ACL) = (0, std::ptr::null_mut());
            if GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) == 0 || present == 0 || dacl.is_null() {
                return Err("its permissions");
            }
            let mut size = ACL_SIZE_INFORMATION::default();
            if GetAclInformation(dacl, (&raw mut size).cast(), size_of::<ACL_SIZE_INFORMATION>() as u32, AclSizeInformation) == 0 {
                return Err("its permissions");
            }
            for index in 0..size.AceCount {
                let mut ace = std::ptr::null_mut();
                if GetAce(dacl, index, &mut ace) == 0 || ace.is_null() {
                    return Err("its permissions");
                }
                let header = std::ptr::read_unaligned(ace.cast::<ACE_HEADER>());
                if header.AceFlags & INHERIT_ONLY_ACE != 0 {
                    continue;
                }
                match header.AceType {
                    ACCESS_DENIED_ACE_TYPE => {}
                    ACCESS_ALLOWED_ACE_TYPE => {
                        let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
                        let rights = std::ptr::read_unaligned(&raw const (*allowed).Mask);
                        let sid: PSID = (&raw mut (*allowed).SidStart).cast();
                        if rights & mask != 0 && !administrator(sid, installer) {
                            return Err("its permissions");
                        }
                    }
                    // Conditional, object and callback entries: never MYLE's.
                    _ => return Err("its permissions"),
                }
            }
        }
        Ok(())
    }

    /// Whether a backup's security is what the helper gives its own: owned by
    /// Administrators (or SYSTEM), and nobody else allowed to change it or its
    /// security. A program of the user's can make neither.
    ///
    /// # Safety
    /// `descriptor` is a valid security descriptor.
    pub(super) unsafe fn trusted(descriptor: PSECURITY_DESCRIPTOR) -> Result<(), String> {
        // SAFETY: the caller's descriptor.
        unsafe { only_administrators(descriptor, CHANGES, false) }
            .map_err(|what| format!("The backup was not made by MYLE's administrator helper ({what}). It was not used."))
    }

    const MOVABLE: &str = "Someone other than an administrator could rename a folder on the way to it, so it is not removed when Windows restarts.";

    /// Windows deletes a file scheduled for its next start by its path, with
    /// the system's own rights, before anyone signs in: were a folder on the
    /// way one the user may rename or delete (or empty), it could be swapped
    /// for a link to Windows' own files by then. So every folder from the
    /// drive's root down to the file's own must be a plain folder owned by an
    /// administrator (or TrustedInstaller) that only they may rename, delete,
    /// empty or change the permissions of.
    pub(super) fn only_administrators_can_move(path: &Path) -> Result<(), String> {
        let folders: Vec<&Path> = path.ancestors().skip(1).filter(|p| p.has_root()).collect();
        if folders.is_empty() {
            return Err(MOVABLE.into());
        }
        for folder in folders {
            let opened = std::fs::OpenOptions::new()
                .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(folder)
                .map_err(|_| MOVABLE.to_string())?;
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // SAFETY: the handle is open; `info` receives the answer.
            let read = unsafe { GetFileInformationByHandle(opened.as_raw_handle(), &mut info) } != 0;
            if !read || info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY {
                return Err(MOVABLE.into());
            }
            let mut descriptor = std::ptr::null_mut();
            // SAFETY: the handle is open with READ_CONTROL; the descriptor is freed on drop.
            let status = unsafe {
                GetSecurityInfo(
                    opened.as_raw_handle(),
                    SE_FILE_OBJECT,
                    OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    &mut descriptor,
                )
            };
            if status != 0 || descriptor.is_null() {
                return Err(MOVABLE.into());
            }
            let descriptor = Descriptor(descriptor);
            // SAFETY: a descriptor GetSecurityInfo returned.
            unsafe { only_administrators(descriptor.0, MOVES, true) }.map_err(|_| MOVABLE.to_string())?;
        }
        Ok(())
    }
}

// --------------------------------------------------------------------------- Services and drivers

mod services {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_MARKED_FOR_DELETE};
    use windows_sys::Win32::Storage::FileSystem::DELETE;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, ControlService, DeleteService, EnumDependentServicesW, OpenSCManagerW, OpenServiceW,
        QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_ENUMERATE_DEPENDENTS,
        SERVICE_QUERY_STATUS, SERVICE_STATE_ALL, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
    };

    /// Kernel, file system, adapter and recognizer drivers (`Type`).
    const DRIVER_TYPES: u32 = 0xF;
    /// How long a service is given to stop.
    const STOP_WAIT: Duration = Duration::from_secs(10);

    /// A service manager handle, closed when dropped.
    struct Handle(SC_HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle OpenSCManagerW or OpenServiceW returned.
            unsafe { CloseServiceHandle(self.0) };
        }
    }

    /// A service's registration as it is now: `Type`, `Start` and `ImagePath`.
    #[derive(Clone, Debug, Default)]
    pub(in super::super) struct Config {
        pub kind: u32,
        pub start: u32,
        pub image: Option<String>,
    }

    /// The service's registration, read through every level of its key as
    /// itself (E1); `None` when it is not there.
    fn registered(key: &str) -> Result<Option<Config>, String> {
        use winreg::enums::KEY_READ;
        let open = match removal::open_key(KeyAt { hive: Scope::Machine, view: View::Registry64, key }, None, KEY_READ) {
            Ok(Some(open)) => open.key,
            Ok(None) => return Ok(None),
            Err(e) => return Err(e_text(e, "Could not read the service")),
        };
        let kind: u32 = open.get_value("Type").map_err(|_| "The service's type could not be read, so it was kept.")?;
        let start: u32 = open.get_value("Start").map_err(|_| "The service's start could not be read, so it was kept.")?;
        let image = match open.get_value::<String, _>("ImagePath") {
            Ok(image) => Some(image),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(_) => return Err("The service's program could not be read, so it was kept.".into()),
        };
        Ok(Some(Config { kind, start, image }))
    }

    /// A Registry refusal as text.
    fn e_text(e: removal::KeyError, what: &str) -> String {
        match e {
            removal::KeyError::Linked(message) => message.into(),
            removal::KeyError::Os(e) => format!("{what}: {e}"),
        }
    }

    /// The values the service's key holds now, read as `registered` reads
    /// (`None`: no such service): what a restore checks first (E5).
    pub(in super::super) fn live_values(key: &str) -> Result<Option<Vec<(String, StoredValue)>>, String> {
        use winreg::enums::KEY_READ;
        let open = match removal::open_key(KeyAt { hive: Scope::Machine, view: View::Registry64, key }, None, KEY_READ) {
            Ok(Some(open)) => open.key,
            Ok(None) => return Ok(None),
            Err(e) => return Err(e_text(e, "Could not read the service")),
        };
        let mut values = Vec::new();
        for value in super::super::leftovers::safe_values(&open)? {
            let (name, raw) = value.map_err(|e| e.to_string())?;
            values.push((name, StoredValue::from(raw)));
        }
        Ok(Some(values))
    }

    /// E3: the program a service runs, when MYLE may remove it: never a
    /// shared-process (`svchost`) service, a boot or system-start one, one
    /// whose program TrustedInstaller owns, or one whose program is in Windows'
    /// own folders, except a demand- or auto-start third-party driver's own
    /// `System32\drivers\<file>.sys`. `owned_by_installer` says whether
    /// TrustedInstaller owns a file.
    pub(in super::super) fn allowed(
        config: &Config,
        driver: bool,
        windows: &Path,
        places: &Places,
        owned_by_installer: &dyn Fn(&Path) -> Result<bool, String>,
    ) -> Result<PathBuf, String> {
        if (config.kind & DRIVER_TYPES != 0) != driver {
            return Err("The service changed since the scan. Scan again.".into());
        }
        let image = config
            .image
            .as_deref()
            .and_then(|raw| program_of(raw, windows))
            .ok_or("The service's program could not be checked, so it was kept.")?;
        let svchost = image.file_name().is_some_and(|name| name.eq_ignore_ascii_case("svchost.exe"));
        // SERVICE_WIN32_SHARE_PROCESS; boot (0) and system (1) start.
        if config.kind & 0x20 != 0 || svchost || config.start <= 1 {
            return Err(WINDOWS_OWN.into());
        }
        // Unreadable counts as Windows' own.
        if owned_by_installer(&image).unwrap_or(true) {
            return Err(WINDOWS_OWN.into());
        }
        if !guard::file_is_not_windows(&image, places) {
            let drivers = windows.join("System32").join("drivers");
            let own_driver_file = driver
                && matches!(config.start, 2 | 3)
                && image.parent().is_some_and(|folder| inventory::same_path(folder, &drivers))
                && image.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("sys"));
            if !own_driver_file {
                return Err(WINDOWS_OWN.into());
            }
        }
        Ok(image)
    }

    /// B4: checks the service again as it is now (E3 `allowed`, then the deny
    /// list on the file it runs; a driver's own `.sys` only), backs its key up
    /// (without its volatile `Enum`), stops it (up to ten seconds) and deletes
    /// it; a driver's file goes when Windows next starts. Another service that
    /// depends on it keeps it.
    pub(super) fn delete(name: &str, driver: bool, cx: &Context, backups: &dyn Backups) -> Reply {
        let key = format!(r"SYSTEM\CurrentControlSet\Services\{name}");
        let config = match registered(&key) {
            Ok(Some(found)) => found,
            Ok(None) => return refused("The service is no longer there. Scan again."),
            Err(e) => return refused(e),
        };
        let Some(windows) = cx.places.windows.first() else {
            return refused("Windows folder unknown");
        };
        let image = match allowed(&config, driver, windows, cx.places, &protected::owned_by_trusted_installer) {
            Ok(image) => image,
            Err(e) => return refused(e),
        };
        if let Err(why) = guard::check_path(&image, cx.places, driver.then_some(image.as_path())) {
            return refused(format!("The service runs a file MYLE keeps: {why}"));
        }
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: null names mean this PC's active database; the handle is closed on drop.
        let manager = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT) };
        if manager.is_null() {
            return refused(format!("Windows' service manager could not be reached: {}", std::io::Error::last_os_error()));
        }
        let manager = Handle(manager);
        let access = SERVICE_STOP | SERVICE_QUERY_STATUS | SERVICE_ENUMERATE_DEPENDENTS | DELETE;
        // SAFETY: `wide` is NUL-terminated; the handle is closed on drop.
        let service = unsafe { OpenServiceW(manager.0, wide.as_ptr(), access) };
        if service.is_null() {
            let error = std::io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
                refused("The service is no longer there. Scan again.")
            } else {
                refused(format!("Windows could not open the service: {error}"))
            };
        }
        let service = Handle(service);
        match has_dependents(&service) {
            Ok(false) => {}
            Ok(true) => return refused("Other services depend on it, so it was kept."),
            Err(e) => return refused(e),
        }
        let at = KeyAt { hive: Scope::Machine, view: View::Registry64, key: &key };
        // Its `Enum` is Windows' own, made again when the service starts (E5).
        let file = match removal::back_up_key(at, &["Enum"], backups) {
            Ok(file) => file,
            Err(e) => return refused(format!("No backup could be made, so it was kept: {e}")),
        };
        let restore = Restore::KeyTree { file: file.clone(), hive: Scope::Machine, view: View::Registry64, key: Some(key.clone()) };
        let stopped = stop(&service);
        // SAFETY: an open service handle with DELETE access.
        if unsafe { DeleteService(service.0) } == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_SERVICE_MARKED_FOR_DELETE as i32) {
                backups.discard(&file);
                return Reply::Failed { message: format!("Windows could not remove the service: {error}"), restore: None };
            }
        }
        drop(service);
        drop(manager);
        // A running service is deleted once it stops, at the latest when Windows restarts.
        let mut scheduled = !stopped;
        // System32 has no Recycle Bin: the driver's file goes at the next start,
        // only when it and every folder on the way to it are administrators'
        // alone (E6; elsewhere it stays, harmless without its service).
        if driver
            && std::fs::symlink_metadata(&image).is_ok()
            && protected::item_protected(&image).and_then(|()| protected::only_administrators_can_move(&image)).is_ok()
        {
            scheduled |= removal::schedule_delete(&image).is_ok();
        }
        if scheduled { Reply::Scheduled { restore: Some(restore) } } else { Reply::Removed { restore: Some(restore) } }
    }

    /// Whether another service depends on this one.
    fn has_dependents(service: &Handle) -> Result<bool, String> {
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: no buffer: Windows only says how much it would need.
        let listed =
            unsafe { EnumDependentServicesW(service.0, SERVICE_STATE_ALL, std::ptr::null_mut(), 0, &mut needed, &mut count) };
        if listed != 0 {
            return Ok(count > 0);
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_MORE_DATA as i32) {
            return Ok(true);
        }
        Err(format!("Windows could not list the services that depend on it, so it was kept: {error}"))
    }

    /// Asks the service to stop and waits up to `STOP_WAIT`; whether it stopped.
    fn stop(service: &Handle) -> bool {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: an open service handle; `status` receives the answer. A
        // service that is not running or will not stop is deleted all the same.
        unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) };
        let started = Instant::now();
        loop {
            // SAFETY: as above.
            if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
                return false;
            }
            if status.dwCurrentState == SERVICE_STOPPED {
                return true;
            }
            if started.elapsed() >= STOP_WAIT {
                return false;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

// --------------------------------------------------------------------------- Scheduled tasks

mod tasks {
    use super::*;
    use std::time::Duration;

    /// The largest task XML MYLE backs up.
    const MAX_XML: u64 = 4 << 20;

    /// The task's definition as Task Scheduler keeps it (exactly: `schtasks
    /// /query /xml` writes it through the console's code page, which loses
    /// text outside it); `None` when there is no such task.
    pub(super) fn export(path: &str) -> Result<Option<String>, String> {
        let path = path.to_string();
        // A thread of its own, so COM is set up and torn down for this alone.
        std::thread::spawn(move || export_here(&path)).join().map_err(|_| "Task Scheduler could not be asked.".to_string())?
    }

    fn export_here(path: &str) -> Result<Option<String>, String> {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
        use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};
        use windows::Win32::System::Variant::VARIANT;
        use windows::core::BSTR;
        let (folder, name) = path.rsplit_once('\\').unwrap_or(("", path));
        let folder = if folder.is_empty() { "\\" } else { folder };
        // SAFETY: COM is set up on this thread for the duration; every interface
        // and error is let go before it is torn down.
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = match (|| -> windows::core::Result<String> {
                let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
                let empty = VARIANT::default();
                service.Connect(&empty, &empty, &empty, &empty)?;
                let task = service.GetFolder(&BSTR::from(folder))?.GetTask(&BSTR::from(name))?;
                Ok(task.Xml()?.to_string())
            })() {
                Ok(xml) => Ok(Some(xml)),
                // Not found: the task, or its folder.
                Err(e) if matches!(e.code().0 as u32, 0x8007_0002 | 0x8007_0003) => Ok(None),
                Err(e) => Err(e.message()),
            };
            if initialized {
                CoUninitialize();
            }
            result
        }
    }

    /// UTF-16 with its byte order mark, as Task Scheduler's XML is read.
    pub(super) fn utf16_file(xml: &str) -> Vec<u8> {
        [0xFF, 0xFE].into_iter().chain(xml.encode_utf16().flat_map(u16::to_le_bytes)).collect()
    }

    /// `schtasks.exe` from System32, each argument passed as one (no shell).
    fn schtasks(args: &[&std::ffi::OsStr]) -> Result<(), String> {
        let environment = child_environment()?;
        let mut command = system_command(crate::apps::process::system32("schtasks.exe"), &environment);
        command.args(args);
        let output = crate::apps::process::output_within(command, Duration::from_secs(60))?;
        if output.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(if output.stderr.is_empty() { &output.stdout } else { &output.stderr }).trim().to_string();
        Err(if said.is_empty() { format!("schtasks.exe ended with {}", output.status) } else { said })
    }

    /// B6: exports the task into the job's backups folder, then deletes it. A
    /// task whose every program is Windows' own is kept (E7).
    pub(super) fn delete(path: &str, places: &Places, backups: &AdminBackups) -> Reply {
        let xml = match export(path) {
            Ok(Some(xml)) => xml,
            Ok(None) => return refused("The scheduled task is no longer there. Scan again."),
            Err(e) => return refused(format!("The scheduled task could not be backed up, so it was kept: {e}")),
        };
        let Some(windows) = places.windows.first() else {
            return refused("Windows folder unknown");
        };
        if let Err(e) = task_allowed(&xml, windows, places) {
            return refused(e);
        }
        let bytes = utf16_file(&xml);
        if bytes.len() as u64 > MAX_XML {
            return refused("The scheduled task is too large to back up, so it was kept.");
        }
        let file = match backups.create("xml", &bytes) {
            Ok(file) => file,
            Err(e) => return refused(format!("No backup could be made, so it was kept: {e}")),
        };
        match backups.read(&file, MAX_XML) {
            Ok(back) if back == bytes => {}
            _ => {
                backups.discard(&file);
                return refused("No backup could be made, so it was kept: the backup did not read back as written.");
            }
        }
        if let Err(e) = schtasks(&["/delete".as_ref(), "/tn".as_ref(), path.as_ref(), "/f".as_ref()]) {
            backups.discard(&file);
            return Reply::Failed { message: format!("Windows could not remove the scheduled task: {e}"), restore: None };
        }
        let restore = Restore::TaskXml { path: path.to_string(), file: file.clone() };
        match export(path) {
            Ok(None) => Reply::Removed { restore: Some(restore) },
            Ok(Some(_)) => {
                backups.discard(&file);
                Reply::Failed { message: "Windows did not remove the scheduled task.".into(), restore: None }
            }
            Err(e) => Reply::Failed {
                message: format!("Windows did not confirm removing the scheduled task. Its backup was kept: {e}"),
                restore: Some(restore),
            },
        }
    }

    /// Registers the task again from the helper's backup, under its own path
    /// (the one its XML names, E8), never over a task of that name, and only
    /// when every program it starts is protected (E5). The file, and every
    /// folder on the way to it, are held while Windows reads it.
    pub(super) fn create(path: &str, file: &Path, backups: &AdminBackups) -> Reply {
        let (held, bytes) = match backups.open(file, MAX_XML) {
            Ok(opened) => opened,
            Err(e) => return refused(e),
        };
        let text = String::from_utf16_lossy(
            &bytes.get(2..).unwrap_or_default().as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>(),
        );
        if !bytes.starts_with(&[0xFF, 0xFE]) || !text.contains("<Task") {
            return refused("The backup is not a scheduled task. It was not used.");
        }
        let windows = backups_windows();
        let variables = match system_variables() {
            Ok(variables) => variables,
            Err(e) => return refused(e),
        };
        if let Err(e) = task_restore(&text, path, &windows, &variables, &protected::program_protected) {
            return refused(e);
        }
        match export(path) {
            Ok(None) => {}
            Ok(Some(_)) => return Reply::Failed { message: "A newer scheduled task of that name is present. It was kept.".into(), restore: None },
            Err(e) => return Reply::Failed { message: format!("Task Scheduler could not be asked: {e}"), restore: None },
        }
        // The folders stay held by `backups` until the request ends.
        let created = schtasks(&["/create".as_ref(), "/tn".as_ref(), path.as_ref(), "/xml".as_ref(), file.as_os_str()]);
        drop(held);
        match created {
            Ok(()) => Reply::Done,
            Err(e) => Reply::Failed { message: format!("Windows could not register the scheduled task again: {e}"), restore: None },
        }
    }

    /// The Windows folder, as the deny list names it.
    fn backups_windows() -> PathBuf {
        use windows_sys::Win32::UI::Shell::FOLDERID_Windows;
        crate::storage::known_folder(&FOLDERID_Windows).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
    }
}

/// XML text with its entities undone (`&amp;`, `&lt;`, `&gt;`, `&quot;`,
/// `&apos;`, `&#…;`); `None` for an entity it does not know.
fn xml_text(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(';')? + at;
        let entity = &rest[at + 1..end];
        let decoded = match entity {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let code = match entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => entity.strip_prefix('#')?.parse().ok()?,
                };
                char::from_u32(code)?
            }
        };
        out.push(decoded);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// The text of every `<tag>…</tag>` in a task's XML (no attributes on these
/// elements in Task Scheduler's own), entities undone.
fn xml_elements(xml: &str, tag: &str) -> Vec<String> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        if let Some(text) = xml_text(after[..end].trim()) {
            found.push(text);
        }
        rest = &after[end + close.len()..];
    }
    found
}

/// The programs a task's `Exec` actions start (its `Command`s).
fn task_commands(xml: &str) -> Vec<String> {
    xml_elements(xml, "Command")
}

/// E7: a task is removed only when one of its programs is not Windows' own.
fn task_allowed(xml: &str, windows: &Path, places: &Places) -> Result<(), String> {
    let own = task_commands(xml)
        .iter()
        .filter_map(|command| program_of(command, windows))
        .any(|program| guard::file_is_not_windows(&program, places));
    if own { Ok(()) } else { Err(WINDOWS_OWN.into()) }
}

/// E5 and E8 for a task put back: its XML names `path` (`<URI>`), every action
/// starts a program (`Exec`; a COM handler, e-mail or message cannot be
/// checked), and every program passes `program`.
fn task_restore(
    xml: &str,
    path: &str,
    windows: &Path,
    variables: &[(String, String)],
    program: &dyn Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if !xml_elements(xml, "URI").first().is_some_and(|uri| uri.eq_ignore_ascii_case(path)) {
        return Err("The backup is not the one made for this scheduled task. It was not used.".into());
    }
    if ["<ComHandler", "<SendEmail", "<ShowMessage"].iter().any(|action| xml.contains(action)) {
        return Err(UNPROTECTED_PROGRAM.into());
    }
    let actions = task_actions(xml);
    if actions.is_empty() {
        return Err(UNPROTECTED_PROGRAM.into());
    }
    // G2: each action's program, and every path its arguments name.
    for (command, arguments) in actions {
        let quoted = if command.trim_start().starts_with('"') { command } else { format!("\"{}\"", command.trim()) };
        command_protected(&format!("{quoted} {arguments}"), windows, variables, program)?;
    }
    Ok(())
}

/// Each `Exec` action of a task's XML: its `Command` and its `Arguments`
/// (empty when it has none), entities undone.
fn task_actions(xml: &str) -> Vec<(String, String)> {
    let mut actions = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Exec>") {
        let after = &rest[start + "<Exec>".len()..];
        let Some(end) = after.find("</Exec>") else { break };
        let action = &after[..end];
        if let Some(command) = xml_elements(action, "Command").into_iter().next() {
            let arguments = xml_elements(action, "Arguments").into_iter().next().unwrap_or_default();
            actions.push((command, arguments));
        }
        rest = &after[end + "</Exec>".len()..];
    }
    actions
}

// --------------------------------------------------------------------------- Firewall rules

mod firewall {
    use super::*;
    use std::time::Duration;

    pub(super) const RULES: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
    /// The environment variable that carries the rule's id to PowerShell.
    pub(super) const RULE_ID: &str = "MYLE_RULE_ID";
    /// The whole script, the same every time: the rule's id reaches it only
    /// through `MYLE_RULE_ID`, never as code, and its module comes only from
    /// Windows PowerShell's own folder (E4), never from a user's module path.
    pub(super) const REMOVE: &str = r#"$ProgressPreference = 'SilentlyContinue'
try {
    Import-Module "$PSHOME\Modules\NetSecurity\NetSecurity.psd1" -ErrorAction Stop
    NetSecurity\Remove-NetFirewallRule -Name $env:MYLE_RULE_ID -ErrorAction Stop
    'MYLE-DONE'
} catch {
    'MYLE-FAILED:' + $_.Exception.Message
}"#;

    /// Windows PowerShell (System32, `debloat::helper::system_powershell`:
    /// modules only from `$PSHOME`) running `REMOVE` for `id`.
    pub(super) fn command(id: &str, environment: &[(String, String)]) -> std::process::Command {
        let mut command = crate::debloat::helper::system_powershell(REMOVE, environment);
        command.env(RULE_ID, id);
        command
    }

    /// E7: a rule is removed only when it names a program (`App=`) outside
    /// Windows' own folders; Windows' rules and those of its security
    /// software name none, or Windows' own.
    pub(super) fn rule_allowed(raw: &str, windows: &Path, places: &Places) -> Result<(), String> {
        let program = super::super::leftovers::system::firewall_app(raw).and_then(|app| program_of(&app, windows));
        match program {
            Some(program) if guard::file_is_not_windows(&program, places) => Ok(()),
            _ => Err(WINDOWS_OWN.into()),
        }
    }

    /// The rule's raw value as it is now, read through every level of the key
    /// as itself (E1); `None` when it is not there.
    fn rule_value(id: &str) -> Result<Option<StoredValue>, String> {
        use winreg::enums::KEY_READ;
        let rules = match removal::open_key(KeyAt { hive: Scope::Machine, view: View::Registry64, key: RULES }, None, KEY_READ) {
            Ok(Some(open)) => open.key,
            Ok(None) => return Err("Windows Firewall's rules could not be read.".into()),
            Err(removal::KeyError::Linked(message)) => return Err(message.into()),
            Err(removal::KeyError::Os(e)) => return Err(format!("Windows Firewall's rules could not be read: {e}")),
        };
        match rules.get_raw_value(id) {
            Ok(value) => Ok(Some(value.into())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("The firewall rule could not be read: {e}")),
        }
    }

    /// B5: backs the rule's raw value up, removes the rule through Windows
    /// Firewall, and checks that its value is gone.
    pub(super) fn remove(id: &str, places: &Places, backups: &dyn Backups) -> Reply {
        if let Err(why) = guard::check_value(Scope::Machine, RULES, id, places) {
            return refused(why);
        }
        let value = match rule_value(id) {
            Ok(Some(value)) => value,
            Ok(None) => return refused("The firewall rule is no longer there. Scan again."),
            Err(e) => return refused(e),
        };
        let Some(data) = text_of(&value) else {
            return refused("The firewall rule is not one MYLE can back up, so it was kept.");
        };
        let Some(windows) = places.windows.first() else {
            return refused("Windows folder unknown");
        };
        if let Err(e) = rule_allowed(&data, windows, places) {
            return refused(e);
        }
        let backup = ValueBackup { hive: Scope::Machine, view: View::Registry64, key: RULES.into(), name: id.into(), value };
        let file = match removal::keep_backup(backups, &backup) {
            Ok(file) => file,
            Err(e) => return refused(format!("No backup could be made, so it was kept: {e}")),
        };
        let said = match child_environment().and_then(|environment| crate::apps::process::output_within(command(id, &environment), Duration::from_secs(120))) {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout).into_owned();
                if text.contains("MYLE-DONE") {
                    None
                } else {
                    Some(text.lines().find_map(|line| line.trim().strip_prefix("MYLE-FAILED:")).unwrap_or("").trim().to_string())
                }
            }
            Err(e) => Some(e),
        };
        let restore = Restore::FirewallRule { id: id.to_string(), data, file: Some(file.clone()) };
        match rule_value(id) {
            Ok(None) => Reply::Removed { restore: Some(restore) },
            Ok(Some(_)) => {
                backups.discard(&file);
                let message = said.filter(|said| !said.is_empty()).unwrap_or_else(|| "Windows did not remove the firewall rule.".into());
                Reply::Failed { message, restore: None }
            }
            Err(e) => Reply::Failed {
                message: format!("Windows did not confirm removing the firewall rule. Its backup was kept: {e}"),
                restore: Some(restore),
            },
        }
    }

    /// The backup is the one made for this rule: its value in `FirewallRules`,
    /// holding exactly `data`.
    pub(super) fn matches(backup: &ValueBackup, id: &str, data: &str) -> Result<(), String> {
        let ours = backup.key.eq_ignore_ascii_case(RULES)
            && backup.view == View::Registry64
            && backup.name == id
            && text_of(&backup.value).as_deref() == Some(data);
        if ours { Ok(()) } else { Err("The backup is not the one made for this firewall rule. It was not used.".into()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_can_be_reused_only_before_its_original_deadline() {
        let granted = Instant::now();
        let until = Some(granted + APPROVAL_WINDOW);
        assert!(is_reusable(until, granted + Duration::from_secs(60)));
        assert!(is_reusable(until, granted + Duration::from_secs(299)));
        assert!(!is_reusable(until, granted + APPROVAL_WINDOW));
        assert!(!is_reusable(None, granted));
    }

    #[tokio::test]
    async fn a_declined_cleanup_batch_never_requests_approval_again() {
        let error = elevated_pipe::DECLINED.to_string();
        let mut approval = CleanupApproval { session: Some(Err(error.clone())), queue: None };
        let request = Request::RestorePoint { turn_on: false };
        for _ in 0..3 {
            assert_eq!(approval.ask(&request).await, Err(error.clone()));
        }
    }
    use crate::uninstall::cleanup::file_identity;
    use crate::uninstall::leftovers::long_temp_dir;
    use std::sync::OnceLock;

    fn places() -> &'static Places {
        static PLACES: OnceLock<Places> = OnceLock::new();
        PLACES.get_or_init(Places::of_this_pc)
    }

    fn account() -> String {
        elevated_pipe::process_account(std::process::id()).unwrap()
    }

    fn data() -> StoredValue {
        winreg::RegValue { bytes: vec![1, 0, 0, 0].into(), vtype: winreg::enums::RegType::REG_DWORD }.into()
    }

    fn text(value: &str) -> StoredValue {
        let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        winreg::RegValue { bytes: bytes.into(), vtype: winreg::enums::RegType::REG_SZ }.into()
    }

    const HEX: &str = "0123456789abcdef0123456789abcdef";

    /// A backups folder of plain folders with one job, removed at the end.
    struct Root(PathBuf);
    impl Root {
        fn new() -> Self {
            let root = long_temp_dir().join(format!("myle-admin-backups-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(root.join("job-1")).unwrap();
            Self(root)
        }
        /// `job-1\<name>`, written.
        fn file(&self, name: &str) -> PathBuf {
            let file = self.0.join("job-1").join(name);
            std::fs::write(&file, b"{}").unwrap();
            file
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Filters(Result<Vec<String>, String>);
    impl ClassFilters for Filters {
        fn names(&self) -> Result<Vec<String>, String> {
            self.0.clone()
        }
    }

    fn check(request: &Request, root: &Path, filters: &dyn ClassFilters) -> Result<(), String> {
        let account = account();
        let cx = Context { places: places(), backups: root, account: &account, filters };
        validate(request, &cx)
    }

    fn none() -> Filters {
        Filters(Ok(Vec::new()))
    }

    #[test]
    fn every_request_round_trips_as_one_json_line() {
        let identity = file_identity(&std::env::temp_dir()).unwrap();
        let file = PathBuf::from(format!(r"C:\b\job-1\{HEX}.json"));
        let requests = [
            (Request::RestorePoint { turn_on: true }, "restorePoint"),
            (Request::DeleteKey { view: View::Registry32, key: r"SOFTWARE\Wand".into(), job_id: "job-1".into() }, "deleteKey"),
            (
                Request::DeleteValue {
                    view: View::Registry64,
                    key: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run".into(),
                    name: "Wand".into(),
                    data: data(),
                    job_id: "job-1".into(),
                },
                "deleteValue",
            ),
            (Request::DeletePath { path: r"C:\Program Files\Wand".into(), identity: identity.clone(), dir: true }, "deletePath"),
            (Request::DeleteOnRestart { path: r"C:\Program Files\Wand\a.dll".into(), identity }, "deleteOnRestart"),
            (Request::DeleteService { name: "WandSvc".into(), driver: true, job_id: "job-1".into() }, "deleteService"),
            (Request::DeleteTask { path: r"\Wand\Update".into(), job_id: "job-1".into() }, "deleteTask"),
            (Request::RemoveFirewallRule { id: "{rule}".into(), job_id: "job-1".into() }, "removeFirewallRule"),
            (Request::ImportKeyTree { file: file.clone(), expected_key: r"SOFTWARE\Wand".into(), view: View::Registry64 }, "importKeyTree"),
            (Request::RestoreValue { file: file.clone(), view: View::Registry32 }, "restoreValue"),
            (Request::CreateTask { path: r"\Wand\Update".into(), file: file.with_extension("xml") }, "createTask"),
            (Request::AddFirewallRule { id: "{rule}".into(), data: "v2.31|Action=Allow|".into(), file }, "addFirewallRule"),
        ];
        for (request, op) in requests {
            let json = serde_json::to_string(&request).unwrap();
            assert!(json.starts_with(&format!(r#"{{"op":"{op}""#)), "{json}");
            assert!(!json.contains('\n'), "{json}");
            assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request, "{json}");
        }
        let json = serde_json::to_string(&Request::ImportKeyTree {
            file: PathBuf::from("f"),
            expected_key: "k".into(),
            view: View::Registry64,
        })
        .unwrap();
        assert!(json.contains(r#""expectedKey":"k""#), "{json}");
        // Nothing else is a request: an unknown operation, or an extra field.
        assert!(serde_json::from_str::<Request>(r#"{"op":"runScript","script":"x"}"#).is_err());
        let extra = r#"{"op":"deleteTask","path":"\\Wand\\Update","jobId":"job-1","command":"cmd.exe"}"#;
        assert!(serde_json::from_str::<Request>(extra).is_err());
    }

    #[test]
    fn replies_round_trip_and_read_as_outcomes() {
        let restore = Restore::KeyTree {
            file: PathBuf::from(r"C:\b\k.json"),
            hive: Scope::Machine,
            view: View::Registry64,
            key: Some(r"SOFTWARE\Wand".into()),
        };
        let replies = [
            Reply::Done,
            Reply::Removed { restore: Some(restore.clone()) },
            Reply::Recycled,
            Reply::Scheduled { restore: None },
            Reply::TooLargeForBin,
            Reply::RestorePoint { point: RestorePoint::ProtectionOff },
            Reply::Refused { message: "no".into() },
            Reply::Failed { message: "kept".into(), restore: Some(restore.clone()) },
        ];
        for reply in replies {
            let json = serde_json::to_string(&reply).unwrap();
            assert!(json.starts_with(r#"{"result":""#), "{json}");
            assert_eq!(serde_json::from_str::<Reply>(&json).unwrap(), reply, "{json}");
        }
        assert_eq!(Reply::Removed { restore: Some(restore.clone()) }.into_outcome(), (Outcome::Removed, Some(restore.clone())));
        assert_eq!(Reply::Scheduled { restore: None }.into_outcome(), (Outcome::Scheduled, None));
        assert_eq!(Reply::Refused { message: "no".into() }.into_outcome(), (Outcome::Failed("no".into()), None));
        assert_eq!(Reply::Done.into_outcome().0, Outcome::Failed(UNEXPECTED.into()));
        // What the removal code said, as a reply.
        let failed = Removal { outcome: Outcome::Failed("kept".into()), restore: Some(restore.clone()), backup: None };
        assert_eq!(Reply::of(failed), Reply::Failed { message: "kept".into(), restore: Some(restore) });
        assert!(matches!(Reply::of_outcome(Outcome::NeedsAdmin), Reply::Failed { .. }));
    }

    #[test]
    fn windows_own_machine_keys_and_service_settings_are_refused() {
        let root = Root::new();
        let delete_key = |key: &str| check(&Request::DeleteKey { view: View::Registry64, key: key.into(), job_id: "job-1".into() }, &root.0, &none());
        for key in [
            "SOFTWARE",
            r"SOFTWARE\Microsoft",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion",
            r"SOFTWARE\Policies\Wand",
            r"SOFTWARE\Windows",
            r"SYSTEM\Setup",
            r"SYSTEM\CurrentControlSet\Control\Session Manager",
            r"SYSTEM\CurrentControlSet\Services\EventLog\Application",
            // A service is removed only as a service, after checking what it runs.
            r"SYSTEM\CurrentControlSet\Services\SharedAccess",
            r"SYSTEM\CurrentControlSet\Services\WandSvc\Parameters",
            r"SAM\SAM",
            r"SECURITY\Policy",
            r"SOFTWARE\\Wand",
            r"SOFTWARE\Wand\",
        ] {
            assert!(delete_key(key).is_err(), "{key}");
        }
        for key in [r"SOFTWARE\MYLE-test-Vendor\Wand", r"SYSTEM\CurrentControlSet\Services\EventLog\Application\MYLE-test-Wand"] {
            delete_key(key).unwrap_or_else(|e| panic!("{key}: {e}"));
        }
        let delete_value = |key: &str, name: &str| {
            let request = Request::DeleteValue { view: View::Registry64, key: key.into(), name: name.into(), data: data(), job_id: "job-1".into() };
            check(&request, &root.0, &none())
        };
        assert!(delete_value(r"SYSTEM\CurrentControlSet\Services\SharedAccess", "Start").is_err());
        assert!(delete_value(firewall::RULES, "{rule}").is_err(), "a firewall rule goes only as a firewall rule");
        assert!(delete_value(r"SOFTWARE\Microsoft\Windows\CurrentVersion", "ProgramFilesDir").is_err());
        assert!(delete_value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "").is_err());
        delete_value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "Wand").unwrap();
        // A service's own key may come back from its backup, never its settings alone.
        assert!(machine_key(r"SYSTEM\CurrentControlSet\Services\WandSvc", places(), true).is_ok());
        assert!(machine_key(r"SYSTEM\CurrentControlSet\Services\WandSvc", places(), false).is_err());
        assert!(machine_key(r"SYSTEM\CurrentControlSet\Control\Wand", places(), true).is_err());
        // Job ids name one folder.
        let bad_job = Request::DeleteKey { view: View::Registry64, key: r"SOFTWARE\Wand".into(), job_id: r"..\x".into() };
        assert!(check(&bad_job, &root.0, &none()).is_err());
    }

    #[test]
    fn a_file_windows_or_myle_needs_is_refused() {
        let root = Root::new();
        let identity = file_identity(&std::env::temp_dir()).unwrap();
        let windows = places().windows[0].join("System32");
        for path in [windows.clone(), windows.join("drivers").join("null.sys"), places().windows[0].clone()] {
            let request = Request::DeletePath { path: path.clone(), identity: identity.clone(), dir: true };
            assert!(check(&request, &root.0, &none()).is_err(), "{}", path.display());
            let request = Request::DeleteOnRestart { path: path.clone(), identity: identity.clone() };
            assert!(check(&request, &root.0, &none()).is_err(), "{}", path.display());
        }
        // MYLE's own backups, the account's included.
        let own = crate::uninstall::history::backups_root().unwrap();
        let request = Request::DeletePath { path: own, identity, dir: true };
        assert!(check(&request, &root.0, &none()).is_err());
    }

    #[test]
    fn backups_are_taken_only_from_the_accounts_folder_and_never_through_a_link() {
        let root = Root::new();
        let good = root.file(&format!("{HEX}.json"));
        let import = |file: &Path| {
            let request = Request::ImportKeyTree { file: file.to_path_buf(), expected_key: r"SOFTWARE\MYLE-test\Wand".into(), view: View::Registry64 };
            check(&request, &root.0, &none())
        };
        import(&good).unwrap();
        // Elsewhere, or not named as the helper names its files.
        let other = Root::new();
        let outside = other.file(&format!("{HEX}.json"));
        let renamed = root.file("wand.json");
        let upper = root.file(&format!("{}.json", HEX.to_uppercase()));
        let deeper = {
            std::fs::create_dir_all(root.0.join("job-1").join("x")).unwrap();
            let file = root.0.join("job-1").join("x").join(format!("{HEX}.json"));
            std::fs::write(&file, b"{}").unwrap();
            file
        };
        let climbing = root.0.join("job-1").join("..").join("job-1").join(format!("{HEX}.json"));
        let missing = root.0.join("job-1").join(format!("{}.json", "f".repeat(32)));
        for file in [&outside, &renamed, &upper, &deeper, &climbing, &missing, &root.0.join(format!("{HEX}.json"))] {
            assert!(import(file).is_err(), "{}", file.display());
        }
        // Through a junction: the same file, reached by another name.
        let junction = root.0.join("job-2");
        let made = std::process::Command::new(crate::apps::process::system32("cmd.exe"))
            .args(["/c", "mklink", "/J"])
            .arg(&junction)
            .arg(root.0.join("job-1"))
            .output()
            .unwrap();
        assert!(made.status.success());
        let linked = junction.join(format!("{HEX}.json"));
        assert!(linked.is_file());
        let refused = import(&linked);
        let _ = std::process::Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(&junction).output();
        assert!(refused.unwrap_err().contains("junction"));
        // The other restores too.
        for request in [
            Request::RestoreValue { file: outside.clone(), view: View::Registry64 },
            Request::CreateTask { path: r"\Wand\Update".into(), file: outside.with_extension("xml") },
            Request::CreateTask { path: r"\Wand\Update".into(), file: good.clone() },
            Request::AddFirewallRule { id: "{rule}".into(), data: "v2.31|Action=Allow|".into(), file: outside.clone() },
        ] {
            assert!(check(&request, &root.0, &none()).is_err(), "{request:?}");
        }
        check(&Request::RestoreValue { file: good.clone(), view: View::Registry64 }, &root.0, &none()).unwrap();
        // A key Windows owns is never written back, from any file.
        let windows = Request::ImportKeyTree { file: good, expected_key: r"SOFTWARE\Microsoft\Windows".into(), view: View::Registry64 };
        assert!(check(&windows, &root.0, &none()).is_err());
    }

    #[test]
    fn task_paths_inside_microsoft_or_with_a_quote_are_refused() {
        let root = Root::new();
        let xml = root.file(&format!("{HEX}.xml"));
        for path in [
            r"\Microsoft\Windows\Defrag\ScheduledDefrag",
            r"\microsoft\Wand",
            r"\MICROSOFT",
            r#"\Wand\"Update""#,
            r#"\Wand" /tr calc.exe"#,
            "\\Wand\\Up\u{7}date",
            "\\Wand\nUpdate",
            r"Wand\Update",
            r"\Wand\..\Microsoft\Windows\X",
            r"\",
            r"\Wand\",
            r"\Wand\*",
        ] {
            let delete = Request::DeleteTask { path: path.into(), job_id: "job-1".into() };
            assert!(check(&delete, &root.0, &none()).is_err(), "{path}");
            let create = Request::CreateTask { path: path.into(), file: xml.clone() };
            assert!(check(&create, &root.0, &none()).is_err(), "{path}");
        }
        check(&Request::DeleteTask { path: r"\Wand\Update Task".into(), job_id: "job-1".into() }, &root.0, &none()).unwrap();
        check(&Request::CreateTask { path: r"\Wand Update".into(), file: xml }, &root.0, &none()).unwrap();
    }

    #[test]
    fn a_driver_windows_uses_as_a_device_filter_is_kept() {
        let root = Root::new();
        let request = Request::DeleteService { name: "MYLEtestflt".into(), driver: true, job_id: "job-1".into() };
        let listed = Filters(Ok(vec!["PartMgr".into(), "mylETESTflt".into()]));
        assert_eq!(check(&request, &root.0, &listed).unwrap_err(), FILTER);
        check(&request, &root.0, &Filters(Ok(vec!["PartMgr".into()]))).unwrap();
        // Filters that cannot be read keep it too.
        assert!(check(&request, &root.0, &Filters(Err("denied".into()))).is_err());
        // A name that is not one Registry level.
        for name in [r"Wand\..\SharedAccess", "", "Wand/x", ".."] {
            let request = Request::DeleteService { name: name.into(), driver: false, job_id: "job-1".into() };
            assert!(check(&request, &root.0, &none()).is_err(), "{name}");
        }
        // The live list reads (an administrator is not needed for that).
        let live = LiveFilters.names().unwrap();
        assert!(live.iter().all(|name| !name.is_empty()));
    }

    #[test]
    fn a_firewall_rule_id_reaches_powershell_only_through_the_environment() {
        let id = "x'; Remove-Item C:\\ -Recurse; '$(calc)";
        let environment = system_variables().unwrap();
        let command = firewall::command(id, &environment);
        let args: Vec<String> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        assert!(args.iter().all(|arg| !arg.contains("Remove-Item")), "{args:?}");
        assert_eq!(args.last().unwrap(), &crate::apps::process::encode_command(firewall::REMOVE));
        assert!(firewall::REMOVE.contains("-Name $env:MYLE_RULE_ID"));
        // E4: the module only from Windows PowerShell's own folder, its command
        // named with its module, no user module path, no script files.
        assert!(firewall::REMOVE.contains(r#"Import-Module "$PSHOME\Modules\NetSecurity\NetSecurity.psd1""#));
        assert!(firewall::REMOVE.contains("NetSecurity\\Remove-NetFirewallRule"));
        assert!(args.windows(2).any(|pair| pair[0] == "-ExecutionPolicy" && pair[1] == "Restricted"), "{args:?}");
        assert!(args.iter().any(|arg| arg == "-NoProfile"));
        // G4: the system's variables and the rule id, nothing else.
        let mut env: Vec<_> = command.get_envs().map(|(name, value)| (name.to_owned(), value.map(ToOwned::to_owned))).collect();
        env.sort();
        let mut expected: Vec<_> = environment
            .iter()
            .map(|(name, value)| (std::ffi::OsString::from(name), Some(std::ffi::OsString::from(value))))
            .chain([(firewall::RULE_ID.into(), Some(std::ffi::OsString::from(id)))])
            .collect();
        expected.sort();
        assert_eq!(env, expected);
        let modules = crate::debloat::helper::ps_home().join("Modules");
        assert!(environment.contains(&("PSModulePath".into(), modules.to_string_lossy().into_owned())));
        assert!(command.get_program().to_string_lossy().to_lowercase().ends_with(r"system32\windowspowershell\v1.0\powershell.exe"));
        // Ids PowerShell would take as a pattern, or that are not one line of text.
        let root = Root::new();
        for id in ["*", "Wand*", "rule?", "[a]x", "a`b", "", " ", "a\nb"] {
            let request = Request::RemoveFirewallRule { id: id.into(), job_id: "job-1".into() };
            assert!(check(&request, &root.0, &none()).is_err(), "{id:?}");
        }
        for id in ["{9F2E8D2C-1A11-4D33-9A3B-21E0F1C1B001}", r"TCP Query User{9F2E8D2C}C:\program files\wand\wand.exe"] {
            check(&Request::RemoveFirewallRule { id: id.into(), job_id: "job-1".into() }, &root.0, &none()).unwrap();
        }
    }

    #[test]
    fn a_firewall_backup_must_be_the_rules_own() {
        let backup = ValueBackup {
            hive: Scope::Machine,
            view: View::Registry64,
            key: firewall::RULES.into(),
            name: "{rule}".into(),
            value: text("v2.31|Action=Allow|App=C:\\Wand\\wand.exe|"),
        };
        firewall::matches(&backup, "{rule}", "v2.31|Action=Allow|App=C:\\Wand\\wand.exe|").unwrap();
        assert!(firewall::matches(&backup, "{other}", "v2.31|Action=Allow|App=C:\\Wand\\wand.exe|").is_err());
        assert!(firewall::matches(&backup, "{rule}", "v2.31|Action=Allow|Dir=In|").is_err());
        let elsewhere = ValueBackup { key: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run".into(), ..backup.clone() };
        assert!(firewall::matches(&elsewhere, "{rule}", "v2.31|Action=Allow|App=C:\\Wand\\wand.exe|").is_err());
    }

    fn key_backup(key: &str, children: Vec<KeyTree>, values: Vec<(String, StoredValue)>) -> KeyBackup {
        let name = key.rsplit('\\').next().unwrap().to_string();
        KeyBackup { hive: Scope::Machine, view: View::Registry64, key: key.into(), tree: KeyTree { name, values, children } }
    }

    // B3
    #[test]
    fn a_key_backup_comes_back_only_for_its_own_key_and_what_the_deny_list_allows() {
        let leaf = |name: &str, values: Vec<(String, StoredValue)>| KeyTree { name: name.into(), values, children: Vec::new() };
        let tree = vec![KeyTree {
            name: "Settings".into(),
            values: vec![("Theme".into(), text("dark")), (String::new(), text("default"))],
            children: vec![leaf("Deep", vec![("Path".into(), text("x"))])],
        }];
        let backup = key_backup(r"SOFTWARE\Wand", tree, vec![("Path".into(), text("x"))]);
        let all = |_: &str| Ok(());
        let any = |_: &str, _: &str| Ok(());
        check_key_backup_with(&backup, r"SOFTWARE\Wand", &all, &any).unwrap();
        assert!(check_key_backup_with(&backup, r"SOFTWARE\Other", &all, &any).is_err());
        // Every key below it is judged, and every named value.
        let no_deep = |key: &str| if key == r"SOFTWARE\Wand\Settings\Deep" { Err("deep".to_string()) } else { Ok(()) };
        assert_eq!(check_key_backup_with(&backup, r"SOFTWARE\Wand", &no_deep, &any).unwrap_err(), "deep");
        let no_theme =
            |key: &str, name: &str| if (key, name) == (r"SOFTWARE\Wand\Settings", "Theme") { Err("theme".to_string()) } else { Ok(()) };
        assert_eq!(check_key_backup_with(&backup, r"SOFTWARE\Wand", &all, &no_theme).unwrap_err(), "theme");
        // With the real deny list.
        check_key_backup(&backup, r"SOFTWARE\Wand", places()).unwrap();
        let windows = key_backup(r"SOFTWARE\Microsoft\Windows", Vec::new(), Vec::new());
        assert!(check_key_backup(&windows, r"SOFTWARE\Microsoft\Windows", places()).is_err());
        // A service's key comes back with the keys below it; its settings alone never do.
        let service = key_backup(
            r"SYSTEM\CurrentControlSet\Services\MYLE-test-Wand",
            vec![leaf("Parameters", vec![("ServiceDll".into(), text(r"C:\Program Files\Wand\wand.dll"))])],
            vec![("ImagePath".into(), text(r"C:\Program Files\Wand\wand.exe"))],
        );
        check_key_backup(&service, &service.key, places()).unwrap();
        let settings = key_backup(r"SYSTEM\CurrentControlSet\Services\MYLE-test-Wand\Parameters", Vec::new(), Vec::new());
        assert!(check_key_backup(&settings, &settings.key, places()).is_err());
    }

    // The protection that keeps a backup the user's programs wrote from being
    // written back with administrator rights.
    #[test]
    fn only_a_file_owned_by_administrators_that_nobody_else_may_change_is_trusted() {
        let user = account();
        let judge = |sddl: &str| {
            let descriptor = protected::Descriptor::from_sddl(sddl).unwrap();
            // SAFETY: a descriptor just made from SDDL.
            unsafe { protected::trusted(descriptor.0) }
        };
        judge(&protected::sddl(&user)).unwrap();
        judge("O:SYD:P(A;;FA;;;SY)(A;;FR;;;WD)").unwrap();
        judge(&format!("O:BAD:P(A;;FA;;;BA)(D;;FA;;;{user})")).unwrap();
        for sddl in [
            // Owned by the user, who may then change its permissions.
            format!("O:{user}D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FR;;;{user})"),
            // Anyone but Administrators allowed to write, append, or change its permissions or owner.
            format!("O:BAD:P(A;;FA;;;BA)(A;;FW;;;{user})"),
            format!("O:BAD:P(A;;FA;;;BA)(A;;0x4;;;{user})"),
            "O:BAD:P(A;;FA;;;BA)(A;;WD;;;WD)".to_string(),
            "O:BAD:P(A;;FA;;;BA)(A;;GA;;;AU)".to_string(),
            "O:BAD:P(A;;FA;;;BA)(A;;GW;;;BU)".to_string(),
            // No permissions at all: everyone may do anything.
            "O:BAD:NO_ACCESS_CONTROL".to_string(),
        ] {
            assert!(judge(&sddl).is_err(), "{sddl}");
        }
    }

    // Windows deletes a file scheduled for its next start by its path, as
    // SYSTEM: only where no one else can swap a folder on the way for a link.
    #[test]
    fn a_file_is_removed_at_restart_only_where_only_administrators_can_move_its_folders() {
        let driver = places().windows[0].join("System32").join("drivers").join("null.sys");
        protected::only_administrators_can_move(&driver).unwrap();
        // In the user's own folders, anything on the way may be renamed.
        let root = Root::new();
        let file = root.file("held.dll");
        assert!(protected::only_administrators_can_move(&file).is_err());
        assert!(protected::only_administrators_can_move(Path::new(r"C:\")).is_err(), "no folder at all");
        // The rules, folder by folder.
        let installer = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";
        let user = account();
        let judge = |sddl: &str| {
            let descriptor = protected::Descriptor::from_sddl(sddl).unwrap();
            // SAFETY: a descriptor just made from SDDL.
            unsafe { protected::only_administrators(descriptor.0, protected::MOVES, true) }
        };
        // Windows' own: TrustedInstaller's, users may read, and only what is inside inherits the rest.
        judge(&format!("O:{installer}D:PAI(A;OICIIO;GA;;;CO)(A;;0x1301bf;;;SY)(A;;0x1200a9;;;BU)(A;;FA;;;{installer})")).unwrap();
        // ProgramData: users may add files and folders, never move what is there.
        judge("O:SYD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;CI;DCLCRPCR;;;BU)").unwrap();
        for sddl in [
            format!("O:{user}D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"),
            format!("O:BAD:PAI(A;OICI;FA;;;BA)(A;;FA;;;{user})"),
            "O:BAD:PAI(A;OICI;FA;;;BA)(A;;SD;;;BU)".to_string(),
            "O:BAD:PAI(A;OICI;FA;;;BA)(A;;0x40;;;AU)".to_string(),
            "O:BAD:PAI(A;OICI;FA;;;BA)(A;;WD;;;WD)".to_string(),
            "O:BAD:NO_ACCESS_CONTROL".to_string(),
        ] {
            assert!(judge(&sddl).is_err(), "{sddl}");
        }
        // TrustedInstaller counts for Windows' folders, never for a backup.
        let descriptor = protected::Descriptor::from_sddl(&format!("O:{installer}D:P(A;;FA;;;{installer})")).unwrap();
        // SAFETY: a descriptor just made from SDDL.
        assert!(unsafe { protected::trusted(descriptor.0) }.is_err());
    }

    #[test]
    fn a_backup_a_program_of_the_user_wrote_is_never_taken() {
        let root = Root::new();
        let account = account();
        let backup = KeyBackup {
            hive: Scope::Machine,
            view: View::Registry64,
            key: r"SOFTWARE\MYLE-test\Wand".into(),
            tree: KeyTree { name: "Wand".into(), values: Vec::new(), children: Vec::new() },
        };
        let file = root.0.join("job-1").join(format!("{HEX}.json"));
        std::fs::write(&file, serde_json::to_vec(&backup).unwrap()).unwrap();
        // The file itself: not owned by Administrators.
        let refused = protected::open(&file, 1 << 20).unwrap_err();
        assert!(refused.contains("administrator helper"), "{refused}");
        // Through the store: its folders are the user's, so nothing is taken from them.
        let store = AdminBackups { root: &root.0, job_id: None, account: &account, held: Default::default() };
        assert!(store.read(&file, 1 << 20).is_err());
        // And so a restore writes nothing.
        assert!(removal::restore_key_in(Scope::Machine, &file, View::Registry64, None, &store, |_| Ok(())).is_err());
        // Nor is a file of the user's deleted through the store.
        store.discard(&file);
        assert!(file.is_file());
    }

    // E2: the helper's backups folder: Windows' folders on the way only
    // administrators may rename, its own only administrators may change.
    #[test]
    fn the_backups_folder_is_the_administrators_alone() {
        let data = program_data().unwrap();
        let sid = account();
        // Windows' own folders on the way pass, and are held.
        let held = hold_backups_folder(&data, &data.join(format!("MYLE-test-{}", uuid::Uuid::new_v4().simple())), Some(&sid), false).unwrap();
        assert_eq!(held.len(), data.ancestors().filter(|p| p.has_root()).count());
        drop(held);
        // A folder of "ours" a user made (anyone may add folders to ProgramData) is never trusted.
        let planted = data.join(format!("MYLE-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&planted).unwrap();
        // An elevated runner may default to Administrators as the owner. Model a folder owned by the user explicitly.
        let owner = std::process::Command::new(crate::apps::process::system32("icacls.exe"))
            .arg(&planted)
            .args(["/setowner", &format!("*{sid}")])
            .output()
            .unwrap();
        assert!(owner.status.success(), "{}", String::from_utf8_lossy(&owner.stderr));
        let backups = planted.join("uninstall-backups");
        let refused = hold_backups_folder(&backups, &planted, Some(&sid), false);
        assert_eq!(refused.unwrap_err(), NOT_PROTECTED);
        // G6: making the backups folder, such a folder is moved aside through its
        // own handle, its contents untouched. Only an elevated process can make its replacement.
        std::fs::write(planted.join("theirs.txt"), b"kept").unwrap();
        let made = hold_backups_folder(&backups, &planted, Some(&sid), true);
        if elevated_pipe::is_elevated(std::process::id()) {
            drop(made.unwrap());
            assert!(backups.is_dir());
            assert!(!planted.join("theirs.txt").exists());
        } else {
            assert!(made.is_err());
            assert!(!planted.exists());
        }
        let moved: Vec<PathBuf> = std::fs::read_dir(&data)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(&format!("{}.squatted-", planted.file_name().unwrap().to_string_lossy()))))
            .collect();
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert_eq!(std::fs::read(moved[0].join("theirs.txt")).unwrap(), b"kept");
        let _ = std::fs::remove_dir_all(&moved[0]);
        let _ = std::fs::remove_dir_all(&planted);
        // Never a folder of Windows' own, nor a link.
        assert!(protected::rename_aside(&places().windows[0].join("System32")).is_err());
        let root = Root::new();
        let junction = root.0.join("linked");
        let made = std::process::Command::new(crate::apps::process::system32("cmd.exe"))
            .args(["/c", "mklink", "/J"])
            .arg(&junction)
            .arg(root.0.join("job-1"))
            .output()
            .unwrap();
        assert!(made.status.success());
        let refused = protected::rename_aside(&junction);
        let _ = std::process::Command::new(crate::apps::process::system32("cmd.exe")).args(["/c", "rmdir"]).arg(&junction).output();
        assert!(refused.is_err());
        assert!(root.0.join("job-1").is_dir());
        // A user's folder on the way never passes either.
        let root = Root::new();
        assert_eq!(hold_backups_folder(&root.0.join("job-1"), &root.0.join("none"), Some(&account()), false).unwrap_err(), NOT_PROTECTED);
        // Where the backups are, and the deny list keeps every scanner out of it.
        let folder = admin_backups_root(&account()).unwrap();
        assert_eq!(folder, data.join("MYLE").join("uninstall-backups").join(account()));
        assert!(admin_backups_root(r"S-1-5\..\x").is_err());
        // The deny list holds the helper's folder wherever it is on disk, whether or
        // not it exists on this PC yet (an existing one is administrators-only and
        // cannot even be looked at), so the refusal is checked on a temporary copy.
        let ours = crate::disk_analyzer::protect::parts(&admin_folder().unwrap());
        assert!(places().myle.iter().any(|path| crate::disk_analyzer::protect::parts(path) == ours));
        let fixture = Root::new();
        let places = guard::Places { windows: places().windows.clone(), myle: vec![fixture.0.join("MYLE")], ..Default::default() };
        let inside = fixture.0.join("MYLE").join("uninstall-backups").join(account()).join("job-1");
        assert!(guard::check_path(&inside, &places, None).unwrap_err().contains("MYLE"));
    }

    // E2: a backup is read and deleted only as itself, with a single name.
    #[test]
    fn a_backup_with_another_name_is_never_read_or_deleted() {
        let root = Root::new();
        let file = root.file(&format!("{HEX}.json"));
        let other = root.0.join("other.json");
        std::fs::hard_link(&file, &other).unwrap();
        assert_eq!(protected::open(&file, 1 << 20).unwrap_err(), NOT_OURS);
        assert_eq!(protected::delete(&file).unwrap_err(), NOT_OURS);
        assert!(file.is_file() && other.is_file());
        std::fs::remove_file(&other).unwrap();
        // One name, but the user's: still kept.
        assert!(protected::delete(&file).is_err());
        assert!(file.is_file());
    }

    fn windows() -> PathBuf {
        places().windows[0].clone()
    }

    fn config(kind: u32, start: u32, image: &str) -> services::Config {
        services::Config { kind, start, image: Some(image.into()) }
    }

    // E3: Windows' own services and drivers are never removed.
    #[test]
    fn windows_own_services_boot_drivers_and_svchost_are_kept() {
        let windows = windows();
        let drivers = windows.join(r"System32\drivers");
        let not_installer = |_: &Path| -> Result<bool, String> { Ok(false) };
        let installer = |_: &Path| -> Result<bool, String> { Ok(true) };
        let unreadable = |_: &Path| -> Result<bool, String> { Err("denied".to_string()) };
        let check = |config: &services::Config, driver: bool, owner: &dyn Fn(&Path) -> Result<bool, String>| {
            services::allowed(config, driver, &windows, places(), owner)
        };
        // `disk`: a boot driver of Windows', TrustedInstaller's.
        let disk = config(1, 0, r"System32\drivers\disk.sys");
        assert_eq!(check(&disk, true, &installer).unwrap_err(), WINDOWS_OWN);
        assert_eq!(check(&disk, true, &not_installer).unwrap_err(), WINDOWS_OWN, "boot start alone keeps it");
        // A system-start third-party driver.
        assert_eq!(check(&config(1, 1, r"C:\Program Files\Wand\wand.sys"), true, &not_installer).unwrap_err(), WINDOWS_OWN);
        // TrustedInstaller's program, wherever it is; or one whose owner cannot be read.
        let wand = config(0x10, 3, r#""C:\Program Files\Wand\wand.exe" --service"#);
        assert_eq!(check(&wand, false, &installer).unwrap_err(), WINDOWS_OWN);
        assert_eq!(check(&wand, false, &unreadable).unwrap_err(), WINDOWS_OWN);
        // A shared-process (svchost) service.
        assert_eq!(check(&config(0x20, 3, r"%SystemRoot%\System32\svchost.exe -k netsvcs -p"), false, &not_installer).unwrap_err(), WINDOWS_OWN);
        assert_eq!(check(&config(0x10, 3, r"%SystemRoot%\System32\svchost.exe -k Wand"), false, &not_installer).unwrap_err(), WINDOWS_OWN);
        assert_eq!(check(&config(0x20, 3, r"C:\Program Files\Wand\wandhost.exe"), false, &not_installer).unwrap_err(), WINDOWS_OWN);
        // A program in Windows' own folders.
        assert_eq!(check(&config(0x10, 2, r"C:\Program Files\Windows Defender\MsMpEng.exe"), false, &not_installer).unwrap_err(), WINDOWS_OWN);
        assert_eq!(check(&config(0x10, 3, r"%SystemRoot%\System32\wand.exe"), false, &not_installer).unwrap_err(), WINDOWS_OWN);
        // A third-party demand-start driver's own `System32\drivers\<file>.sys` may go…
        let own = check(&config(1, 3, r"\SystemRoot\System32\drivers\wanddrv.sys"), true, &not_installer).unwrap();
        assert!(inventory::same_path(&own, &drivers.join("wanddrv.sys")), "{}", own.display());
        assert!(check(&config(1, 2, r"System32\drivers\wanddrv.sys"), true, &not_installer).is_ok());
        // …but not one in a folder below it, nor a service claiming to be a driver.
        assert_eq!(check(&config(1, 3, r"System32\drivers\wand\wanddrv.sys"), true, &not_installer).unwrap_err(), WINDOWS_OWN);
        assert!(check(&config(0x10, 3, r"System32\drivers\wanddrv.sys"), true, &not_installer).is_err());
        // A third-party service in its own folder may go.
        assert!(check(&wand, false, &not_installer).is_ok());
        // Windows' own files are TrustedInstaller's, as read from the file itself.
        assert!(protected::owned_by_trusted_installer(&drivers.join("disk.sys")).unwrap());
        assert!(!protected::owned_by_trusted_installer(&std::env::current_exe().unwrap()).unwrap());
    }

    fn text_value(name: &str, value: &str) -> (String, StoredValue) {
        (name.into(), text(value))
    }

    fn dword_value(name: &str, value: u32) -> (String, StoredValue) {
        (name.into(), winreg::RegValue { bytes: value.to_le_bytes().to_vec().into(), vtype: winreg::enums::RegType::REG_DWORD }.into())
    }

    // E5: a service comes back only with a protected program, without its
    // volatile `Enum`, and not while Windows still removes it.
    #[test]
    fn a_service_comes_back_only_with_a_protected_program() {
        let windows = windows();
        let key = r"SYSTEM\CurrentControlSet\Services\WandSvc";
        let service = || {
            let leaf = |name: &str| KeyTree { name: name.into(), values: Vec::new(), children: Vec::new() };
            key_backup(key, vec![leaf("Enum"), leaf("Parameters")], vec![
                text_value("ImagePath", r#""C:\Program Files\Wand\wand.exe" --service"#),
                dword_value("Type", 0x10),
            ])
        };
        let gone = |_: &str| -> Result<Option<Vec<(String, StoredValue)>>, String> { Ok(None) };
        let protected = |_: &Path| -> Result<(), String> { Ok(()) };
        let open = |_: &Path| -> Result<(), String> { Err("anyone may write here".to_string()) };
        let mut backup = service();
        service_restore(&mut backup, &windows, &gone, &protected).unwrap();
        let children: Vec<&str> = backup.tree.children.iter().map(|child| child.name.as_str()).collect();
        assert_eq!(children, ["Parameters"], "never its volatile Enum");
        // The program as it is now must be protected.
        assert_eq!(service_restore(&mut service(), &windows, &gone, &open).unwrap_err(), UNPROTECTED_PROGRAM);
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(path.to_path_buf());
            Ok(())
        };
        service_restore(&mut service(), &windows, &gone, &record).unwrap();
        assert_eq!(seen.take(), [PathBuf::from(r"C:\Program Files\Wand\wand.exe")]);
        // A driver without an ImagePath: its `System32\drivers\<name>.sys`.
        let mut driver = key_backup(r"SYSTEM\CurrentControlSet\Services\WandDrv", Vec::new(), vec![dword_value("Type", 1)]);
        let missing = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(path.to_path_buf());
            Err("missing".into())
        };
        service_restore(&mut driver, &windows, &gone, &missing).unwrap_err();
        assert_eq!(seen.take(), [windows.join(r"System32\drivers\WandDrv.sys")]);
        // A service with nothing to start comes back with nothing.
        let mut bare = key_backup(key, Vec::new(), vec![dword_value("Type", 0x10)]);
        assert_eq!(service_restore(&mut bare, &windows, &gone, &protected).unwrap_err(), UNPROTECTED_PROGRAM);
        // While Windows still removes it: restart first.
        let marked = |_: &str| -> Result<Option<Vec<(String, StoredValue)>>, String> { Ok(Some(vec![dword_value("DeleteFlag", 1)])) };
        assert!(service_restore(&mut service(), &windows, &marked, &protected).unwrap_err().contains("Restart Windows first"));
        // Other keys are not services.
        let mut other = key_backup(r"SOFTWARE\Wand", Vec::new(), Vec::new());
        service_restore(&mut other, &windows, &marked, &open).unwrap();
    }

    // E5: a Run value comes back only with a protected program; others pass.
    #[test]
    fn a_run_value_comes_back_only_with_a_protected_program() {
        let windows = windows();
        let variables = system_variables().unwrap();
        let value = |key: &str, data: &str| ValueBackup {
            hive: Scope::Machine,
            view: View::Registry64,
            key: key.into(),
            name: "Wand".into(),
            value: text(data),
        };
        let run = value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", r#""C:\ProgramData\Wand\wand.exe" --tray"#);
        let open = |_: &Path| -> Result<(), String> { Err("anyone may write here".to_string()) };
        let any = |_: &Path| -> Result<(), String> { Ok(()) };
        let check = |backup: &ValueBackup, program: &dyn Fn(&Path) -> Result<(), String>| {
            run_value_restore(backup, &windows, &variables, program, &any)
        };
        assert_eq!(check(&run, &open).unwrap_err(), UNPROTECTED_PROGRAM);
        let expect = |path: &Path| -> Result<(), String> {
            assert_eq!(path, Path::new(r"C:\ProgramData\Wand\wand.exe"));
            Ok(())
        };
        check(&run, &expect).unwrap();
        let once = value(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce", "wand.exe");
        assert_eq!(check(&once, &any).unwrap_err(), UNPROTECTED_PROGRAM, "no path: unknown");
        check(&value(r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs", "x"), &open).unwrap();
        // Windows' own program is protected; one in a user's folder is not.
        protected::program_protected(&windows.join(r"System32\notepad.exe")).unwrap();
        let root = Root::new();
        assert_eq!(protected::program_protected(&root.file("wand.exe")).unwrap_err(), UNPROTECTED_PROGRAM);
        assert!(protected::program_protected(&root.0.join("missing.exe")).is_err());
    }

    fn task_xml(uri: &str, actions: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><URI>{uri}</URI></RegistrationInfo>
  <Actions Context="Author">{actions}</Actions>
</Task>"#
        )
    }

    // E5, E8: a task comes back only under the path its XML names and with
    // protected programs; E7: one of Windows' own is never removed.
    #[test]
    fn a_task_comes_back_only_as_itself_with_protected_programs() {
        let windows = windows();
        let variables = system_variables().unwrap();
        let exec = |command: &str| format!("<Exec><Command>{command}</Command><Arguments>--update</Arguments></Exec>");
        let xml = task_xml(r"\Wand\Update", &exec("&quot;C:\\Program Files\\Wand\\update.exe&quot;"));
        let ok = |_: &Path| -> Result<(), String> { Ok(()) };
        task_restore(&xml, r"\Wand\Update", &windows, &variables, &ok).unwrap();
        task_restore(&xml, r"\wand\update", &windows, &variables, &ok).unwrap();
        // Another path than its own.
        assert!(task_restore(&xml, r"\Wand\Other", &windows, &variables, &ok).unwrap_err().contains("not the one made"));
        assert!(task_restore(&task_xml("", &exec("wand.exe")), r"\Wand\Update", &windows, &variables, &ok).is_err());
        // G2: every path its arguments name is checked too.
        let with_arguments = task_xml(
            r"\Wand\Update",
            r#"<Exec><Command>C:\Program Files\Wand\update.exe</Command><Arguments>--config="C:\ProgramData\Wand\a.ini" /log:C:\Logs\w.log</Arguments></Exec>"#,
        );
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(path.to_path_buf());
            Ok(())
        };
        task_restore(&with_arguments, r"\Wand\Update", &windows, &variables, &record).unwrap();
        assert_eq!(
            seen.take(),
            [r"C:\Program Files\Wand\update.exe", r"C:\ProgramData\Wand\a.ini", r"C:\Logs\w.log"].map(PathBuf::from)
        );
        let not_ini = |path: &Path| -> Result<(), String> { if path.ends_with("a.ini") { Err("open".into()) } else { Ok(()) } };
        assert_eq!(task_restore(&with_arguments, r"\Wand\Update", &windows, &variables, &not_ini).unwrap_err(), UNPROTECTED_PROGRAM);
        // A script host with no file to run (inline code) is refused.
        let inline = task_xml(r"\Wand\Update", r"<Exec><Command>%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe</Command><Arguments>-EncodedCommand ZQBjAGgAbwA=</Arguments></Exec>");
        assert_eq!(task_restore(&inline, r"\Wand\Update", &windows, &variables, &ok).unwrap_err(), UNPROTECTED_PROGRAM);
        // Its program not protected, or an action that cannot be checked.
        assert_eq!(task_restore(&xml, r"\Wand\Update", &windows, &variables, &|_: &Path| -> Result<(), String> { Err("open".into()) }).unwrap_err(), UNPROTECTED_PROGRAM);
        let com = task_xml(r"\Wand\Update", "<ComHandler><ClassId>{00000000-0000-0000-0000-000000000000}</ClassId></ComHandler>");
        assert_eq!(task_restore(&com, r"\Wand\Update", &windows, &variables, &ok).unwrap_err(), UNPROTECTED_PROGRAM);
        let mixed = task_xml(r"\Wand\Update", &format!("{}<ShowMessage><Title>x</Title></ShowMessage>", exec(r"C:\Wand\a.exe")));
        assert_eq!(task_restore(&mixed, r"\Wand\Update", &windows, &variables, &ok).unwrap_err(), UNPROTECTED_PROGRAM);
        // E7: every program Windows' own: kept.
        let windows_task = task_xml(r"\Wand\Update", &exec(r"%windir%\System32\rundll32.exe"));
        assert_eq!(task_allowed(&windows_task, &windows, places()).unwrap_err(), WINDOWS_OWN);
        assert_eq!(task_allowed(&com, &windows, places()).unwrap_err(), WINDOWS_OWN);
        task_allowed(&xml, &windows, places()).unwrap();
        let both = task_xml(r"\Wand\Update", &format!("{}{}", exec(r"%windir%\System32\cmd.exe"), exec(r"C:\Program Files\Wand\a.exe")));
        task_allowed(&both, &windows, places()).unwrap();
        // XML text.
        assert_eq!(xml_text("a &amp; b &lt;c&gt; &#x41;&#66; &quot;&apos;").unwrap(), "a & b <c> AB \"'");
        assert_eq!(xml_text("&bogus;"), None);
    }

    // E7: firewall rules and event log sources of Windows' own are kept, and
    // so is any file of Windows' own folders.
    #[test]
    fn windows_own_rules_event_sources_and_files_are_kept() {
        let windows = windows();
        let rule = |app: &str| format!("v2.31|Action=Allow|Active=TRUE|Dir=In|App={app}|Name=Wand|");
        firewall::rule_allowed(&rule(r"C:\Program Files\Wand\wand.exe"), &windows, places()).unwrap();
        assert_eq!(firewall::rule_allowed("v2.31|Action=Allow|Dir=In|Name=Core Networking|", &windows, places()).unwrap_err(), WINDOWS_OWN);
        assert_eq!(firewall::rule_allowed(&rule(r"%SystemRoot%\System32\svchost.exe"), &windows, places()).unwrap_err(), WINDOWS_OWN);
        assert_eq!(
            firewall::rule_allowed(&rule(r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe"), &windows, places()).unwrap_err(),
            WINDOWS_OWN
        );
        message_files_allowed(None, places()).unwrap();
        message_files_allowed(Some(r"C:\Program Files\Wand\messages.dll"), places()).unwrap();
        assert_eq!(message_files_allowed(Some(r"%SystemRoot%\System32\netmsg.dll"), places()).unwrap_err(), WINDOWS_OWN);
        assert_eq!(
            message_files_allowed(Some(r"C:\Program Files\Wand\messages.dll;%SystemRoot%\System32\kernel32.dll"), places()).unwrap_err(),
            WINDOWS_OWN
        );
        let root = Root::new();
        let identity = file_identity(&std::env::temp_dir()).unwrap();
        for path in [r"C:\Program Files\Windows Defender\MpCmdRun.exe", r"C:\ProgramData\Microsoft\Wand", r"C:\Program Files\Common Files\Microsoft Shared\Wand"] {
            let request = Request::DeletePath { path: path.into(), identity: identity.clone(), dir: false };
            assert_eq!(check(&request, &root.0, &none()).unwrap_err(), WINDOWS_OWN, "{path}");
        }
    }

    // E6: a restart deletes only an item no one but an administrator can
    // replace, by one name.
    #[test]
    fn a_file_deleted_at_restart_must_be_the_administrators_alone_with_one_name() {
        let root = Root::new();
        let file = root.file("held.dll");
        assert!(protected::item_protected(&file).unwrap_err().contains("Someone other than an administrator"));
        let other = root.0.join("held-2.dll");
        std::fs::hard_link(&file, &other).unwrap();
        assert!(protected::item_protected(&file).unwrap_err().contains("more than one name"));
        protected::item_protected(&windows().join("System32")).unwrap();
    }

    // E8
    #[test]
    fn task_names_are_exact() {
        for path in [r"\Wand.\Update", r"\Wand \Update", r"\Wand\Update.", r"\Wand\Update "] {
            assert!(task_path(path).is_err(), "{path:?}");
        }
        task_path(r"\Wand.Inc\Update Task").unwrap();
    }

    /// The paths `restored_programs_protected` asks about, for a tree at `key`
    /// holding `values` (and `below` under it), every program protected.
    fn asked(key: &str, values: Vec<(String, StoredValue)>, below: Vec<KeyTree>) -> Result<Vec<String>, String> {
        let name = key.rsplit('\\').next().unwrap().to_string();
        let tree = KeyTree { name, values, children: below };
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(path.to_string_lossy().into_owned());
            Ok(())
        };
        let folders = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(format!("folder {}", path.display()));
            Ok(())
        };
        restored_programs_protected(key, &tree, &windows(), &system_variables().unwrap(), &record, &folders)?;
        Ok(seen.take())
    }

    // G2: every value that names a program, and every path its arguments name.
    #[test]
    fn every_program_a_restore_would_start_is_checked_with_its_arguments() {
        let services = r"SYSTEM\CurrentControlSet\Services\WandSvc";
        let parameters = KeyTree { name: "Parameters".into(), values: vec![text_value("ServiceDll", r"%ProgramFiles%\Wand\svc.dll")], children: Vec::new() };
        let performance = KeyTree { name: "Performance".into(), values: vec![text_value("Library", r"C:\Wand\perf.dll"), text_value("Open", "OpenPerf")], children: Vec::new() };
        let seen = asked(
            services,
            vec![
                text_value("ImagePath", r#""C:\Program Files\Wand\svc.exe" -config "C:\ProgramData\Wand\svc.ini""#),
                text_value("FailureCommand", r"C:\Wand\recover.exe"),
                text_value("DisplayName", r"C:\not\a\program.exe"),
            ],
            vec![parameters, performance],
        )
        .unwrap();
        let mut seen = seen;
        seen.sort();
        assert_eq!(
            seen,
            [r"C:\Program Files\Wand\svc.dll", r"C:\Program Files\Wand\svc.exe", r"C:\ProgramData\Wand\svc.ini", r"C:\Wand\perf.dll", r"C:\Wand\recover.exe"]
        );
        // Below a service at any depth, in any control set.
        assert_eq!(asked(r"SYSTEM\ControlSet001\Services\WandSvc\Parameters", vec![text_value("ServiceDll", r"C:\Wand\a.dll")], Vec::new()).unwrap(), [r"C:\Wand\a.dll"]);
        // An uninstall entry's commands.
        let uninstall = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Wand";
        let seen = asked(
            uninstall,
            vec![
                text_value("UninstallString", r#""C:\Program Files (x86)\Wand\unins000.exe" /SILENT"#),
                text_value("QuietUninstallString", r"C:\Wand\q.exe /S"),
                text_value("ModifyPath", r"C:\Wand\m.exe"),
                text_value("DisplayIcon", r"C:\Wand\icon.ico"),
            ],
            Vec::new(),
        )
        .unwrap();
        assert_eq!(seen.len(), 3, "{seen:?}");
        // Class servers, in either view.
        let guid = "{12345678-1234-1234-1234-123456789ABC}";
        let server = |key: String| asked(&key, vec![text_value("", r"C:\Wand\server.dll"), text_value("ThreadingModel", "Both")], Vec::new()).unwrap();
        assert_eq!(server(format!(r"SOFTWARE\Classes\CLSID\{guid}\InprocServer32")), [r"C:\Wand\server.dll"]);
        assert_eq!(server(format!(r"SOFTWARE\Classes\WOW6432Node\CLSID\{guid}\LocalServer32")), [r"C:\Wand\server.dll"]);
        // App Paths: the program, and every folder of its `Path`.
        let seen = asked(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\wand.exe",
            vec![text_value("", r"C:\Wand\wand.exe"), text_value("Path", r"C:\Wand\bin;%ProgramData%\Wand")],
            Vec::new(),
        )
        .unwrap();
        assert_eq!(seen, [r"C:\Wand\wand.exe", r"folder C:\Wand\bin", r"folder C:\ProgramData\Wand"]);
        // A value elsewhere names nothing to check.
        assert!(asked(r"SOFTWARE\Wand", vec![text_value("Path", r"C:\Wand\x.exe")], Vec::new()).unwrap().is_empty());
    }

    // G2: script and loader hosts need a protected file to run; what cannot be
    // checked is refused.
    #[test]
    fn script_and_loader_hosts_and_uncheckable_commands_are_refused() {
        let windows = windows();
        let variables = system_variables().unwrap();
        let ok = |_: &Path| -> Result<(), String> { Ok(()) };
        let check = |command: &str| command_protected(command, &windows, &variables, &ok);
        for command in [
            r"C:\Windows\System32\rundll32.exe shell32.dll,Control_RunDLL",
            r"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -Command Start-Process calc",
            r"C:\Windows\System32\mshta.exe vbscript:Execute(1)",
            r"MsiExec.exe /X{12345678-1234-1234-1234-123456789ABC}",
            r#""C:\Wand\wand.exe" \\server\share\payload.dll"#,
            r"%USERPROFILE%\wand.exe",
            r"%MYLE_NOT_A_VARIABLE%\wand.exe",
            "wand.exe --tray",
        ] {
            assert_eq!(check(command).unwrap_err(), UNPROTECTED_PROGRAM, "{command}");
        }
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |path: &Path| -> Result<(), String> {
            seen.borrow_mut().push(path.to_string_lossy().into_owned());
            Ok(())
        };
        command_protected(r"C:\Windows\System32\rundll32.exe C:\Wand\wand.dll,Start", &windows, &variables, &record).unwrap();
        assert_eq!(seen.take(), [r"C:\Windows\System32\rundll32.exe", r"C:\Wand\wand.dll"]);
        command_protected(r#"%SystemRoot%\System32\cmd.exe /c "C:\Program Files\Wand\run.cmd" start"#, &windows, &variables, &record).unwrap();
        assert_eq!(seen.take(), [r"C:\Windows\System32\cmd.exe", r"C:\Program Files\Wand\run.cmd"]);
        // An unprotected script behind a host is refused like any other path.
        let script_open = |path: &Path| -> Result<(), String> { if path.ends_with("run.cmd") { Err("open".into()) } else { Ok(()) } };
        assert!(command_protected(r#"C:\Windows\System32\cmd.exe /c "C:\Program Files\Wand\run.cmd""#, &windows, &variables, &script_open).is_err());
        // Arguments as Windows splits them.
        assert_eq!(
            split_command(r#"C:\Program Files\Wand\wand.exe --a "b c" d\"e"#),
            (r"C:\Program Files\Wand\wand.exe".to_string(), vec!["--a".to_string(), "b c".into(), "d\"e".into()])
        );
        assert_eq!(argument_paths(r"--log=C:\Logs\a.log;D:\b.txt", false), Ok(vec![PathBuf::from(r"C:\Logs\a.log"), PathBuf::from(r"D:\b.txt")]));
        assert_eq!(argument_paths("abcC:\\x", false), Ok(Vec::new()), "not a path in a word");
        assert!(argument_paths(r"\\server\share\x", false).is_err());
    }

    // G4: only the system's own variables are expanded; a user's or an unknown
    // one is refused.
    #[test]
    fn only_the_systems_variables_are_expanded() {
        let variables = system_variables().unwrap();
        let windows = windows_directory().unwrap();
        assert_eq!(expand_with(r"%SystemRoot%\System32\x.exe", &variables).unwrap(), format!(r"{}\System32\x.exe", windows.display()));
        assert_eq!(expand_with(r"%systemroot%\a", &variables).unwrap(), format!(r"{}\a", windows.display()));
        assert!(expand_with(r"%USERPROFILE%\wand.exe", &variables).is_err());
        assert!(expand_with(r"%APPDATA%\wand.exe", &variables).is_err());
        assert!(expand_with(r"%MYLE_NOT_A_VARIABLE%", &variables).is_err());
        assert_eq!(expand_with(r#""C:\Wand\a.exe" "%1" 100%"#, &variables).unwrap(), r#""C:\Wand\a.exe" "%1" 100%"#);
        assert!(variables.iter().all(|(name, _)| !["USERPROFILE", "APPDATA", "LOCALAPPDATA", "COR_PROFILER"].contains(&name.as_str())));
        assert!(variables.iter().any(|(name, value)| name == "TEMP" && value.ends_with(r"MYLE\uninstall-backups\temp")));
        // The E7 checks use them too: a message file only the user's variable names is kept.
        assert_eq!(message_files_allowed(Some(r"%USERPROFILE%\Wand\messages.dll"), places()).unwrap_err(), WINDOWS_OWN);
        // And the E3/E5 programs: a user's variable names no program.
        assert_eq!(program_of(r"%USERPROFILE%\wand.exe", &windows), None);
        assert_eq!(program_of(r"%SystemRoot%\System32\cmd.exe /c x", &windows), Some(windows.join(r"System32\cmd.exe")));
    }

    // G6: a request larger than the helper reads is never sent.
    #[test]
    fn a_request_too_large_for_the_helper_is_never_sent() {
        let big: StoredValue = winreg::RegValue { bytes: vec![0u8; 600 << 10].into(), vtype: winreg::enums::RegType::REG_BINARY }.into();
        let request = |data: StoredValue| Request::DeleteValue {
            view: View::Registry64,
            key: r"SOFTWARE\Wand".into(),
            name: "Blob".into(),
            data,
            job_id: "job-1".into(),
        };
        assert!(fits(&request(big)).unwrap_err().contains("too large"));
        fits(&request(data())).unwrap();
    }

    // G6: a folder deleted at restart must also be one no one else may add to;
    // only a restore point made is remembered.
    #[test]
    fn a_folder_deleted_at_restart_no_one_else_may_add_to_and_only_a_made_point_is_remembered() {
        // ProgramData: only administrators may move it, but users may add to it.
        assert!(protected::item_protected(&program_data().unwrap()).is_err());
        protected::item_protected(&windows().join("System32")).unwrap();
        *LAST_POINT.lock().unwrap() = None;
        let mut made = 0;
        let off = restore_point_once(false, |_| {
            made += 1;
            RestorePoint::ProtectionOff
        });
        let asked_on = restore_point_once(true, |turn_on| {
            made += 1;
            assert!(turn_on, "asked again, as asked");
            RestorePoint::Created
        });
        let again = restore_point_once(true, |_| {
            made += 1;
            RestorePoint::Failed { message: "no".into() }
        });
        assert_eq!((off, asked_on, again, made), (RestorePoint::ProtectionOff, RestorePoint::Created, RestorePoint::Created, 2));
        *LAST_POINT.lock().unwrap() = None;
        // Only `handle` makes restore points: `act` has no second path to one.
        let account = account();
        let cx = Context { places: places(), backups: &std::env::temp_dir(), account: &account, filters: &none() };
        assert!(matches!(act(Request::RestorePoint { turn_on: true }, &cx), Reply::Refused { .. }));
        assert!(LAST_POINT.lock().unwrap().is_none());
    }

    #[test]
    fn a_task_that_is_not_there_exports_as_none_and_task_xml_is_kept_as_utf16() {
        assert_eq!(tasks::export(r"\MYLE-test-no-such-task").unwrap(), None);
        assert_eq!(tasks::export(r"\MYLE-test-no-such-folder\Task").unwrap(), None);
        let bytes = tasks::utf16_file("<Task>Ελληνικά</Task>");
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "<Task>Ελληνικά</Task>");
    }
}
