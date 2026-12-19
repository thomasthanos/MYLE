use super::cleanup::{self, Backup, Candidate, Target};
use super::elevated::CleanupApproval;
use super::file_backup;
use super::history::{self, Change, ChangeSummary, Job, Restore};
use super::inventory::{self, Identity, Record, Scope};
use super::leftovers::{self, Level, guard::Places};
use super::removal::{self, Outcome, Removal};
use super::{CleanupSummary, Progress, UninstallState, background, review};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

/// The installed apps other than `subject`: what "another installed app uses
/// it" is judged against (`leftovers::scan`, `removal::remove_as_user_among`).
/// Windows may still list the subject itself: during a force uninstall until
/// its entry goes, or a Steam game whose entry outlived it.
pub(super) fn others_than(installed: &[Record], subject: &Record) -> Vec<Record> {
    installed
        .iter()
        .filter(|record| record.identity != subject.identity)
        .cloned()
        .collect()
}

/// Which scanners look for a job's leftovers.
#[derive(Debug, PartialEq)]
enum Sources {
    /// A Steam library folder without a manifest: its shader cache only.
    SteamCache,
    /// The scored scanners (`leftovers::scan`) over the evidence captured
    /// before the uninstaller ran; a Steam game also gets its shortcuts by
    /// App ID and its shader cache.
    Scored { steam: bool },
    /// A job journalled before evidence was captured: the earlier per-file scan.
    Legacy,
}

fn sources(job: &Job) -> Sources {
    if super::steam_cleanup::cache_folder(&job.record) {
        return Sources::SteamCache;
    }
    if job.evidence.is_some() {
        Sources::Scored { steam: super::launchers::steam_id(&job.record).is_some() }
    } else {
        Sources::Legacy
    }
}

/// Every leftover a job's sources find (`sources`), before the checks
/// `scan_live` adds. `others` are the installed apps other than the job's.
pub(super) fn find(job: &Job, others: &[Record], observe: &dyn Fn(&Candidate)) -> Vec<Candidate> {
    let mut found = Vec::new();
    match sources(job) {
        Sources::SteamCache => super::rules::steam_cache_candidates(&job.record, others, &mut found, observe),
        Sources::Scored { steam } => {
            if let Some(evidence) = &job.evidence {
                found = leftovers::scan(evidence, others, observe);
            }
            if steam {
                let start = found.len();
                super::shortcuts::find_steam(&job.record, &mut found);
                found[start..].iter().for_each(observe);
            }
        }
        Sources::Legacy => {
            found = cleanup::find_observed(&job.record, job.root_id.as_ref(), job.uninstaller.as_ref(), others, observe);
            let evidence = leftovers::Evidence::data_identity(&job.record);
            leftovers::files::scan_caches(&evidence, others, &mut found, observe);
        }
    }
    found
}

/// A force uninstall's first finding (spec §2): the app's own entry in
/// Windows' installed list, as an Explicit (Very good) Registry key. It goes
/// with its exact backup; a machine-wide one through the administrator helper.
pub(super) fn entry_finding(record: &Record) -> Option<Candidate> {
    let Identity::Desktop { scope, view, key } = &record.identity else {
        return None;
    };
    Some(Candidate::scored(
        leftovers::registry::place(*scope, *view, key),
        leftovers::registry::ENTRY_DETAIL.into(),
        leftovers::Group::Registry,
        &leftovers::Score { reasons: vec![leftovers::Reason::Explicit] },
        Some(Target::Key { hive: *scope, view: *view, key: key.clone() }),
        None,
        *scope == Scope::Machine,
    ))
}

pub(super) async fn scan(
    state: &UninstallState,
    job: &Job,
) -> Result<(Vec<Candidate>, Arc<Vec<Record>>), String> {
    scan_live(state, job, None, None).await
}

pub(super) async fn scan_with_inventory(
    state: &UninstallState,
    job: &Job,
    inventory: Arc<Vec<Record>>,
) -> Result<Vec<Candidate>, String> {
    scan_live(state, job, None, Some(inventory)).await.map(|(candidates, _)| candidates)
}

const LIVE_LIMIT: usize = 120;

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveStatus {
    Found,
    Review,
    Removed,
    Recycled,
    BackedUp,
    AlreadyGone,
    Scheduled,
    WaitingForFiles,
    Kept,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveFinding {
    key: String,
    label: String,
    category: &'static str,
    size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    status: LiveStatus,
}

/// Whether a leftover is a cache: a cache folder itself, or a file in one
/// (`Cache\Cache_Data\f_0001`). A folder that only lies somewhere below a
/// "Cache" folder (an app installed under `D:\Cache\Apps`) is not.
fn is_cache_path(path: &Path, dir: bool) -> bool {
    const CACHES: [&str; 8] = ["cache", "cacheddata", "gpucache", "code cache", "shadercache", "webcache", "dawncache", "depotcache"];
    let cache = |part: &std::ffi::OsStr| CACHES.contains(&part.to_string_lossy().to_ascii_lowercase().as_str());
    let looked_at = if dir { 1 } else { 3 };
    path.iter().rev().take(looked_at).any(cache)
}

fn cache_target(candidate: &Candidate) -> bool {
    match &candidate.target {
        Some(Target::Path { path, dir, .. }) => is_cache_path(path, *dir),
        Some(Target::File { path, .. }) => is_cache_path(path, false),
        _ => false,
    }
}

fn is_driver(candidate: &Candidate) -> bool {
    matches!(candidate.target, Some(Target::Service { driver: true, .. }))
}

fn live_finding(candidate: &Candidate, status: LiveStatus) -> LiveFinding {
    use leftovers::Group;
    let group = match candidate.target {
        Some(Target::Registry(_) | Target::Key { .. } | Target::Value { .. }) => Group::Registry,
        _ => candidate.view.group,
    };
    let category = match group {
        Group::Files if cache_target(candidate) => "cache",
        Group::Files => "files",
        Group::Cache => "cache",
        Group::AppData => "appData",
        Group::Registry => "registry",
        Group::Services if is_driver(candidate) => "drivers",
        Group::Services | Group::Tasks | Group::Firewall => "system",
    };
    LiveFinding {
        key: cleanup::activity_key(candidate),
        label: candidate.view.label.clone(),
        category,
        size_bytes: candidate.view.size_bytes,
        detail: (category == "drivers").then(|| candidate.view.detail.clone()),
        status,
    }
}

#[derive(Default)]
struct Discovery {
    seen: HashSet<String>,
    pending: Vec<LiveFinding>,
    sent_at: Option<Instant>,
}

impl Discovery {
    fn add(&mut self, candidate: &Candidate, job_id: &str, events: &Channel<Progress>) {
        let finding = live_finding(candidate, LiveStatus::Found);
        if !self.seen.insert(finding.key.clone()) {
            return;
        }
        self.pending.push(finding);
        if self.pending.len() >= 16
            || self
                .sent_at
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(100))
        {
            self.flush(job_id, events);
        }
    }

    fn flush(&mut self, job_id: &str, events: &Channel<Progress>) {
        if self.pending.is_empty() {
            return;
        }
        self.sent_at = Some(Instant::now());
        let _ = events.send(Progress::LeftoversFound {
            job_id: job_id.to_owned(),
            total: self.seen.len(),
            complete: false,
            findings: std::mem::take(&mut self.pending),
        });
    }
}

