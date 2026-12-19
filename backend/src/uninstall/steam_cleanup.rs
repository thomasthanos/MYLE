//! Local removal for a Windows Steam registration whose client manifest is gone.
use super::inventory::{Identity, Record, Scope, View};
use super::leftovers::guard::Places;
use super::{cleanup, inventory, launchers, removal, revision};
use crate::elevated_pipe::{self, Helper, Session};
use serde::{Deserialize, Serialize};
use std::path::Path;
use winreg::enums::{KEY_READ, REG_OPTION_OPEN_LINK};
use winreg::transaction::Transaction;

const HELPER: Helper = Helper {
    flag: "--steam-registration-helper",
    pipe_prefix: r"\\.\pipe\myle-steam-registration-",
    what: "Steam registration cleanup",
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    app_id: u32,
    view: View,
    expected: String,
    obs_companion: Option<super::obs::Companion>,
}

impl Request {
    pub(super) fn matches_queue_app(&self, app: &str) -> bool {
        if self.obs_companion.is_none() {
            return self.expected == app;
        }
        let identity = Identity::Desktop {
            scope: Scope::Machine, view: self.view, key: format!("{}\\Steam App {}", inventory::UNINSTALL, self.app_id),
        };
        Transaction::new().ok().and_then(|tx| read_unchanged_entry(&tx, &identity, &self.expected).ok())
            .is_some_and(|record| super::revision_with_companion(&record, self.obs_companion.as_ref()) == app)
    }
}

/// A folder identified by Steam's cache, with no registered uninstaller.
pub(super) fn cache_folder(record: &Record) -> bool {
    matches!(record.identity, Identity::Steam { .. })
        && record.command.is_none()
        && record.location.is_some()
}

/// Only accept an exact Steam Windows entry in a known, available library.
/// A named folder can be recycled only while no manifest claims it.
pub(super) fn location(record: &Record) -> Option<&Path> {
    let app_id = launchers::steam_id(record)?;
    if record.protected
        || record.display.component
        || record.display.steam_recovered_folder.is_some()
        || app_id == 228980
        || record.msi.is_some()
    {
        return None;
    }
    if !cache_folder(record)
        && (!matches!(record.identity, Identity::Desktop { .. })
            || launchers::steam_command(record).is_none())
    {
        return None;
    }
    let path = record.location.as_deref()?;
    let library = launchers::steam_library_for_location(path)?;
    if ["Steamworks Shared", "Steam Controller Configs"]
        .iter()
        .any(|name| {
            path.file_name()
                .is_some_and(|part| part.eq_ignore_ascii_case(name))
        })
    {
        return None;
    }
    let libraries = launchers::steam_libraries();
    if !libraries
        .iter()
        .any(|known| inventory::same_path(known, library))
        || libraries.iter().any(|known| inventory::within(known, path))
        || !libraries.iter().all(|known| {
            inventory::plain_path(&known.join("steamapps")).is_ok_and(|dir| dir.is_dir())
        })
        || launchers::steam_manifests_absent(app_id, Some(library), libraries) != Ok(true)
    {
        return None;
    }
    let valid = inventory::missing_on_local_drive(path)
        || (inventory::plain_path(path).is_ok_and(|dir| dir.is_dir())
            && launchers::unclaimed_steam_folder(library, path));
    valid.then_some(path)
}

pub(super) struct Removed {
    folder_recycled: bool,
    registration_removed: bool,
}

impl Removed {
    pub(super) fn message(&self) -> &'static str {
        match (self.folder_recycled, self.registration_removed) {
            (true, true) => "MYLE moved the Steam installation folder to the Recycle Bin and removed its Windows entry.",
            (true, false) => "MYLE moved the Steam installation folder to the Recycle Bin.",
            (false, true) => "MYLE removed the outdated Windows entry for this Steam app. The game files were already gone.",
            (false, false) => "The Steam installation files were already gone.",
        }
    }
}

#[test]
fn steam_cleanup_reports_whether_files_were_recycled() {
    let entry = Removed { folder_recycled: false, registration_removed: true };
    assert!(entry.message().contains("game files were already gone"));
    for registration_removed in [true, false] {
        let folder = Removed { folder_recycled: true, registration_removed };
        assert!(folder.message().contains("Recycle Bin"));
        assert_eq!(folder.message().contains("Windows entry"), registration_removed);
    }
}

pub(super) async fn remove(
    record: Record,
    expected_folder: Option<cleanup::FileIdentity>,
    mut queue: Option<&mut super::queue_approval::Approval>,
) -> Result<Removed, String> {
    if cache_folder(&record) {
        let folder_recycled = super::background(move || recycle_folder(&record, expected_folder.as_ref())).await?;
        return Ok(Removed { folder_recycled, registration_removed: false });
    }
    let Identity::Desktop { scope, view, .. } = record.identity else {
        return Err("The Windows registration changed. Refresh Installed Apps.".into());
    };
    let request = Request {
        app_id: launchers::steam_id(&record).ok_or("The Steam App ID changed.")?,
        view,
        expected: revision(&record),
        obs_companion: record.display.obs_companion.clone(),
    };
    // Ask before moving files, so declining UAC leaves both items in place.
    let mut helper = if scope == Scope::Machine && let Some(queue) = queue.as_mut() {
        queue.ensure().await?;
        None
    } else if scope == Scope::Machine {
        Some(Session::start(&HELPER).await?)
    } else {
        None
    };
    let folder_recycled = super::background(move || recycle_folder(&record, expected_folder.as_ref())).await?;
    let registration = if scope == Scope::Machine && let Some(queue) = queue {
        queue.steam(request).await
    } else if let Some(helper) = helper.as_mut() {
        helper
            .ask::<_, Result<(), String>>(&request)
            .await
            .map_err(|error| format!("The Steam registration helper stopped: {error}"))
            .and_then(|result| result)
    } else {
        super::background(move || remove_registration(Scope::User, request)).await
    };
    registration.map_err(|error| if folder_recycled {
        format!("The folder was moved to the Recycle Bin. The Windows Steam entry could not be removed. {error}")
    } else {
        error
    })?;
    Ok(Removed { folder_recycled, registration_removed: true })
}

