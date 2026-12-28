//! The phone's side of `backend/src/passwords/safety.rs`, behind the same
//! commands: confirming it is the user for a guarded entry, what was done with
//! the entries, the devices that have the vault, and known leaks.

use std::time::Duration;

use myle_vault::activity::{Event, What};
use myle_vault::devices::{self, About, Device};
use myle_vault::vault::{Prefs, Vault};
use myle_vault::{change, leaks};
use tauri::{AppHandle, Emitter, State};
use zeroize::Zeroizing;

use crate::passwords::{PasswordsState, SYNCING};

/// How far the leak check is: questions answered, of how many.
const LEAKS_EVENT: &str = "passwords-leaks";
/// The weekly check found leaks that were not known: how many.
const LEAKS_FOUND_EVENT: &str = "passwords-leaks-found";
/// This phone was taken off the vault from another device, and its copy is gone.
const REMOVED_EVENT: &str = "passwords-removed";
/// Whether a weekly check is due is looked at this often.
const LEAKS_LOOK: Duration = Duration::from_secs(30 * 60);

/// The user confirms it is them, for a guarded entry's secrets: with their
/// face or finger, or with `master`. `false`: there is none set up, or they
/// chose not to, so the page asks for the master password.
#[tauri::command]
pub async fn passwords_confirm(
    app: AppHandle,
    state: State<'_, PasswordsState>,
    id: String,
    master: Option<String>,
) -> Result<bool, String> {
    if let Some(master) = master.map(Zeroizing::new) {
        return state
            .with_blocking(move |vault| {
                vault.verify_master(&master)?;
                vault.confirm(&id)?;
                Ok(true)
            })
            .await;
    }
    if state.with(|vault| Ok(!vault.needs_confirming(&id)?))? {
        return Ok(true);
    }
    if !crate::unlock::ask(&app, "Confirm it is you").await {
        return Ok(false);
    }
    state.with(|vault| vault.confirm(&id))?;
    Ok(true)
}

#[tauri::command(async)]
pub fn passwords_activity(state: State<'_, PasswordsState>) -> Result<Vec<Event>, String> {
    state.cell.with_quiet(|vault| vault.activity())
}

/// Off, what there is goes too.
#[tauri::command(async)]
pub fn passwords_activity_set(state: State<'_, PasswordsState>, on: bool) -> Result<(), String> {
    state.with(|vault| {
        vault.set_prefs(Prefs { keep_activity: on, ..vault.prefs() })?;
        if !on {
            vault.forget_activity();
        }
        Ok(())
    })
}

#[tauri::command(async)]
pub fn passwords_activity_forget(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.with(|vault| {
        vault.forget_activity();
        Ok(())
    })
}

/// The whole vault went into a file.
pub(crate) fn note_export(vault: &mut Vault, what: &str) {
    vault.note_many(What::Exported, what.to_string());
}

fn about(app: &AppHandle) -> About {
    let system = if cfg!(target_os = "ios") {
        "iPhone"
    } else if cfg!(target_os = "android") {
        "Android"
    } else {
        "Phone"
    };
    About { name: format!("{system}{}", if system == "Android" { " phone" } else { "" }), system: system.into(), version: app.package_info().version.to_string() }
}

/// After a sync. `true`: this phone was removed, and everything of the vault
/// is gone from it. The list of devices is extra: a sync that worked never
/// fails for it. The caller holds `SYNCING`.
pub(crate) async fn check_in(app: &AppHandle, state: &PasswordsState, cloud: &myle_vault::account::Cloud) -> bool {
    let removed = devices::check_in(cloud, &state.cell, &about(app)).await.unwrap_or(false);
    if removed {
        leave(app, state).await;
    }
    removed
}

async fn leave(app: &AppHandle, state: &PasswordsState) {
    if let Err(error) = crate::account::sign_out_and_clear(app, state).await {
        eprintln!("This phone's copy of the vault was not cleared whole: {error}");
    }
    let _ = app.emit(REMOVED_EVENT, ());
}

