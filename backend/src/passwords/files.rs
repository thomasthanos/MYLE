//! The files on the vault's entries (`files.rs` in the vault): putting one
//! there, saving it out, showing a picture.
use myle_vault::files::{self, FileInfo, Picture, Place};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use zeroize::Zeroizing;
use super::PasswordsState;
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
    state.with_quiet(|vault| vault.file_places(&id))
}
#[tauri::command]
pub async fn passwords_file_show(app: AppHandle, state: State<'_, PasswordsState>, id: String, file: String) -> Result<Picture, String> {
    let (name, bytes) = files::read(crate::account::cloud(&app).await?.as_ref(), &state.cell, &id, &file).await?;
    files::picture(name, &bytes)
}
/// Saves it where the user says, as it was: its path, or `None` when they
/// changed their mind.
#[tauri::command]
pub async fn passwords_file_save(app: AppHandle, state: State<'_, PasswordsState>, id: String, file: String) -> Result<Option<String>, String> {
    let (name, bytes) = files::read(crate::account::cloud(&app).await?.as_ref(), &state.cell, &id, &file).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let picked = app.dialog().file().set_title("Save the file").set_file_name(name).blocking_save_file();
        let Some(path) = picked.map(|path| path.into_path().map_err(|e| e.to_string())).transpose()? else { return Ok(None) };
        std::fs::write(&path, &*bytes).map_err(|e| format!("The file was not saved: {e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}