async fn scan_live(
    state: &UninstallState,
    job: &Job,
    events: Option<Channel<Progress>>,
    inventory: Option<Arc<Vec<Record>>>,
) -> Result<(Vec<Candidate>, Arc<Vec<Record>>), String> {
    if matches!(job.record.identity, Identity::ObsFolder { .. }) {
        return Ok((Vec::new(), Arc::new(Vec::new())));
    }
    let subject = job.clone();
    let (mut candidates, others) = background(move || {
        let installed = match inventory {
            Some(records) => records,
            None => Arc::new(inventory::desktop()?),
        };
        let others = Arc::new(others_than(&installed, &subject.record));
        let feed = RefCell::new(Discovery::default());
        let observe = |candidate: &Candidate| {
            if let Some(events) = &events {
                feed.borrow_mut().add(candidate, &subject.id, events);
            }
        };
        let candidates = find(&subject, &others, &observe);
        if let Some(events) = &events {
            feed.borrow_mut().flush(&subject.id, events);
        }
        Ok((candidates, others))
    })
    .await?;
    candidates.extend(state.monitor.findings(&job.record));
    let candidates = background(move || {
        let places = Places::of_this_pc();
        candidates.retain(|candidate| !candidate.target.as_ref().is_some_and(target_missing));
        for candidate in &mut candidates {
            if let Some(target) = &candidate.target
                && let Err(reason) = check_registry_target(target, &places)
            {
                candidate.view.eligible = false;
                candidate.view.detail = reason;
            }
        }
        candidates.sort_by_key(|candidate| Reverse(candidate.view.level));
        drop_covered_by_folder(&mut candidates);
        let mut candidates = cleanup::prepare_preview(candidates);
        explain_compatibility_dependencies(&mut candidates);
        Ok(candidates)
    })
    .await?;
    // Machine-wide findings that pass the guards are eligible for manual review.
    Ok((candidates, others))
}

/// Drops the per-file findings that a vetted folder already covers.
///
/// Both scanners run over the same leftovers: the older `cleanup::find` lists
/// every file of the app's install folder one by one, and `leftovers::scan`
/// offers that folder as a single finding. The folder is the trustworthy one
/// (`Explicit`, Very good); each file on its own scores lower and can only be
/// "for review", so a user with 57 files saw 57 items he could not act on while
/// the one folder that covers them all was buried among them.
fn drop_covered_by_folder(candidates: &mut Vec<Candidate>) {
    let folders: Vec<PathBuf> = candidates
        .iter()
        .filter(|candidate| candidate.view.eligible && candidate.view.level >= Level::Good)
        .filter_map(|candidate| match &candidate.target {
            Some(Target::Path {
                path, dir: true, ..
            }) => Some(path.clone()),
            _ => None,
        })
        .collect();
    if folders.is_empty() {
        return;
    }
    candidates.retain(|candidate| match &candidate.target {
        Some(Target::File { path, .. })
        | Some(Target::Path {
            path, dir: false, ..
        }) => !folders.iter().any(|folder| inventory::within(path, folder)),
        None if candidate.view.tool.is_none() => {
            let Some(path) = inventory::local_path(Path::new(&candidate.view.label)) else {
                return true;
            };
            !folders
                .iter()
                .any(|folder| inventory::within(&path, folder))
        }
        _ => true,
    });
}

fn automatic(candidate: &Candidate) -> bool {
    candidate.view.eligible
        && !candidate.view.needs_admin
        && candidate.view.level == Level::VeryGood
        && !target_path(candidate).is_some_and(leftovers::files::is_driver_binary)
        && matches!(
            candidate.target,
            Some(
                Target::File { .. }
                    | Target::Path { .. }
                    | Target::Registry(Backup::Value {
                        hive: Scope::User,
                        ..
                    })
                    | Target::Value {
                        hive: Scope::User,
                        ..
                    }
                    // A per-user key goes whole, with its exact backup (`removal`).
                    | Target::Key {
                        hive: Scope::User,
                        ..
                    }
            )
        )
}

pub(super) fn automatic_from_history(candidate: &Candidate) -> bool {
    automatic(candidate) && !candidate.view.contains_personal_data
}

/// Why the automatic cleanup (from History) left a finding in place, for the
/// summary: drivers, shared and machine-wide items, personal data and items
/// with too little evidence each get their own reason.
pub(super) fn kept_reason(candidate: &Candidate) -> String {
    let detail = candidate.view.detail.trim();
    if is_driver(candidate) {
        return format!(
            "Kernel driver: MYLE never removes drivers on its own. Review it and remove it by choosing it.{}",
            if detail.is_empty() { String::new() } else { format!(" {detail}") }
        );
    }
    if target_path(candidate).is_some_and(leftovers::files::is_driver_binary) {
        return "A driver file: MYLE never removes drivers on its own. Review it and remove it by choosing it.".into();
    }
    if !candidate.view.eligible || candidate.target.is_none() {
        // The guards say why (another installed app uses it, a protected place…).
        return if detail.is_empty() {
            "For review only: MYLE cannot remove this item.".into()
        } else {
            detail.into()
        };
    }
    if candidate.view.contains_personal_data {
        return "May hold your saved data, settings or profile. It goes only when you choose it.".into();
    }
    if candidate.view.level != Level::VeryGood {
        let why = candidate.view.reasons.join("; ");
        return format!(
            "Not enough evidence that only this app used it{}. Review it before removing it.",
            if why.is_empty() { String::new() } else { format!(" ({why})") }
        );
    }
    match candidate.target {
        Some(Target::Service { .. }) => "A Windows service: removed only when you choose it.".into(),
        Some(Target::Task { .. }) => "A scheduled task: removed only when you choose it.".into(),
        Some(Target::FirewallRule { .. }) => "A firewall rule: removed only when you choose it.".into(),
        _ if candidate.view.needs_admin => "Needs administrator: machine-wide items are removed only when you choose them.".into(),
        _ => "Removed only when you choose it.".into(),
    }
}

/// A Very good machine-wide finding the automatic cleanup hands to the
/// administrator helper, after every one of the user's own (spec §2: one UAC
/// prompt; declined, they wait for review marked "Needs administrator").
/// Kernel drivers and their files are never removed automatically.
fn automatic_as_admin(candidate: &Candidate) -> bool {
    candidate.view.eligible
        && candidate.view.needs_admin
        && candidate.view.level == Level::VeryGood
        && !target_path(candidate).is_some_and(leftovers::files::is_driver_binary)
        && matches!(
            candidate.target,
            Some(
                Target::Path { .. }
                    | Target::Key { hive: Scope::Machine, .. }
                    | Target::Value { hive: Scope::Machine, .. }
                    | Target::Service { driver: false, .. }
                    | Target::Task { .. }
                    | Target::FirewallRule { .. }
            )
        )
}

/// What the automatic cleanup removes with: the live system (`Live`), or a
/// test's fake.
pub(super) trait Remover {
    /// Whether the app is still verified gone; checked before each item.
    async fn still_gone(&mut self) -> bool;
    /// Journals and removes one finding (`apply_item`); `admin` lets a
    /// machine-wide one go through the administrator helper.
    async fn remove(&mut self, candidate: &Candidate, admin: bool) -> Result<ChangeSummary, String>;
}

