//! What guards the vault while it is open, and what tells the user how it
//! stands: confirming it is them for a guarded entry, what was done with the
//! entries, the devices that have the vault, and known leaks.
use std::time::Duration;
use myle_vault::activity::{Event, What};
use myle_vault::devices::{self, About, Device};
use myle_vault::vault::{Prefs, Vault};
use myle_vault::{change, leaks};
use tauri::{AppHandle, Emitter, State};
use super::hello::Consent;
use super::{PasswordsState, SYNCING, ask_master, clipboard, hello};
/// How far the leak check is: questions answered, of how many.
const LEAKS_EVENT: &str = "passwords-leaks";
/// The weekly check found leaks that were not known: how many.
const LEAKS_FOUND_EVENT: &str = "passwords-leaks-found";
/// This PC was taken off the vault from another device, and its copy is gone.
const REMOVED_EVENT: &str = "passwords-removed";
/// How long a page's request waits for the user. The extension gives up at 30
/// seconds and MYLE's host at 25; a confirmation that comes later still
/// counts, for the next click.
const BROWSER_WAIT: Duration = Duration::from_secs(22);
const PATIENT_WAIT: Duration = Duration::from_secs(120);
/// Whether a weekly check is due is looked at this often.
const LEAKS_LOOK: Duration = Duration::from_secs(30 * 60);
/// One question at a time: a second click while one is asked is the same one.
static CONFIRMING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Asks Windows Hello for the guarded entry `id`, unless it was just asked.
async fn ask_hello(state: &PasswordsState, id: &str) -> Result<Consent, String> {
    let _one = CONFIRMING.lock().await;
    let title = state.with_quiet(|vault| Ok(if vault.needs_confirming(id)? { vault.summary(id)?.map(|entry| entry.title) } else { None }))?;
    let Some(title) = title else { return Ok(Consent::Verified) };
    let consent = hello::verify(format!("Confirm it is you, to use “{title}”")).await;
    if consent == Consent::Verified {
        state.with_quiet(|vault| vault.confirm(id))?;
    }
    Ok(consent)
}
/// The user confirms it is them, for a guarded entry's secrets: with Windows
/// Hello, or with `master`. `false`: there is no Windows Hello here, so the
/// page asks for the master password.
#[tauri::command]
pub async fn passwords_confirm(state: State<'_, PasswordsState>, id: String, master: Option<String>) -> Result<bool, String> {
    if let Some(master) = master.map(zeroize::Zeroizing::new) {
        return state
            .with_blocking(move |vault| {
                vault.verify_master(&master)?;
                vault.confirm(&id)?;
                Ok(true)
            })
            .await;
    }
    match ask_hello(&state, &id).await? {
        Consent::Verified => Ok(true),
        Consent::Unavailable => Ok(false),
        Consent::Refused => Err("You did not confirm it is you.".into()),
    }
}
/// The same for a website's request, within the time it waits: longer when the
/// extension says it is `patient`.
pub(super) async fn confirmed_for_browser(app: &AppHandle, state: &PasswordsState, id: &str, patient: bool) -> bool {
    let (app, state, id) = (app.clone(), state.clone(), id.to_string());
    let asking = tauri::async_runtime::spawn(async move {
        match ask_hello(&state, &id).await {
            Ok(Consent::Verified) => true,
            Ok(Consent::Unavailable) => {
                let title = state.with_quiet(|vault| Ok(vault.summary(&id)?.map(|entry| entry.title))).ok().flatten().unwrap_or_default();
                ask_master(&app, &title, super::Confirming::Entry).await && state.with_quiet(|vault| vault.confirm(&id)).is_ok()
            }
            _ => false,
        }
    });
    matches!(tokio::time::timeout(if patient { PATIENT_WAIT } else { BROWSER_WAIT }, asking).await, Ok(Ok(true)))
}
// --------------------------------------------------------------------------- Activity
#[tauri::command(async)]
pub fn passwords_activity(state: State<'_, PasswordsState>) -> Result<Vec<Event>, String> {
    state.with_quiet(|vault| vault.activity())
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
pub(super) fn note_export(vault: &mut Vault, what: &str) {
    vault.note_many(What::Exported, what.to_string());
}
// --------------------------------------------------------------------------- Devices
fn about(app: &AppHandle) -> About {
    About {
        name: std::env::var("COMPUTERNAME").ok().filter(|name| !name.is_empty()).unwrap_or_else(|| "Windows PC".into()),
        system: "Windows".into(),
        version: app.package_info().version.to_string(),
    }
}
/// After a sync. `true`: this PC was removed, and its copy of the vault is
/// gone. The list of devices is extra: a sync that worked never fails for it.
pub(super) async fn check_in(app: &AppHandle, state: &PasswordsState, cloud: &myle_vault::account::Cloud) -> bool {
    let removed = devices::check_in(cloud, &state.cell, &about(app)).await.unwrap_or(false);
    if removed {
        leave(app, state).await;
    }
    removed
}
/// Deletes this PC's copy of the vault and signs it out of the account (which
/// would bring the vault back at the next sync). The caller holds `SYNCING`.
async fn leave(app: &AppHandle, state: &PasswordsState) {
    if let (Ok(Some(cloud)), Ok((vault, device))) = (crate::account::cloud(app).await, state.with_quiet(Vault::device)) {
        devices::gone(&cloud, &vault, &device).await;
    }
    let _ = tauri::async_runtime::spawn_blocking(hello::disable).await;
    clipboard::clear_pending();
    if let Err(error) = state.cell.clear_local() {
        eprintln!("This PC's copy of the vault was not cleared whole: {error}");
    }
    let _ = crate::account::sign_out(app).await;
    let _ = app.emit(REMOVED_EVENT, ());
}
/// What an unlock came to. One that finds this PC was removed ends with its
/// copy of the vault gone.
pub(super) async fn opened(app: &AppHandle, state: &PasswordsState, result: Result<(), String>) -> Result<(), String> {
    match result {
        Err(error) if error == myle_vault::vault::REMOVED => {
            let _one = SYNCING.lock().await;
            leave(app, state).await;
            Err("This PC was removed from your vault on another device, so MYLE deleted its copy.".into())
        }
        Err(error) => Err(error),
        Ok(()) => {
            super::vault_opened(app, state);
            Ok(())
        }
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
// --------------------------------------------------------------------------- Leaks, and what is worth doing about a login
fn leaks_client() -> Result<reqwest::Client, String> {
    crate::download::http_client(concat!("MYLE/", env!("CARGO_PKG_VERSION")))
}
/// What the last check for leaks found, if there was one.
#[tauri::command(async)]
pub fn passwords_leaks(state: State<'_, PasswordsState>) -> Result<Option<leaks::Record>, String> {
    state.with_quiet(|vault| vault.leak_record())
}
/// Which logins' passwords are in known leaks, and how often each was seen
/// (`leaks.rs` in the vault: no password and no whole hash leaves this PC).
#[tauri::command]
pub async fn passwords_check_leaks(app: AppHandle, state: State<'_, PasswordsState>) -> Result<leaks::Record, String> {
    state.cell.touch();
    let (record, _) = leaks::look(&leaks_client()?, &state.cell, |done, total| {
        let _ = app.emit(LEAKS_EVENT, (done, total));
    })
    .await?;
    Ok(record)
}
/// MYLE looks by itself every week, or not.
#[tauri::command(async)]
pub fn passwords_set_weekly_leak_check(state: State<'_, PasswordsState>, on: bool) -> Result<(), String> {
    state.with(|vault| vault.set_prefs(Prefs { weekly_leak_check: on, ..vault.prefs() }))
}
/// The weekly check, for as long as the app runs: only when the user turned
/// it on, and only while the vault is open.
pub(super) async fn watch_leaks(app: AppHandle, state: PasswordsState) {
    loop {
        tokio::time::sleep(LEAKS_LOOK).await;
        look_if_due(&app, &state).await;
    }
}
pub(super) async fn look_if_due(app: &AppHandle, state: &PasswordsState) {
    // Never opens a vault's file for it.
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