/// What an unlock came to. One that finds this phone was removed ends with
/// its copy of the vault gone.
pub(crate) async fn opened(app: &AppHandle, state: &PasswordsState, result: Result<(), String>) -> Result<(), String> {
    match result {
        Err(error) if error == myle_vault::vault::REMOVED => {
            let _one = SYNCING.lock().await;
            leave(app, state).await;
            Err("This phone was removed from your vault on another device, so MYLE deleted its copy.".into())
        }
        Ok(()) => {
            let (app, state) = (app.clone(), state.clone());
            tauri::async_runtime::spawn(async move { look_if_due(&app, &state).await });
            Ok(())
        }
        error => error,
    }
}

/// The devices with this vault; `None` when nobody is signed in.
#[tauri::command]
pub async fn passwords_devices(app: AppHandle, state: State<'_, PasswordsState>) -> Result<Option<Vec<Device>>, String> {
    let Some(cloud) = crate::account::cloud(&app).await? else { return Ok(None) };
    let _one = SYNCING.lock().await;
    // This one is in it, even before its first sync.
    if check_in(&app, &state, &cloud).await {
        return Ok(None);
    }
    devices::list(&cloud, &state.cell).await.map(Some)
}

/// Has another device delete its copy of the vault the next time it is here.
#[tauri::command]
pub async fn passwords_device_remove(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    let cloud = crate::account::cloud(&app).await?.ok_or("Sign in to your account first.")?;
    devices::remove(&cloud, &state.cell, &id).await
}

fn leaks_client() -> Result<reqwest::Client, String> {
    myle_vault::http::client(crate::account::USER_AGENT)
}

/// What the last check for leaks found, if there was one.
#[tauri::command(async)]
pub fn passwords_leaks(state: State<'_, PasswordsState>) -> Result<Option<leaks::Record>, String> {
    state.cell.with_quiet(|vault| vault.leak_record())
}

/// Which logins' passwords are in known leaks, and how often each was seen
/// (`leaks.rs` in the vault: no password and no whole hash leaves the phone).
#[tauri::command]
pub async fn passwords_check_leaks(app: AppHandle, state: State<'_, PasswordsState>) -> Result<leaks::Record, String> {
    state.cell.touch();
    let (record, _) = leaks::look(&leaks_client()?, &state.cell, |done, total| {
        let _ = app.emit(LEAKS_EVENT, (done, total));
    })
    .await?;
    Ok(record)
}

/// The app looks by itself every week, or not.
#[tauri::command(async)]
pub fn passwords_set_weekly_leak_check(state: State<'_, PasswordsState>, on: bool) -> Result<(), String> {
    state.with(|vault| vault.set_prefs(Prefs { weekly_leak_check: on, ..vault.prefs() }))
}

/// The weekly check, for as long as the app runs: only when the user turned
/// it on, and only while the vault is open.
pub(crate) async fn watch_leaks(app: AppHandle, state: PasswordsState) {
    loop {
        tokio::time::sleep(LEAKS_LOOK).await;
        look_if_due(&app, &state).await;
    }
}

async fn look_if_due(app: &AppHandle, state: &PasswordsState) {
    let due = state.cell.lock().as_ref().is_some_and(Vault::leaks_due);
    let Ok(client) = leaks_client() else { return };
    if due && let Ok((_, new)) = leaks::look(&client, &state.cell, |_, _| {}).await {
        let _ = app.emit(LEAKS_FOUND_EVENT, new);
    }
}

/// The security check stops suggesting `what` (`2fa`, `passkey`) for a login,
/// or starts again.
#[tauri::command(async)]
pub fn passwords_settle(state: State<'_, PasswordsState>, id: String, what: String, settled: bool) -> Result<(), String> {
    if !matches!(what.as_str(), "2fa" | "passkey") {
        return Err("There is nothing like that to settle.".into());
    }
    state.with(|vault| vault.settle(&id, &what, settled))
}

/// The website's own page for changing the password, if it has one.
#[tauri::command]
pub async fn passwords_change_address(url: String) -> Option<String> {
    change::address(&url).await
}
