//! The phone's side of `backend/src/passwords/sharing.rs`, behind the same
//! commands: vaults shared with other people.
use myle_vault::account::Cloud;
use myle_vault::files;
use myle_vault::sealing::Role;
use myle_vault::sharing::{self, Invitation, Joining, Preview};
use myle_vault::spaces::SpaceInfo;
use tauri::{AppHandle, State};
use crate::passwords::{PasswordsState, SYNCING};
/// The account, and what others are to know the user by. The gate is held as
/// for a sync: two passes over the same vault would each undo the other's.
async fn account(app: &AppHandle) -> Result<(Cloud, String), String> {
    let cloud = crate::account::cloud(app).await?.ok_or("Sign in to your account first: it carries what you share, encrypted.")?;
    Ok((cloud, crate::account::name(app)))
}
#[tauri::command(async)]
pub fn passwords_spaces(state: State<'_, PasswordsState>) -> Result<Vec<SpaceInfo>, String> {
    state.cell.with_quiet(|vault| vault.spaces())
}
/// A new shared vault: its id.
#[tauri::command]
pub async fn passwords_space_make(app: AppHandle, state: State<'_, PasswordsState>, name: String) -> Result<String, String> {
    let _one = SYNCING.lock().await;
    let (cloud, me) = account(&app).await?;
    sharing::make(&cloud, &state.cell, &name, &me).await
}
#[tauri::command]
pub async fn passwords_space_rename(app: AppHandle, state: State<'_, PasswordsState>, id: String, name: String) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sharing::rename(&account(&app).await?.0, &state.cell, &id, &name).await
}
/// Leaves it; its owner ends it for everyone.
#[tauri::command]
pub async fn passwords_space_leave(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sharing::leave(crate::account::cloud(&app).await?.as_ref(), &state.cell, &id).await
}
#[tauri::command]
pub async fn passwords_member_out(app: AppHandle, state: State<'_, PasswordsState>, id: String, member: String) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sharing::take_out(&account(&app).await?.0, &state.cell, &id, &member).await
}
#[tauri::command]
pub async fn passwords_member_role(app: AppHandle, state: State<'_, PasswordsState>, id: String, member: String, role: Role) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sharing::set_role(&account(&app).await?.0, &state.cell, &id, &member, role).await
}
#[tauri::command]
pub async fn passwords_space_invite(app: AppHandle, state: State<'_, PasswordsState>, id: String, role: Role) -> Result<Invitation, String> {
    let _one = SYNCING.lock().await;
    let (cloud, me) = account(&app).await?;
    sharing::invite_to_space(&cloud, &state.cell, &id, role, &me).await
}
/// The invitations the user made, with who has answered.
#[tauri::command]
pub async fn passwords_invitations(app: AppHandle, state: State<'_, PasswordsState>) -> Result<Vec<Invitation>, String> {
    let Some(cloud) = crate::account::cloud(&app).await? else { return Ok(Vec::new()) };
    sharing::invitations(&cloud, &state.cell).await
}
/// `words`: the ones the user said are the same on both screens.
#[tauri::command]
pub async fn passwords_invitation_confirm(app: AppHandle, state: State<'_, PasswordsState>, id: String, words: String) -> Result<(), String> {
    let _one = SYNCING.lock().await;
    sharing::let_in(&account(&app).await?.0, &state.cell, &id, &words).await
}
#[tauri::command]
pub async fn passwords_invitation_cancel(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    sharing::take_back(&account(&app).await?.0, &state.cell, &id).await
}
/// What a code is an invitation to.
#[tauri::command]
pub async fn passwords_invitation_look(app: AppHandle, code: String) -> Result<Preview, String> {
    let code = zeroize::Zeroizing::new(code);
    sharing::look(&account(&app).await?.0, &code).await
}
#[tauri::command]
pub async fn passwords_invitation_accept(app: AppHandle, state: State<'_, PasswordsState>, code: String) -> Result<Joining, String> {
    let code = zeroize::Zeroizing::new(code);
    let _one = SYNCING.lock().await;
    let (cloud, me) = account(&app).await?;
    sharing::accept(&cloud, &state.cell, &code, &me).await
}
/// The invitations the user answered and waits on.
#[tauri::command(async)]
pub fn passwords_joinings(state: State<'_, PasswordsState>) -> Result<Vec<Joining>, String> {
    state.cell.with_quiet(|vault| vault.joinings())
}
#[tauri::command(async)]
pub fn passwords_joining_forget(state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    state.cell.with(|vault| vault.forget_joining(&id))
}
/// Puts entries in a shared vault (`to`) or back in the user's own. `copy`:
/// they stay where they are as well. How many.
#[tauri::command]
pub async fn passwords_move_vault(app: AppHandle, state: State<'_, PasswordsState>, ids: Vec<String>, to: Option<String>, copy: bool) -> Result<usize, String> {
    let _one = SYNCING.lock().await;
    files::move_entries(crate::account::cloud(&app).await?.as_ref(), &state.cell, &ids, to.as_deref(), copy).await
}
