//! Emergency access (`emergency.rs` in the vault): whom the user trusts with
//! their passwords, and whose the user may ask for.
use std::sync::Mutex;
use myle_vault::emergency::{self, Access, Opened, Request};
use myle_vault::sharing::Invitation;
use myle_vault::totp::Code;
use tauri::{AppHandle, Emitter, State};
use super::{PasswordsState, SYNCING, browser, clipboard};
/// The requests that wait for the user changed.
const REQUESTS_EVENT: &str = "passwords-emergency";
static WAITING: Mutex<Vec<Request>> = Mutex::new(Vec::new());
fn waiting() -> std::sync::MutexGuard<'static, Vec<Request>> {
    WAITING.lock().unwrap_or_else(|p| p.into_inner())
}
async fn account(app: &AppHandle) -> Result<myle_vault::account::Cloud, String> {
    crate::account::cloud(app).await?.ok_or_else(|| "Sign in to your account first: it carries this, encrypted.".into())
}
/// After every sync, also with the vault locked: somebody asking for the
/// user's passwords is the one thing that cannot wait until they look.
pub(crate) async fn look(app: &AppHandle, state: &PasswordsState, cloud: &myle_vault::account::Cloud) {
    let Ok(now) = emergency::requests(cloud, &state.cell).await else { return };
    let new = {
        let mut waiting = waiting();
        let new = now.iter().any(|request| !waiting.iter().any(|known| known.id == request.id));
        if *waiting == now {
            return;
        }
        waiting.clone_from(&now);
        new
    };
    let _ = app.emit(REQUESTS_EVENT, now);
    if new {
        browser::open_vault(app);
    }
}
/// What waits for the user's answer, as the last sync found it.
#[tauri::command(async)]
pub fn passwords_emergency_requests() -> Vec<Request> {
    waiting().clone()
}
/// Who can ask for the user's passwords, and whose the user can ask for;
/// `None` when nobody is signed in.
#[tauri::command]
pub async fn passwords_emergency(app: AppHandle, state: State<'_, PasswordsState>) -> Result<Option<Vec<Access>>, String> {
    let Some(cloud) = crate::account::cloud(&app).await? else { return Ok(None) };
    emergency::list(&cloud, &state.cell).await.map(Some)
}
/// Whether the account can write the emails a request needs.
#[tauri::command]
pub async fn passwords_emergency_ready(app: AppHandle) -> Result<bool, String> {
    emergency::ready(&account(&app).await?).await
}
#[tauri::command]
pub async fn passwords_emergency_invite(app: AppHandle, state: State<'_, PasswordsState>, days: u32) -> Result<Invitation, String> {
    let _one = SYNCING.lock().await;
    emergency::invite(&account(&app).await?, &state.cell, days, &crate::account::name(&app)).await
}
/// Whoever answered becomes a contact. They may get to see everything, also
/// what asks for the user each time: so this asks for the master password, as
/// an export does, and not whoever finds the vault open.
#[tauri::command]
pub async fn passwords_emergency_confirm(app: AppHandle, state: State<'_, PasswordsState>, id: String, words: String, master: String) -> Result<(), String> {
    let master = zeroize::Zeroizing::new(master);
    state.with_blocking(move |vault| vault.verify_master(&master)).await?;
    let _one = SYNCING.lock().await;
    emergency::confirm(&account(&app).await?, &state.cell, &id, &words).await
}
#[tauri::command]
pub async fn passwords_emergency_days(app: AppHandle, id: String, days: u32) -> Result<(), String> {
    emergency::set_days(&account(&app).await?, &id, days).await
}
/// A "no" also closes one that is open.
#[tauri::command]
pub async fn passwords_emergency_answer(app: AppHandle, state: State<'_, PasswordsState>, id: String, yes: bool) -> Result<(), String> {
    let cloud = account(&app).await?;
    emergency::answer(&cloud, &id, yes).await?;
    look(&app, &state, &cloud).await;
    Ok(())
}
#[tauri::command]
pub async fn passwords_emergency_end(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    let cloud = account(&app).await?;
    emergency::end(&cloud, &state.cell, &id).await?;
    look(&app, &state, &cloud).await;
    Ok(())
}
/// Asks for the passwords of someone who chose the user: when they open.
#[tauri::command]
pub async fn passwords_emergency_ask(app: AppHandle, id: String) -> Result<String, String> {
    emergency::ask(&account(&app).await?, &id).await
}
/// Their copy, once it is open, to look at until the vault locks.
#[tauri::command]
pub async fn passwords_emergency_open(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<Opened, String> {
    emergency::open(&account(&app).await?, &state.cell, &id).await
}
#[tauri::command(async)]
pub fn passwords_emergency_close(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.cell.with(|vault| vault.emergency_close())
}
#[tauri::command(async)]
pub fn passwords_emergency_value(state: State<'_, PasswordsState>, entry: String, field: String) -> Result<String, String> {
    state.cell.with(|vault| Ok(vault.emergency_value(&entry, &field)?.to_string()))
}
#[tauri::command(async)]
pub fn passwords_emergency_code(state: State<'_, PasswordsState>, entry: String) -> Result<Code, String> {
    state.cell.with_quiet(|vault| vault.emergency_code(&entry))
}
#[tauri::command(async)]
pub fn passwords_emergency_copy(state: State<'_, PasswordsState>, entry: String, field: String) -> Result<(), String> {
    let text = state.cell.with(|vault| vault.emergency_value(&entry, &field))?;
    clipboard::copy_secret(&text, state.clipboard_time())
}