struct Live<'a, 'b> {
    state: &'a UninstallState,
    job: &'a Job,
    others: Arc<Vec<Record>>,
    places: Arc<Places>,
    approval: Option<&'b mut CleanupApproval>,
    gone: super::GoneCheck,
}

impl Remover for Live<'_, '_> {
    async fn still_gone(&mut self) -> bool {
        self.gone.still_gone(&self.job.id, &self.job.record).await == Ok(true)
    }

    async fn remove(&mut self, candidate: &Candidate, admin: bool) -> Result<ChangeSummary, String> {
        let approval = if admin { self.approval.as_deref_mut() } else { None };
        apply_item(
            self.state,
            self.job,
            candidate,
            self.others.clone(),
            self.places.clone(),
            ApplyMode::Automatic(approval),
        )
        .await
    }
}

/// Whether the automatic cleanup removes this finding: Very good only, the
/// user's own, and (`admin`, when an approval can be asked for) machine-wide.
fn cleans(candidate: &Candidate, admin: bool) -> bool {
    automatic(candidate) || (admin && automatic_as_admin(candidate))
}

/// The automatic cleanup of one app's findings (spec §2.5.3, §4): only Very
/// good findings, the user's own first, then (`admin`) the machine-wide ones
/// through the administrator helper. Everything else, and whatever could not
/// go, is returned for review; a machine-wide item Windows' approval was
/// declined for stays marked "Needs administrator". Also returns whether the
/// cleanup stopped early (an error, or the app was detected again).
pub(super) async fn clean(
    mut candidates: Vec<Candidate>,
    (job_id, app_name): (&str, &str),
    admin: bool,
    remover: &mut impl Remover,
    summary: &mut CleanupSummary,
    emit: &mut (impl FnMut(Progress) + Send),
) -> (Vec<Candidate>, bool) {
    // The user's own first, then what needs the helper; compatibility entries
    // last of all, once the files they name are gone (`cleanup_order`).
    candidates.sort_by_key(|candidate| {
        let order = cleanup_order(candidate);
        (order.0 == 2, admin && automatic_as_admin(candidate), order)
    });
    let mut remaining = Vec::new();
    let mut handled_folders: Vec<(PathBuf, LiveStatus)> = Vec::new();
    let mut cleaning = false;
    let mut stopped = false;
    for candidate in candidates {
        if let Some((_, status)) = target_path(&candidate).and_then(|path| {
            handled_folders.iter().find(|(folder, _)| inventory::within(path, folder))
        }) {
            emit(Progress::LeftoverHandled {
                job_id: job_id.to_owned(),
                key: cleanup::activity_key(&candidate),
                status: *status,
            });
            continue;
        }
        if stopped || !cleans(&candidate, admin) {
            remaining.push(candidate);
            continue;
        }
        if !remover.still_gone().await {
            summary.error =
                Some("MYLE could no longer verify that the app was gone. Cleanup stopped.".into());
            stopped = true;
            remaining.push(candidate);
            continue;
        }
        if !cleaning {
            emit(Progress::CleaningLeftovers {
                app_name: app_name.to_owned(),
            });
            cleaning = true;
        }
        let key = cleanup::activity_key(&candidate);
        let elevate = admin && automatic_as_admin(&candidate);
        let status = match remover.remove(&candidate, elevate).await {
            Ok(change) if matches!(change.status.as_str(), "removed" | "recycled" | "backedUp") => {
                let status = match change.status.as_str() {
                    "backedUp" => LiveStatus::BackedUp,
                    "recycled" => LiveStatus::Recycled,
                    _ => LiveStatus::Removed,
                };
                summary.removed += 1;
                if change.status != "backedUp" {
                    summary.freed_bytes = summary.freed_bytes.saturating_add(candidate.view.size_bytes.unwrap_or_default());
                }
                if let Some(Target::Path {
                    path, dir: true, ..
                }) = &candidate.target
                {
                    handled_folders.push((path.clone(), status));
                }
                status
            }
            Ok(change) if change.status == "alreadyGone" => {
                summary.already_gone += 1;
                LiveStatus::AlreadyGone
            }
            Ok(change) if change.status == "scheduled" => {
                summary.scheduled += 1;
                LiveStatus::Scheduled
            }
            Ok(change) => {
                summary.failed += usize::from(change.status == "failed");
                let mut candidate = candidate;
                if matches!(change.status.as_str(), "protected" | "changed") {
                    candidate.view.eligible = false;
                }
                // Kept because it needs administrator rights (declined, or
                // no approval to ask with): it waits for review as such.
                if change.status == "kept"
                    && (elevate || change.message.as_deref() == Some(NEEDS_ADMINISTRATOR))
                {
                    candidate.view.needs_admin = true;
                }
                if let Some(message) = change.message {
                    candidate.view.detail = message;
                }
                let waiting = change.status == "waitingForFiles";
                remaining.push(candidate);
                if waiting {
                    LiveStatus::WaitingForFiles
                } else {
                    LiveStatus::Kept
                }
            }
            Err(error) => {
                summary.error = Some(error);
                stopped = true;
                remaining.push(candidate);
                LiveStatus::Kept
            }
        };
        emit(Progress::LeftoverHandled {
            job_id: job_id.to_owned(),
            key,
            status,
        });
    }
    (remaining, stopped)
}

fn target_path(candidate: &Candidate) -> Option<&Path> {
    match candidate.target.as_ref()? {
        Target::File { path, .. } | Target::Path { path, .. } => Some(path),
        _ => None,
    }
}

fn compatibility_executable(target: &Target) -> Option<&Path> {
    match target {
        Target::Value { key, name, .. } | Target::Registry(Backup::Value { key, name, .. })
            if cleanup::is_compatibility_key(key) =>
        {
            Some(Path::new(name))
        }
        _ => None,
    }
}

fn compatibility_waits_for_files(target: &Target) -> bool {
    compatibility_executable(target).is_some_and(|path| !inventory::missing_on_local_drive(path))
}

const WAITING_FOR_FILES: &str = "Windows could not confirm the executable is gone. Check the file, then run Clean leftovers again.";
const REGISTRY_RESCAN: &str = "The Registry value changed after the scan. Scan again to check the current entry.";

fn explain_compatibility_dependencies(candidates: &mut [Candidate]) {
    let paths: Vec<_> = candidates
        .iter()
        .filter(|candidate| candidate.view.eligible)
        .filter_map(|candidate| match candidate.target.as_ref()? {
            Target::Path { path, dir, .. } => Some((path.clone(), *dir)),
            Target::File { path, .. } => Some((path.clone(), false)),
            _ => None,
        })
        .collect();
    for candidate in candidates
        .iter_mut()
        .filter(|candidate| candidate.view.eligible)
    {
        let Some(executable) = candidate.target.as_ref().and_then(compatibility_executable) else {
            continue;
        };
        if inventory::missing_on_local_drive(executable) {
            continue;
        }
        let can_remove_files = paths.iter().any(|(path, dir)| {
            inventory::same_path(executable, path) || (*dir && inventory::within(executable, path))
        });
        if can_remove_files {
            candidate.view.detail = "Select the executable or its folder as well. MYLE removes the files before clearing this Registry entry.".into();
        } else {
            candidate.view.eligible = false;
            candidate.view.detail = WAITING_FOR_FILES.into();
        }
    }
}