pub(super) fn remove_machine_registration(request: Request) -> Result<(), String> {
    remove_registration(Scope::Machine, request)
}
fn recycle_folder(record: &Record, expected: Option<&cleanup::FileIdentity>) -> Result<bool, String> {
    let path = location(record).ok_or("Steam's library state changed. Refresh Installed Apps.")?;
    if inventory::missing_on_local_drive(path) {
        return Ok(false);
    }
    let expected =
        expected.ok_or("A Steam folder appeared after confirmation. Refresh Installed Apps.")?;
    let others: Vec<_> = inventory::desktop()?
        .into_iter()
        .filter(|other| other.identity != record.identity)
        .collect();
    let subject = record.clone();
    use removal::Outcome;
    match removal::remove_path_checked(
        path,
        expected,
        true,
        &Places::of_this_pc(),
        &others,
        move || {
            location(&subject).is_some()
                && inventory::desktop().is_ok_and(|records| {
                    if !records.iter().any(|current| {
                        current.same_registration(&subject)
                            && current.display.obs_companion == subject.display.obs_companion
                    }) {
                        return false;
                    }
                    let others: Vec<_> = records
                        .into_iter()
                        .filter(|other| other.identity != subject.identity)
                        .collect();
                    subject
                        .location
                        .as_deref()
                        .is_some_and(|path| !cleanup::owned_by_other(path, &others))
                })
        },
    )
    .outcome
    {
        Outcome::Recycled => Ok(true),
        Outcome::Failed(message) => Err(message),
        Outcome::NeedsAdmin => Err("Windows denied access to the Steam folder.".into()),
        Outcome::TooLargeForBin => Err("The Steam folder is too large for the Recycle Bin.".into()),
        _ => Err("Windows could not move the Steam folder to the Recycle Bin.".into()),
    }
}

fn remove_registration(scope: Scope, request: Request) -> Result<(), String> {
    let Request {
        app_id,
        view,
        expected,
        obs_companion,
    } = request;
    let key = format!("{}\\Steam App {app_id}", inventory::UNINSTALL);
    let identity = Identity::Desktop {
        scope,
        view,
        key: key.clone(),
    };
    let registry = scope.key();
    let tx = Transaction::new().map_err(|e| e.to_string())?;
    let record = read_unchanged_entry(&tx, &identity, &expected)?;
    let root = location(&record)
        .filter(|path| inventory::missing_on_local_drive(path))
        .ok_or(
            "The Steam registration changed or the game still has files. Refresh Installed Apps.",
        )?;
    if let Some(companion) = obs_companion {
        if app_id != super::obs::STEAM_ID || scope != Scope::Machine {
            return Err("This Steam entry cannot have an OBS registration.".into());
        }
        let obs_key = super::obs::windows_key();
        let identity = Identity::Desktop {
            scope,
            view: companion.view,
            key: obs_key.clone(),
        };
        let related = read_unchanged_entry(&tx, &identity, &companion.expected)?;
        if !super::obs::registration_matches_folder(&related, root) {
            return Err("The Windows OBS entry now points to another installation.".into());
        }
        registry
            .delete_subkey_transacted_with_flags(&obs_key, &tx, companion.view.flag())
            .map_err(|e| e.to_string())?;
    }
    registry
        .delete_subkey_transacted_with_flags(&key, &tx, view.flag())
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

fn read_unchanged_entry(
    tx: &Transaction,
    identity: &Identity,
    expected: &str,
) -> Result<Record, String> {
    let Identity::Desktop { scope, view, key } = identity else {
        return Err("The uninstall entry changed.".into());
    };
    // Both names come from fixed uninstall branches, and links are refused.
    let mut prefix = String::new();
    for part in key.split('\\') {
        if !prefix.is_empty() {
            prefix.push('\\');
        }
        prefix.push_str(part);
        if removal::is_registry_link(*scope, *view, &prefix)? {
            return Err("The Steam registration is a Registry link.".into());
        }
    }
    let target = scope
        .key()
        .open_subkey_transacted_with_options_flags(
            key,
            tx,
            REG_OPTION_OPEN_LINK,
            KEY_READ | view.flag(),
        )
        .map_err(|e| format!("Could not open the Steam registration: {e}"))?;
    let record =
        inventory::read_key(&target, identity)?.ok_or("The uninstall registration changed.")?;
    if revision(&record) != expected
        || target.query_info().map_err(|e| e.to_string())?.sub_keys != 0
    {
        return Err("The uninstall registration changed. Refresh Installed Apps.".into());
    }
    Ok(record)
}

pub(crate) fn run_helper() -> Option<i32> {
    let args = elevated_pipe::helper_args(&HELPER)?;
    let result = elevated_pipe::parse_serve_args(&HELPER, &args).and_then(|(pipe, pid)| {
        elevated_pipe::serve(
            &HELPER,
            &pipe,
            pid,
            |request| remove_registration(Scope::Machine, request),
            || Err("Invalid Steam registration cleanup request.".to_owned()),
        )
    });
    Some(if result.is_ok() { 0 } else { 2 })
}
