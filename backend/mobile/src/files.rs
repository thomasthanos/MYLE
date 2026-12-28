//! The phone's side of `backend/src/passwords/files.rs`, behind the same
//! commands: the files on the vault's entries. One is given out with the
//! share sheet instead of a dialog.
use myle_vault::files::{self, FileInfo, Picture, Place};
use tauri::{AppHandle, State};
use zeroize::Zeroizing;
use crate::passwords::{PasswordsState, share_file};
/// `data`: the file as the page read it, as base64.
#[tauri::command]
pub async fn passwords_file_add(state: State<'_, PasswordsState>, id: String, name: String, data: String) -> Result<FileInfo, String> {
    let data = Zeroizing::new(data);
    state.with_blocking(move |vault| vault.file_add_text(&id, &name, &data)).await
}
#[tauri::command]
pub async fn passwords_file_remove(state: State<'_, PasswordsState>, id: String, file: String) -> Result<(), String> {
    state.with_blocking(move |vault| vault.file_remove(&id, &file)).await
}
/// Which of an entry's files are on this device, and which in the account.
#[tauri::command(async)]
pub fn passwords_file_places(state: State<'_, PasswordsState>, id: String) -> Result<Vec<Place>, String> {
    state.cell.with_quiet(|vault| vault.file_places(&id))
}
#[tauri::command]
pub async fn passwords_file_show(app: AppHandle, state: State<'_, PasswordsState>, id: String, file: String) -> Result<Picture, String> {
    let (name, bytes) = files::read(crate::account::cloud(&app).await?.as_ref(), &state.cell, &id, &file).await?;
    files::picture(name, &bytes)
}
/// Hands it to the share sheet ("Save to Files"): its name, or `None` when
/// they changed their mind.
#[tauri::command]
pub async fn passwords_file_save(app: AppHandle, state: State<'_, PasswordsState>, id: String, file: String) -> Result<Option<String>, String> {
    let (name, bytes) = files::read(crate::account::cloud(&app).await?.as_ref(), &state.cell, &id, &file).await?;
    Ok(share_file(&app, &name, &bytes).await?.then_some(name))
}