/// Keep system entries first, then files, then compatibility entries that
/// require the executable to be gone.
pub(super) fn cleanup_order(candidate: &Candidate) -> (u8, usize) {
    if candidate
        .target
        .as_ref()
        .and_then(compatibility_executable)
        .is_some()
    {
        (2, 0)
    } else if let Some(path) = target_path(candidate) {
        (1, path.components().count())
    } else {
        (0, 0)
    }
}

// Only an explicit not-found result is enough. An inaccessible drive or a
// Registry read failure cannot confirm that a leftover is gone.
fn target_missing(target: &Target) -> bool {
    let (hive, view, key, name) = match target {
        Target::File { path, .. } | Target::Path { path, .. } => {
            return std::fs::symlink_metadata(path)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && inventory::missing_on_local_drive(path);
        }
        Target::Key { hive, view, key }
        | Target::Registry(Backup::Entry {
            hive, view, key, ..
        }) => (*hive, *view, key, None),
        Target::Value {
            hive,
            view,
            key,
            name,
            ..
        }
        | Target::Registry(Backup::Value {
            hive,
            view,
            key,
            name,
            ..
        }) => (*hive, *view, key, Some(name.as_str())),
        _ => return false,
    };
    cleanup::registry_present(hive, view, key, name) == Ok(false)
}

fn check_registry_target(target: &Target, places: &Places) -> Result<(), String> {
    match target {
        Target::Key {
            hive: Scope::Machine,
            key,
            ..
        } => super::elevated::machine_key(key, places, false),
        Target::Value {
            hive: Scope::Machine,
            key,
            name,
            ..
        } => super::elevated::machine_value(key, name, places),
        Target::Key { hive, key, .. } => leftovers::guard::check_key(*hive, key, places),
        Target::Value {
            hive, key, name, ..
        } => leftovers::guard::check_value(*hive, key, name, places),
        _ => Ok(()),
    }
}

/// Scans a removed app's leftovers and, when the job asked for it, removes the
/// Very good ones (`clean`). `approval` lets machine-wide ones go through the
/// administrator helper; one approval serves a whole queue.
pub(super) async fn finish(
    state: &UninstallState,
    job: &Job,
    events: Option<&Channel<Progress>>,
    offer_review: bool,
    approval: Option<&mut CleanupApproval>,
) -> CleanupSummary {
    let mut summary = CleanupSummary::default();
    *super::lock(&state.review) = None;
    if let Some(events) = events {
        let _ = events.send(Progress::ScanningLeftovers {
            app_name: job.name().to_owned(),
        });
    }
    let (candidates, others) = match scan_live(state, job, events.cloned(), None).await {
        Ok(result) => result,
        Err(error) => {
            summary.error = Some(error);
            return summary;
        }
    };
    let admin = approval.is_some();
    if let Some(events) = events {
        let _ = events.send(Progress::LeftoversFound {
            job_id: job.id.clone(),
            total: candidates.len(),
            complete: true,
            findings: candidates
                .iter()
                .filter(|item| is_driver(item))
                .chain(candidates.iter().filter(|item| !is_driver(item)))
                .take(LIVE_LIMIT)
                .map(|item| {
                    live_finding(
                        item,
                        if job.auto_cleanup && cleans(item, admin) {
                            LiveStatus::Found
                        } else {
                            LiveStatus::Review
                        },
                    )
                })
                .collect(),
        });
    }
    if candidates.is_empty() {
        return summary;
    }
    let (remaining, stopped) = if job.auto_cleanup {
        let mut remover = Live {
            state,
            job,
            others,
            places: Arc::new(Places::of_this_pc()),
            approval,
            gone: super::GoneCheck::default(),
        };
        let mut emit = |event: Progress| {
            if let Some(events) = events {
                let _ = events.send(event);
            }
        };
        clean(candidates, (job.id.as_str(), job.name()), admin, &mut remover, &mut summary, &mut emit).await
    } else {
        let mut candidates = candidates;
        candidates.sort_by_key(cleanup_order);
        (candidates, false)
    };
    summary.remaining = remaining.len();
    if offer_review && !remaining.is_empty() && !stopped {
        summary.preview = Some(review(state, job.clone(), remaining, false));
    }
    summary
}

enum Preparation {
    Ready(Option<Backup>),
    AlreadyGone,
    Changed,
    WaitingForFiles,
    Protected(String),
}

fn prepare_target(target: &Target, places: &Places) -> Result<Preparation, String> {
    if target_missing(target) {
        return Ok(Preparation::AlreadyGone);
    }
    if let Err(reason) = check_registry_target(target, places) {
        return Ok(Preparation::Protected(reason));
    }
    if compatibility_waits_for_files(target) {
        return Ok(Preparation::WaitingForFiles);
    }
    let (view, key, name, expected) = match target {
        Target::Value {
            hive: Scope::User,
            view,
            key,
            name,
            data,
        }
        | Target::Registry(Backup::Value {
            hive: Scope::User,
            view,
            key,
            name,
            before: data,
            ..
        }) => (view, key, name, data),
        Target::Registry(backup) => return Ok(Preparation::Ready(Some(backup.clone()))),
        _ => return Ok(Preparation::Ready(None)),
    };
    match Backup::of_cleanup_value(*view, key, name)? {
        Some(backup) if matches!(&backup, Backup::Value { before, .. } if before == expected) => {
            Ok(Preparation::Ready(Some(backup)))
        }
        Some(_) => Ok(Preparation::Changed),
        None => Ok(Preparation::AlreadyGone),
    }
}

