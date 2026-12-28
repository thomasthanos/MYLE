//! Sending something from the vault by a link (`share.rs` in the vault), and
//! user names nobody would know the user by: a random one, or an email
//! address of its own for each website (`aliases.rs`). A link goes to the
//! clipboard from here; the page hears only that it was made.
use myle_vault::aliases::{self, Info, Service};
use myle_vault::share::{self, Order, Sent};
use myle_vault::{account::Cloud, generator};
use tauri::{AppHandle, State};
use super::{PasswordsState, clipboard};
async fn account(app: &AppHandle) -> Result<Cloud, String> {
    crate::account::cloud(app).await?.ok_or_else(|| "Sign in to your account first: it keeps what the link opens, encrypted.".into())
}
fn client() -> Result<reqwest::Client, String> {
    crate::download::http_client(concat!("MYLE/", env!("CARGO_PKG_VERSION")))
}
/// Makes the link and copies it.
#[tauri::command]
pub async fn passwords_share_send(app: AppHandle, state: State<'_, PasswordsState>, order: Order) -> Result<Sent, String> {
    let (sent, link) = share::send(&account(&app).await?, &state.cell, order).await?;
    clipboard::copy_secret(&link, state.clipboard_time())?;
    Ok(sent)
}
/// The links made with this vault; `None` when nobody is signed in.
#[tauri::command]
pub async fn passwords_shares(app: AppHandle, state: State<'_, PasswordsState>) -> Result<Option<Vec<Sent>>, String> {
    let Some(cloud) = crate::account::cloud(&app).await? else { return Ok(None) };
    share::list(&cloud, &state.cell).await.map(Some)
}
#[tauri::command]
pub async fn passwords_share_copy(app: AppHandle, state: State<'_, PasswordsState>, id: String) -> Result<(), String> {
    let link = share::again(&account(&app).await?, &state.cell, &id).await?;
    clipboard::copy_secret(&link, state.clipboard_time())
}
/// From now on the link opens nothing.
#[tauri::command]
pub async fn passwords_share_end(app: AppHandle, id: String) -> Result<(), String> {
    share::end(&account(&app).await?, &id).await
}
#[tauri::command(async)]
pub fn passwords_username() -> String {
    generator::username()
}
/// The email alias service in use, if one was set up.
#[tauri::command(async)]
pub fn passwords_alias_info(state: State<'_, PasswordsState>) -> Result<Option<Info>, String> {
    state.with_quiet(|vault| vault.alias_info())
}
/// Checks the API key with the service, and keeps it in the vault.
#[tauri::command]
pub async fn passwords_alias_connect(state: State<'_, PasswordsState>, service: Service, key: String) -> Result<Info, String> {
    let key = zeroize::Zeroizing::new(key);
    aliases::connect(&client()?, &state.cell, service, &key).await
}
#[tauri::command(async)]
pub fn passwords_alias_domain(state: State<'_, PasswordsState>, domain: String) -> Result<Info, String> {
    state.with(|vault| vault.alias_use_domain(&domain))
}
#[tauri::command(async)]
pub fn passwords_alias_forget(state: State<'_, PasswordsState>) -> Result<(), String> {
    state.with(|vault| vault.alias_forget())
}
/// A new address, for the website `site` ("" for none yet).
#[tauri::command]
pub async fn passwords_alias_make(state: State<'_, PasswordsState>, site: String) -> Result<String, String> {
    aliases::make(&client()?, &state.cell, &site).await
}
/// The same for a sign-up form in the browser.
pub(super) async fn alias_for(state: &PasswordsState, site: &str) -> Result<String, String> {
    aliases::make(&client()?, &state.cell, site).await
}