pub(super) enum ApplyMode<'a> {
    /// The automatic cleanup (Very good findings only). With an approval, a
    /// machine-wide finding goes through the administrator helper.
    Automatic(Option<&'a mut CleanupApproval>),
    /// Items the user selected by name (`uninstall_apply`, a force uninstall).
    Reviewed(&'a mut CleanupApproval),
}

/// Why the automatic cleanup kept a machine-wide folder for review.
const NOT_AUTOMATIC: &str = "The folder holds items MYLE never removes automatically. Review it.";
/// Why an item was kept: only an administrator may remove it, and no approval
/// was asked for (the automatic cleanup marks it "Needs administrator").
const NEEDS_ADMINISTRATOR: &str = "Windows requires administrator approval for this item.";

pub(super) async fn apply_item(
    state: &UninstallState,
    job: &Job,
    candidate: &Candidate,
    others: Arc<Vec<Record>>,
    places: Arc<Places>,
    mode: ApplyMode<'_>,
) -> Result<ChangeSummary, String> {
    let automatic = matches!(mode, ApplyMode::Automatic(_));
    let own_app_data = candidate.view.group == leftovers::Group::AppData
        && candidate.view.level == Level::VeryGood && !candidate.view.needs_admin;
    let target = candidate
        .target
        .clone()
        .filter(|_| candidate.view.eligible)
        .ok_or("This item is for review only.")?;
    let check_target = target.clone();
    let check_places = places.clone();
    let preparation = background(move || prepare_target(&check_target, &check_places)).await;
    let (status, message, backup) = match preparation {
        Ok(Preparation::Ready(backup)) => ("pending", None, backup),
        Ok(Preparation::AlreadyGone) => ("alreadyGone", None, None),
        Ok(Preparation::Changed) => (
            "changed",
            Some(REGISTRY_RESCAN.into()),
            None,
        ),
        Ok(Preparation::Protected(reason)) => ("protected", Some(reason), None),
        Ok(Preparation::WaitingForFiles) => ("waitingForFiles", Some(WAITING_FOR_FILES.into()), None),
        Err(error) => ("failed", Some(error), None),
    };
    let mut change = Change {
        id: uuid::Uuid::new_v4().simple().to_string(),
        job_id: job.id.clone(),
        label: candidate.view.label.clone(),
        status: status.into(),
        message,
        backup,
        restore: None,
        file: match &target {
            Target::File { path, identity, .. } | Target::Path { path, identity, .. } => {
                Some((path.clone(), identity.clone()))
            }
            _ => None,
        },
        boot_record: None,
    };
    // Record a recoverable change before touching Windows, including the exact
    // Registry value where one is being removed.
    state.edit(|journal| {
        journal.changes.push(change.clone());
        Ok(())
    })?;
    if status != "pending" {
        return Ok(ChangeSummary::from(&change));
    }

    let subject = job.record.clone();
    let job_id = job.id.clone();
    // Kept for the administrator path below: the closure moves the originals.
    let admin_job = job.id.clone();
    let admin_target = target.clone();
    let executables = job
        .evidence
        .as_ref()
        .map(|evidence| evidence.executables.clone())
        .unwrap_or_default();
    let admin_executables = executables.clone();
    let backup_executables = executables.clone();
    let user_places = Arc::clone(&places);
    let user_others = Arc::clone(&others);
    let mut result = background(move || {
        Ok(match &target {
            Target::Registry(backup) => {
                if matches!(backup, Backup::Value { .. })
                    && cleanup::root(&subject)
                        .is_some_and(|root| cleanup::owned_by_other(&root, &user_others))
                {
                    Removal::failed(
                        "Another installation now uses this folder. The Registry value was kept.",
                    )
                } else {
                    let result = if matches!(backup, Backup::Value { .. }) {
                        backup.remove_if_unchanged()
                    } else {
                        backup.remove()
                    };
                    result.map_or_else(Removal::failed, |()| Removal::done(Outcome::Removed))
                }
            }
            Target::File { .. } => cleanup::recycle_target(&target, &user_others, &subject)
                .map_or_else(Removal::failed, |()| Removal::done(Outcome::Recycled)),
            Target::Path {
                path,
                identity,
                dir: true,
            } if automatic => {
                let check = path.clone();
                removal::remove_path_checked(path, identity, true, &user_places, &user_others, move || {
                    leftovers::files::automatic_directory_is_safe(&check, &executables, own_app_data)
                })
            }
            _ => removal::remove_as_user_among(&target, &job_id, &user_places, &user_others),
        })
    })
    .await
    .unwrap_or_else(Removal::failed);
    // A machine-wide item (a `Program Files` folder, an `HKLM` key or value, a
    // service, a task, a firewall rule) cannot be removed by this account, so
    // the attempt above came back as `NeedsAdmin`. The user asked for this item
    // by name, or it is a Very good finding of the automatic cleanup, so
    // Windows is asked once for administrator approval through the helper,
    // which also writes the backup into this job's folder. Without an
    // approval (no automatic elevation asked for) it is kept for review.
    let approval = match mode {
        ApplyMode::Reviewed(approval) => Some(approval),
        ApplyMode::Automatic(approval) => approval,
    };
    if candidate.view.needs_admin
        && matches!(result.outcome, Outcome::NeedsAdmin)
        && let Some(approval) = approval
    {
        // The helper does not look inside a folder: the automatic cleanup
        // checks first that it holds nothing it never removes on its own.
        let unsafe_folder = match &admin_target {
            Target::Path { path, dir: true, .. } if automatic => {
                let folder = path.clone();
                !background(move || Ok(leftovers::files::automatic_directory_is_safe(&folder, &admin_executables, false)))
                    .await
                    .unwrap_or(false)
            }
            _ => false,
        };
        result = if unsafe_folder {
            Removal::failed(NOT_AUTOMATIC)
        } else {
            let (outcome, restore) = removal::remove_as_admin(&admin_target, &admin_job, approval).await;
            Removal { outcome, restore, backup: None }
        };
    }
    if (!automatic || own_app_data) && !candidate.view.needs_admin && result.outcome == Outcome::TooLargeForBin
        && matches!(admin_target, Target::Path { .. })
    {
        // Save the undo information first so a crash after the move is recoverable.
        change.restore = Some(Restore::MovedFile);
        state.edit(|journal| {
            let saved = journal.changes.iter_mut().find(|saved| saved.id == change.id)
                .ok_or("The cleanup record is missing.")?;
            saved.restore = change.restore.clone();
            Ok(())
        })?;
        let move_record = change.clone();
        result = match background(move || Ok(file_backup::remove(&move_record, &places, &others, |path| {
            !automatic || leftovers::files::automatic_directory_is_safe(path, &backup_executables, own_app_data)
        }))).await? {
            Ok(()) => Removal { outcome: Outcome::Removed, restore: Some(Restore::MovedFile), backup: None },
            Err(error) => Removal::failed(error),
        };
    }
    change.restore = result.restore;
    match result.outcome {
        Outcome::Recycled => change.status = "recycled".into(),
        Outcome::Removed => {
            if matches!(change.restore, Some(Restore::MovedFile)) {
                change.status = "backedUp".into();
                change.message = Some(file_backup::MOVED.into());
            } else {
                change.status = "removed".into();
            }
        }
        Outcome::Scheduled => {
            change.status = "scheduled".into();
            change.message = Some("Windows will remove this item after a restart.".into());
            // History checks it once Windows has restarted since (`settle_scheduled`).
            change.boot_record = history::boot_record().await;
        }
        Outcome::NeedsAdmin | Outcome::TooLargeForBin => {
            change.status = "kept".into();
            change.message = Some(
                if matches!(result.outcome, Outcome::NeedsAdmin) {
                    NEEDS_ADMINISTRATOR
                } else {
                    "The Recycle Bin couldn't take this item. Open the cleanup details to choose how to remove it."
                }
                .into(),
            );
        }
        Outcome::Failed(message) if message == crate::elevated_pipe::DECLINED || message == NOT_AUTOMATIC => {
            change.status = "kept".into();
            change.message = Some(message);
        }
        Outcome::Failed(message) if message == cleanup::COMPATIBILITY_BLOCKED => {
            change.status = "waitingForFiles".into();
            change.message = Some(WAITING_FOR_FILES.into());
        }
        Outcome::Failed(message) => {
            // An uninstaller or Windows can remove the item while this attempt is in flight.
            if background(move || Ok(target_missing(&admin_target))).await.unwrap_or(false) {
                change.status = "alreadyGone".into();
            } else if message == cleanup::REGISTRY_VALUE_CHANGED {
                change.status = "changed".into();
                change.message = Some(REGISTRY_RESCAN.into());
            } else {
                change.status = "failed".into();
                change.message = Some(message);
            }
        }
    }
    state.edit(|journal| {
        *journal
            .changes
            .iter_mut()
            .find(|saved| saved.id == change.id)
            .ok_or("The cleanup record is missing.")? = change.clone();
        Ok(())
    })?;
    Ok(ChangeSummary::from(&change))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cache_folders_and_their_files_are_called_cache() {
        assert!(is_cache_path(Path::new(r"C:\Users\A\AppData\Local\App\GPUCache"), true));
        assert!(is_cache_path(Path::new(r"C:\Users\A\AppData\Local\App\Cache\Cache_Data\f_0001"), false));
        // An app folder that happens to sit below a folder named "Cache".
        assert!(!is_cache_path(Path::new(r"D:\Cache\Apps\Tool"), true));
        assert!(!is_cache_path(Path::new(r"D:\Cache\Apps\Tool\bin\tool.dll"), false));
    }

    #[test]
    fn kept_findings_say_why_they_stayed() {
        let driver = Candidate::scored(
            "fixturedrv".into(),
            "Kernel driver · Running · C:\\Windows\\System32\\drivers\\fixturedrv.sys".into(),
            leftovers::Group::Services,
            &leftovers::Score { reasons: vec![leftovers::Reason::Explicit] },
            Some(Target::Service { name: "fixturedrv".into(), driver: true }),
            None,
            true,
        );
        assert!(!automatic_from_history(&driver));
        assert!(kept_reason(&driver).starts_with("Kernel driver: MYLE never removes drivers on its own."));
        assert!(kept_reason(&driver).contains("Running"));
        let mut shared = Candidate::new("Shared folder".into(), "Another installed app uses this folder.", None);
        shared.view.eligible = false;
        assert_eq!(kept_reason(&shared), "Another installed app uses this folder.");
        let mut profile = Candidate::new(
            "Profile".into(),
            "",
            Some(Target::Path { path: std::env::temp_dir(), identity: cleanup::file_identity(&std::env::temp_dir()).unwrap(), dir: true }),
        );
        profile.view.level = Level::VeryGood;
        profile.view.contains_personal_data = true;
        assert!(kept_reason(&profile).starts_with("May hold your saved data"));
        profile.view.contains_personal_data = false;
        profile.view.level = Level::Good;
        profile.view.reasons = vec!["Same name as the app"];
        assert!(kept_reason(&profile).contains("Not enough evidence"));
        assert!(kept_reason(&profile).contains("Same name as the app"));
    }

    #[test]
    fn compatibility_entries_follow_their_files_in_cleanup() {
        let folder =
            leftovers::long_temp_dir().join(format!("myle-compat-order-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let executable = folder.join("fixture.exe");
        std::fs::write(&executable, "fixture").unwrap();
        let trace = Target::Value {
            hive: Scope::User,
            view: super::super::inventory::View::Registry64,
            key: r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store".into(),
            name: executable.to_str().unwrap().into(),
            data: winreg::RegValue { bytes: vec![1].into(), vtype: winreg::enums::RegType::REG_BINARY }.into(),
        };
        let trace_finding = Candidate::new(
            "Registry".into(),
            "Compatibility Assistant",
            Some(trace.clone()),
        );
        let mut without_files = [trace_finding.clone()];
        explain_compatibility_dependencies(&mut without_files);
        let waiting = compatibility_waits_for_files(&trace);
        let mut selected = [
            trace_finding.clone(),
            Candidate::new(
                "Folder".into(),
                "App folder",
                Some(Target::Path {
                    path: folder.clone(),
                    identity: cleanup::file_identity(&folder).unwrap(),
                    dir: true,
                }),
            ),
        ];
        explain_compatibility_dependencies(&mut selected);
        selected.sort_by_key(cleanup_order);

        std::fs::remove_file(executable).unwrap();
        std::fs::remove_dir(folder).unwrap();
        let mut after = [trace_finding];
        explain_compatibility_dependencies(&mut after);

        assert!(waiting);
        assert!(!without_files[0].view.eligible);
        assert_eq!(without_files[0].view.detail, WAITING_FOR_FILES);
        assert_eq!(selected[0].view.label, "Folder");
        assert!(selected[1].view.eligible);
        assert!(
            selected[1]
                .view
                .detail
                .contains("Select the executable or its folder")
        );
        assert!(!compatibility_waits_for_files(&trace));
        assert!(after[0].view.eligible);
    }

    #[test]
    fn leftovers_that_disappear_between_scan_and_cleanup_are_already_gone() {
        use super::super::inventory::View;
        let value_key = format!(r"Software\MYLE-test-{}", uuid::Uuid::new_v4());
        let (key, _) = Scope::User.key().create_subkey(&value_key).unwrap();
        key.set_value("Target", &"before").unwrap();
        let target = Target::Value {
            hive: Scope::User,
            view: View::Registry64,
            key: value_key.clone(),
            name: "Target".into(),
            data: key.get_raw_value("Target").unwrap().into(),
        };
        let places = Places::of_this_pc();
        assert!(matches!(
            prepare_target(&target, &places),
            Ok(Preparation::Ready(Some(_)))
        ));
        key.set_value("Target", &"replacement").unwrap();
        assert!(matches!(
            prepare_target(&target, &places),
            Ok(Preparation::Changed)
        ));
        key.delete_value("Target").unwrap();
        assert!(matches!(
            prepare_target(&target, &places),
            Ok(Preparation::AlreadyGone)
        ));
        drop(key);
        Scope::User.key().delete_subkey(&value_key).unwrap();
        assert!(matches!(
            prepare_target(&target, &places),
            Ok(Preparation::AlreadyGone)
        ));

        let path =
            leftovers::long_temp_dir().join(format!("myle-leftover-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, "fixture").unwrap();
        let identity = cleanup::file_identity(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let target = Target::Path {
            path,
            identity,
            dir: false,
        };
        assert!(matches!(
            prepare_target(&target, &places),
            Ok(Preparation::AlreadyGone)
        ));
    }

    #[test]
    fn an_existing_protected_registry_root_is_kept_before_elevation() {
        let target = Target::Key {
            hive: Scope::Machine,
            view: super::super::inventory::View::Registry64,
            key: r"Software\Classes".into(),
        };
        assert!(matches!(
            prepare_target(&target, &Places::of_this_pc()),
            Ok(Preparation::Protected(_))
        ));
    }

    /// The old per-file scanner and the new folder scanner both run: the 57
    /// files of an install folder must not bury the one folder that covers them.
    #[test]
    fn a_trusted_folder_covers_the_files_the_old_scanner_lists() {
        use super::super::cleanup::FileIdentity;
        use leftovers::{Group, Reason, Score};
        // A real identity, read from a throwaway file (the field itself is private).
        let probe = std::env::temp_dir().join(format!("myle-cover-{}", uuid::Uuid::new_v4()));
        std::fs::write(&probe, b"x").unwrap();
        let id: FileIdentity = cleanup::file_identity(&probe).unwrap();
        let _ = std::fs::remove_file(&probe);
        let folder = PathBuf::from(r"C:\Program Files\SystemInformer");
        let inside = folder.join("SystemInformer.exe");
        let outside = PathBuf::from(r"C:\Elsewhere\other.txt");
        let target_path = |path: &Path, dir: bool| Target::Path {
            path: path.to_path_buf(),
            identity: id.clone(),
            dir,
        };
        let target_file = |path: &Path| Target::File {
            path: path.to_path_buf(),
            root: path.parent().unwrap_or(path).to_path_buf(),
            root_id: id.clone(),
            identity: id.clone(),
            shortcut_hash: None,
        };
        let candidate = |label: &str, reasons: Vec<Reason>, target: Target| {
            Candidate::scored(
                label.to_string(),
                String::new(),
                Group::Files,
                &Score { reasons },
                Some(target),
                None,
                true,
            )
        };
        let mut candidates = vec![
            candidate("folder", vec![Reason::Explicit], target_path(&folder, true)),
            candidate("inside", vec![Reason::Generic], target_file(&inside)),
            Candidate::new(
                folder.join("build.cat").display().to_string(),
                "Ownership or purpose could not be verified. Kept.",
                None,
            ),
            candidate("outside", vec![Reason::Generic], target_file(&outside)),
        ];
        drop_covered_by_folder(&mut candidates);
        let labels: Vec<&str> = candidates.iter().map(|c| c.view.label.as_str()).collect();
        assert_eq!(
            labels,
            ["folder", "outside"],
            "the folder covers what is inside it"
        );
    }

    #[test]
    fn automatic_cleanup_requires_a_verified_local_target() {
        use super::super::inventory::View;
        use leftovers::{Group, Reason, Score};
        let value = Candidate::scored(
            "Compatibility Assistant".into(),
            String::new(),
            Group::Registry,
            &Score {
                reasons: vec![Reason::Explicit],
            },
            Some(Target::Value {
                hive: Scope::User,
                view: View::Registry64,
                key: "fixture".into(),
                name: "value".into(),
                data: winreg::RegValue {
                    bytes: vec![1].into(),
                    vtype: winreg::enums::RegType::REG_BINARY,
                }
                .into(),
            }),
            None,
            false,
        );
        assert!(automatic_from_history(&value));
        let mut personal = value.clone();
        personal.view.contains_personal_data = true;
        assert!(automatic(&personal));
        assert!(!automatic_from_history(&personal));
        let mut uncertain = value.clone();
        uncertain.view.level = Level::Good;
        assert!(!automatic(&uncertain));
        let mut admin = value.clone();
        admin.view.needs_admin = true;
        assert!(!automatic(&admin));
        let mut review_only = value;
        review_only.view.eligible = false;
        assert!(!automatic(&review_only));
    }

    use super::super::inventory::View;
    use leftovers::{Group, Reason, Score};

    fn data() -> cleanup::StoredValue {
        winreg::RegValue { bytes: vec![1].into(), vtype: winreg::enums::RegType::REG_BINARY }.into()
    }

    fn finding(label: &str, reasons: Vec<Reason>, target: Target, size: Option<u64>) -> Candidate {
        let needs_admin = matches!(target, Target::Key { hive: Scope::Machine, .. } | Target::Value { hive: Scope::Machine, .. });
        Candidate::scored(label.into(), String::new(), Group::Registry, &Score { reasons }, Some(target), size, needs_admin)
    }

    fn user_value(name: &str) -> Target {
        Target::Value { hive: Scope::User, view: View::Registry64, key: "fixture".into(), name: name.into(), data: data() }
    }

    fn key(hive: Scope, key: &str) -> Target {
        Target::Key { hive, view: View::Registry64, key: key.into() }
    }

    /// The automatic cleanup's remover, without Windows: removes what it is
    /// given; a machine-wide item without `admin` comes back as the live one
    /// does ("Windows requires administrator approval"), and with it as
    /// `admin_reply` says (the helper's answer, or the declined prompt).
    struct Fake {
        calls: Vec<(String, bool)>,
        admin_reply: (&'static str, Option<&'static str>),
    }

    impl Fake {
        fn new(admin_reply: (&'static str, Option<&'static str>)) -> Self {
            Self { calls: Vec::new(), admin_reply }
        }
    }

    impl Remover for Fake {
        async fn still_gone(&mut self) -> bool {
            true
        }

        async fn remove(&mut self, candidate: &Candidate, admin: bool) -> Result<ChangeSummary, String> {
            self.calls.push((candidate.view.label.clone(), admin));
            let (status, message) = match (candidate.view.needs_admin, admin) {
                (false, _) if candidate.view.group == Group::AppData => ("backedUp", None),
                (false, _) => ("removed", None),
                (true, false) => ("kept", Some(NEEDS_ADMINISTRATOR)),
                (true, true) => self.admin_reply,
            };
            Ok(ChangeSummary {
                id: "c".into(),
                job_id: "j".into(),
                label: candidate.view.label.clone(),
                status: status.into(),
                message: message.map(str::to_string),
                can_restore: false,
                app: None,
            })
        }
    }

    async fn cleaned(candidates: Vec<Candidate>, fake: &mut Fake) -> (CleanupSummary, Vec<Candidate>, Vec<Progress>) {
        let mut summary = CleanupSummary::default();
        let mut events = Vec::new();
        let (remaining, stopped) =
            clean(candidates, ("j", "Wand"), true, fake, &mut summary, &mut |event| events.push(event)).await;
        assert!(!stopped);
        (summary, remaining, events)
    }

    fn labels(candidates: &[Candidate]) -> Vec<&str> {
        candidates.iter().map(|c| c.view.label.as_str()).collect()
    }

    // Requirement 3: only Very good findings go without asking; the rest is review.
    #[tokio::test]
    async fn automatic_removal_acts_on_very_good_findings_only() {
        let mut fake = Fake::new(("removed", None));
        let (summary, remaining, _) = cleaned(
            vec![
                finding("sure", vec![Reason::Explicit], user_value("a"), None),
                finding("likely", vec![Reason::Exact], user_value("b"), None),
                finding("unsure", vec![Reason::Close], user_value("c"), None),
            ],
            &mut fake,
        )
        .await;
        assert_eq!(summary.removed, 1);
        assert_eq!(labels(&remaining), ["likely", "unsure"]);
        assert_eq!(fake.calls, [("sure".to_string(), false)]);
    }

    #[tokio::test]
    async fn moving_an_app_profile_to_backup_finishes_its_children_without_counting_freed_space() {
        let probe = std::env::temp_dir().join(format!("myle-profile-flow-{}", uuid::Uuid::new_v4()));
        std::fs::write(&probe, b"x").unwrap();
        let identity = cleanup::file_identity(&probe).unwrap();
        std::fs::remove_file(probe).unwrap();
        let folder = PathBuf::from(r"C:\Users\Example\AppData\Roaming\Grok Bot");
        let candidate = |label: &str, path, group, reason| Candidate::scored(
            label.into(), String::new(), group, &Score { reasons: vec![reason] },
            Some(Target::Path { path, identity: identity.clone(), dir: true }), Some(4), false,
        );
        let mut fake = Fake::new(("removed", None));
        let (summary, remaining, events) = cleaned(
            vec![
                candidate("profile", folder.clone(), Group::AppData, Reason::AppData),
                candidate("cache", folder.join("Cache"), Group::Cache, Reason::AppCache),
            ],
            &mut fake,
        ).await;
        assert_eq!(fake.calls, [("profile".into(), false)]);
        assert_eq!(summary.removed, 1);
        assert_eq!(summary.freed_bytes, 0);
        assert!(remaining.is_empty());
        assert_eq!(events.iter().filter(|event| matches!(event, Progress::LeftoverHandled { status: LiveStatus::BackedUp, .. })).count(), 2);
    }

    // Requirement 3: every Very good finding, the user's own Registry keys too
    // (removed with their exact backup), not only files and values.
    #[tokio::test]
    async fn a_very_good_per_user_key_is_removed_automatically() {
        let mut fake = Fake::new(("removed", None));
        let (summary, remaining, _) =
            cleaned(vec![finding("HKCU key", vec![Reason::Explicit], key(Scope::User, r"Software\Wand"), None)], &mut fake).await;
        assert_eq!(summary.removed, 1, "{:?}", labels(&remaining));
        assert!(remaining.is_empty());
    }

    // Requirement 6: machine-wide Very good findings go through the helper,
    // after every one of the user's own.
    #[tokio::test]
    async fn machine_wide_findings_go_through_the_helper_after_the_users_own() {
        let mut fake = Fake::new(("removed", None));
        let (summary, remaining, _) = cleaned(
            vec![
                finding("HKLM key", vec![Reason::Explicit], key(Scope::Machine, r"SOFTWARE\Wand"), None),
                finding("HKCU value", vec![Reason::Explicit], user_value("a"), None),
            ],
            &mut fake,
        )
        .await;
        assert_eq!(fake.calls, [("HKCU value".to_string(), false), ("HKLM key".to_string(), true)]);
        assert_eq!(summary.removed, 2);
        assert!(remaining.is_empty());
    }

    // Requirement 6: declined approval keeps the machine-wide findings for
    // review, marked "Needs administrator"; the user's own still go.
    #[tokio::test]
    async fn declined_administrator_approval_keeps_machine_findings_for_review() {
        let mut fake = Fake::new(("kept", Some(crate::elevated_pipe::DECLINED)));
        let (summary, remaining, events) = cleaned(
            vec![
                finding("HKLM key", vec![Reason::Explicit], key(Scope::Machine, r"SOFTWARE\Wand"), None),
                finding("HKCU value", vec![Reason::Explicit], user_value("a"), None),
            ],
            &mut fake,
        )
        .await;
        assert_eq!(fake.calls.iter().filter(|(_, admin)| *admin).count(), 1, "the helper was asked");
        assert_eq!(summary.removed, 1);
        assert_eq!(summary.error, None);
        assert_eq!(labels(&remaining), ["HKLM key"]);
        assert!(remaining[0].view.needs_admin && remaining[0].view.eligible);
        assert!(events.iter().any(|event| matches!(event, Progress::LeftoverHandled { status: LiveStatus::Kept, .. })));
    }

    // Requirement 13: what the cleanup freed, from the findings it removed.
    #[tokio::test]
    async fn the_summary_counts_the_space_freed() {
        let mut fake = Fake::new(("removed", None));
        let (summary, _, _) = cleaned(
            vec![
                finding("big", vec![Reason::Explicit], user_value("a"), Some(4096)),
                finding("small", vec![Reason::Explicit], user_value("b"), Some(100)),
                finding("kept", vec![Reason::Exact], user_value("c"), Some(1_000_000)),
            ],
            &mut fake,
        )
        .await;
        assert_eq!(summary.freed_bytes, 4196);
    }

    fn job(identity: Identity, command: Option<&str>, location: Option<&str>, evidence: bool) -> Job {
        Job {
            id: "j".into(),
            at: 0,
            status: super::super::Status::Removed,
            message: String::new(),
            code: None,
            boot_record: None,
            root_id: None,
            uninstaller: None,
            display_name: None,
            evidence: evidence.then(leftovers::Evidence::default),
            auto_cleanup: true,
            record: Record {
                identity,
                name: "Wand".into(),
                publisher: "Acme".into(),
                version: "1.0".into(),
                location: location.map(PathBuf::from),
                icon: None,
                command: command.map(str::to_string),
                msi: None,
                winget: None,
                protected: false,
                display: Default::default(),
            },
        }
    }

    fn desktop(key: &str) -> Identity {
        Identity::Desktop { scope: Scope::User, view: View::Registry64, key: key.into() }
    }

    // Requirement 12: a job with evidence uses the scored scanners only (and a
    // Steam game its Steam extras); only an old job without uses `cleanup::find`.
    #[test]
    fn new_jobs_use_the_scored_scanners_and_old_ones_the_earlier_scan() {
        let uninstall = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
        assert_eq!(sources(&job(desktop(&format!(r"{uninstall}\Wand")), None, None, true)), Sources::Scored { steam: false });
        assert_eq!(sources(&job(desktop(&format!(r"{uninstall}\Steam App 10")), None, None, true)), Sources::Scored { steam: true });
        assert_eq!(sources(&job(desktop(&format!(r"{uninstall}\Wand")), None, None, false)), Sources::Legacy);
        let library = Identity::Steam { app_id: 10, library: PathBuf::from(r"D:\SteamLibrary") };
        assert_eq!(sources(&job(library, None, Some(r"D:\SteamLibrary\steamapps\common\Wand"), true)), Sources::SteamCache);
    }

    // Requirement 4: the subject is never "another installed app".
    #[test]
    fn the_app_being_cleaned_up_is_not_one_of_the_others() {
        let subject = job(desktop("Wand"), None, Some(r"C:\Program Files\Wand"), true).record;
        let other = job(desktop("Other"), None, Some(r"C:\Program Files\Other"), true).record;
        let others = others_than(&[subject.clone(), other.clone()], &subject);
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].identity, other.identity);
    }

    // Requirement 8: a force uninstall's entry is an Explicit, Very good key,
    // machine-wide ones marked for the administrator helper.
    #[test]
    fn a_forced_entry_is_an_explicit_finding_of_its_own_key() {
        let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Wand";
        for (scope, admin) in [(Scope::User, false), (Scope::Machine, true)] {
            let identity = Identity::Desktop { scope, view: View::Registry32, key: key.into() };
            let entry = entry_finding(&job(identity, None, None, true).record).expect("a desktop entry");
            assert_eq!(entry.view.level, Level::VeryGood);
            assert!(entry.view.eligible);
            assert_eq!(entry.view.needs_admin, admin);
            assert!(entry.view.reasons.contains(&Reason::Explicit.describe()));
            assert!(matches!(&entry.target, Some(Target::Key { hive, view: View::Registry32, key: k }) if *hive == scope && k == key));
            assert!(entry.view.label.ends_with("(32-bit)"), "{}", entry.view.label);
        }
        let store = Identity::Store { package: "Wand_1.0_x64__abc".into() };
        assert!(entry_finding(&job(store, None, None, true).record).is_none());
    }

    #[tokio::test]
    #[ignore = "reads this development PC's failed DLSS cleanup without changing the Registry"]
    async fn local_dlss_compatibility_value_is_gone_or_qualifies_for_automatic_cleanup() {
        let state = UninstallState::default();
        let journal = state.journal().unwrap();
        let job = journal
            .jobs
            .iter()
            .rev()
            .find(|job| {
                job.name().starts_with("DLSS AiO Swapper")
                    && job.status == super::super::Status::Removed
            })
            .unwrap();
        let change = journal
            .changes
            .iter()
            .rev()
            .find(|change| {
                change.job_id == job.id
                    && change.status == "failed"
                    && change.label.starts_with("Compatibility Assistant")
            })
            .unwrap();
        if history::summary(&journal).changes.iter().any(|entry| entry.id == change.id && entry.status == "alreadyGone") {
            assert_eq!(change.backup.as_ref().unwrap().still_present(), Ok(false));
            return;
        }
        let (candidates, _) = scan(&state, job).await.unwrap();
        let candidate = candidates
            .iter()
            .find(|candidate| candidate.view.label == change.label)
            .unwrap();
        assert!(automatic(candidate));
        assert!(matches!((&candidate.target, &change.backup),
            (Some(Target::Registry(Backup::Value { before, .. })), Some(Backup::Value { before: failed, .. })) if before == failed));
    }
}
